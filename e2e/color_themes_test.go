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

// contrastScript lists text whose contrast with what is behind it falls
// below WCAG AA: 4.5:1, or 3:1 for large text. The background is found by
// compositing each ancestor's background color from the page up; text over a
// background image (a gradient) can't be judged this way and is skipped, as
// is disabled and invisible text. Chart canvases and SVG are not text here.
const contrastScript = `() => {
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

// themeScript reports which palette is in use, whether the browser asks for
// the dark scheme, and how a bare team logo is backed.
const themeScript = `() => {
  const root = getComputedStyle(document.documentElement);
  const logo = document.querySelector('img.team-logo:not(.clinching-team-identity img)');
  return {
    paper: root.getPropertyValue('--paper').trim(),
    dark: matchMedia('(prefers-color-scheme: dark)').matches,
    logoBackground: logo ? getComputedStyle(logo).backgroundColor : '',
    logoRadius: logo ? getComputedStyle(logo).borderTopLeftRadius : '',
  };
}`

type pageTheme struct {
	Paper                      string
	Dark                       bool
	LogoBackground, LogoRadius string
}

// themePage is a page checked in each color theme.
type themePage struct {
	name, url string
	vp        viewport
	// open, when set, switches the page to the part being checked.
	open string
}

// colorTheme is a browser color scheme and the page color its palette sets.
type colorTheme struct {
	name, paper string
	dark        bool
}

// TestColorThemes visits the pages most at risk in browsers set to the light
// and dark color schemes: the matching palette must apply, text must meet
// WCAG AA contrast (including the title band), and in dark mode bare team
// logos must sit on light discs. With traces kept, it also saves a full-page
// screenshot of each page for review by eye.
func TestColorThemes(t *testing.T) {
	t.Parallel()
	f := sharedFixture(t)
	t.Cleanup(func() { assertNoASARequests(t, f.ASA) })
	// The clinching page needs a late season, which only the Go server has so far.
	late := newJourney(t, lateSeason())
	bracket := exploreBase(t, apptest.ScenarioThresholds)
	explore := exploreBase(t, apptest.ScenarioSeasonTrend)

	pages := []themePage{
		{"standings", f.URL(seasonPath("")), Desktop, ""},
		{"standings-mobile", f.URL(seasonPath("")), Mobile, ""},
		{"fixtures", f.URL(seasonPath("fixtures")), Desktop, ""},
		{"forecast", f.URL(seasonPath("forecast")), Desktop, ""},
		{"forecast-heatmap", f.URL(seasonPath("forecast")), Desktop, `input[name="forecast-view"][value="heatmap"]`},
		{"schedule-difficulty", f.URL(seasonPath("schedule-difficulty")), Desktop, ""},
		{"model-evaluation", f.URL("model-evaluation"), Desktop, ""},
		{"clinching", late.URL(seasonPath("clinching")), Desktop, ""},
		{"bracket", bracket + "seasons/2024/playoffs", Desktop, ""},
	}
	for _, tab := range exploreTabs {
		name := "explore-" + strings.NewReplacer("=", "-", "&", "-").Replace(tab.query)
		pages = append(pages, themePage{name, explore + explorePath(tab.query), Desktop, ""})
	}
	for _, theme := range []colorTheme{{"light", "#fff", false}, {"dark", "#111819", true}} {
		for _, target := range pages {
			t.Run(theme.name+"/"+target.name, func(t *testing.T) {
				t.Parallel()
				checkTheme(t, target, theme)
			})
		}
	}
}

// checkTheme opens target in theme and checks the palette, the dark-mode logo
// backing, and text contrast. With traces kept, it saves a full-page
// screenshot.
func checkTheme(t *testing.T, target themePage, theme colorTheme) {
	t.Helper()
	page := newPageWith(t, pageOptions{Viewport: target.vp, Dark: theme.dark})
	visit(t, page, target.url)
	if target.open != "" {
		if err := page.Locator(target.open).Check(); err != nil {
			t.Fatalf("open %s: %v", target.open, err)
		}
	}

	var got pageTheme
	evalInto(t, page, themeScript, nil, &got)
	if got.Dark != theme.dark || got.Paper != theme.paper {
		t.Fatalf("palette not applied: dark scheme %t (want %t), --paper %q (want %q)", got.Dark, theme.dark, got.Paper, theme.paper)
	}
	if theme.dark && got.LogoBackground != "" && (got.LogoBackground != "rgb(238, 242, 242)" || got.LogoRadius != "50%") {
		t.Errorf("bare team logo backing = %s, radius %s; want a light disc", got.LogoBackground, got.LogoRadius)
	}

	var failures []string
	evalInto(t, page, contrastScript, nil, &failures)
	for _, failure := range failures {
		t.Errorf("low contrast: %s", failure)
	}

	if dir := os.Getenv(traceDirEnv); dir != "" {
		if err := os.MkdirAll(dir, 0o750); err != nil { //nolint:gosec // G703: dir is the developer-set trace directory, not request input
			t.Fatal(err)
		}
		path := filepath.Join(dir, fmt.Sprintf("theme-%s-%s.png", theme.name, target.name))
		if _, err := page.Screenshot(playwright.PageScreenshotOptions{Path: playwright.String(path), FullPage: playwright.Bool(true)}); err != nil {
			t.Fatal(err)
		}
	}
}
