//go:build e2e

package e2e

import (
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"testing"

	playwright "github.com/mxschmitt/playwright-go"

	"github.com/jrduncans/nwsl-season/internal/apptest"
)

// darkContrastScript lists text whose contrast with what is behind it falls
// below WCAG AA: 4.5:1, or 3:1 for large text. The background is found by
// compositing each ancestor's background color from the page up; text over a
// background image (a gradient) can't be judged this way and is skipped, as
// is disabled and invisible text. Chart canvases and SVG are not text here.
const darkContrastScript = `() => {
  const parse = value => {
    let m = value.match(/^rgba?\(([^)]+)\)$/);
    if (m) { const p = m[1].split(/[\s,\/]+/).filter(Boolean).map(Number); return [p[0], p[1], p[2], p.length > 3 ? p[3] : 1]; }
    m = value.match(/^color\(srgb ([^)]+)\)$/);
    if (m) { const p = m[1].split(/[\s\/]+/).filter(Boolean).map(Number); return [p[0] * 255, p[1] * 255, p[2] * 255, p.length > 3 ? p[3] : 1]; }
    return null;
  };
  const over = (top, bottom) => [0, 1, 2].map(i => top[i] * top[3] + bottom[i] * (1 - top[3])).concat(1);
  const luminance = rgb => {
    const [r, g, b] = rgb.slice(0, 3).map(v => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; });
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  };
  const background = el => {
    const layers = [];
    for (let node = el; node; node = node.parentElement) {
      const style = getComputedStyle(node);
      if (style.backgroundImage !== 'none') return null;
      const color = parse(style.backgroundColor);
      if (color === null) return null;
      if (color[3] > 0) layers.push(color);
      if (color[3] >= 1) break;
    }
    return layers.reduceRight((below, layer) => over(layer, below), [255, 255, 255, 1]);
  };
  const failures = new Map();
  for (const el of document.querySelectorAll('body *')) {
    if (el.closest('svg, canvas, select, [hidden]') || el.closest(':disabled, [aria-disabled="true"]')) continue;
    const text = [...el.childNodes].filter(node => node.nodeType === Node.TEXT_NODE).map(node => node.textContent).join('').trim();
    if (!text || !el.checkVisibility({opacityProperty: true, visibilityProperty: true})) continue;
    const rect = el.getBoundingClientRect();
    if (rect.width < 2 || rect.height < 2) continue;
    const style = getComputedStyle(el);
    const behind = background(el);
    const ink = parse(style.color);
    if (behind === null || ink === null) continue;
    const front = over(ink, behind);
    const [light, dark] = [luminance(front), luminance(behind)].sort((a, b) => b - a);
    const ratio = (light + 0.05) / (dark + 0.05);
    const size = parseFloat(style.fontSize), bold = Number(style.fontWeight) >= 700;
    const needed = size >= 24 || (size >= 18.66 && bold) ? 3 : 4.5;
    if (ratio < needed) {
      const key = el.tagName.toLowerCase() + (el.className && typeof el.className === 'string' ? '.' + el.className.trim().split(/\s+/).join('.') : '') + ' ' + style.color + ' on ' + behind.map(Math.round).slice(0, 3).join(',');
      if (!failures.has(key)) failures.set(key, key + ' ' + ratio.toFixed(2) + ':1 ' + JSON.stringify(text.slice(0, 40)));
    }
  }
  return [...failures.values()];
}`

// darkThemeScript reports whether the dark palette is in use and how a bare
// team logo is backed.
const darkThemeScript = `() => {
  const root = getComputedStyle(document.documentElement);
  const logo = document.querySelector('img.team-logo');
  return {
    paper: root.getPropertyValue('--paper').trim(),
    scheme: root.colorScheme,
    logoBackground: logo ? getComputedStyle(logo).backgroundColor : '',
    logoRadius: logo ? getComputedStyle(logo).borderTopLeftRadius : '',
  };
}`

type darkTheme struct {
	Paper, Scheme, LogoBackground, LogoRadius string
}

// TestDarkMode visits the pages most at risk in a browser set to the dark
// color scheme: the dark palette must apply, text must meet WCAG AA contrast,
// and bare team logos must sit on light discs. With traces kept, it also saves
// a full-page screenshot of each page for review by eye.
func TestDarkMode(t *testing.T) {
	t.Parallel()
	f := sharedFixture(t)
	t.Cleanup(func() { assertNoASARequests(t, f.ASA) })
	late := newJourney(t, lateSeason())
	bracket := newBracketFixture(t)
	explore := exploreBase(t, apptest.ScenarioSeasonTrend)

	type target struct {
		name, url string
		vp        viewport
		// open, when set, switches the page to the part being checked.
		open string
	}
	targets := []target{
		{"standings", f.URL(seasonPath("")), Desktop, ""},
		{"standings-mobile", f.URL(seasonPath("")), Mobile, ""},
		{"fixtures", f.URL(seasonPath("fixtures")), Desktop, ""},
		{"forecast", f.URL(seasonPath("forecast")), Desktop, ""},
		{"forecast-heatmap", f.URL(seasonPath("forecast")), Desktop, `input[name="forecast-view"][value="heatmap"]`},
		{"schedule-difficulty", f.URL(seasonPath("schedule-difficulty")), Desktop, ""},
		{"model-evaluation", f.URL("model-evaluation"), Desktop, ""},
		{"clinching", late.URL(seasonPath("clinching")), Desktop, ""},
		{"bracket", bracket.URL("seasons/2024/playoffs"), Desktop, ""},
	}
	for _, tab := range exploreTabs {
		name := "explore-" + strings.NewReplacer("=", "-", "&", "-").Replace(tab.query)
		targets = append(targets, target{name, explore + explorePath(tab.query), Desktop, ""})
	}
	for _, target := range targets {
		t.Run(target.name, func(t *testing.T) {
			t.Parallel()
			page := newPageWith(t, pageOptions{Viewport: target.vp, Dark: true})
			visit(t, page, target.url)
			if target.open != "" {
				if err := page.Locator(target.open).Check(); err != nil {
					t.Fatalf("open %s: %v", target.open, err)
				}
			}

			var theme darkTheme
			evalInto(t, page, darkThemeScript, nil, &theme)
			if theme.Paper != "#161618" || !strings.Contains(theme.Scheme, "dark") {
				t.Fatalf("dark palette not applied: --paper %q, color-scheme %q", theme.Paper, theme.Scheme)
			}
			if theme.LogoBackground != "" && (theme.LogoBackground != "rgb(238, 241, 239)" || theme.LogoRadius != "50%") {
				t.Errorf("bare team logo backing = %s, radius %s; want a light disc", theme.LogoBackground, theme.LogoRadius)
			}

			var failures []string
			evalInto(t, page, darkContrastScript, nil, &failures)
			for _, failure := range failures {
				t.Errorf("low contrast: %s", failure)
			}

			if dir := os.Getenv(traceDirEnv); dir != "" {
				if err := os.MkdirAll(dir, 0o750); err != nil { //nolint:gosec // G703: dir is the developer-set trace directory, not request input
					t.Fatal(err)
				}
				path := filepath.Join(dir, fmt.Sprintf("dark-%s.png", target.name))
				if _, err := page.Screenshot(playwright.PageScreenshotOptions{Path: playwright.String(path), FullPage: playwright.Bool(true)}); err != nil {
					t.Fatal(err)
				}
			}
		})
	}
}
