package app

import (
	"context"
	"encoding/xml"
	"fmt"
	"net/http"
	"net/url"
	"strings"
	"time"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/competition"
	"github.com/jrduncans/nwsl-season/internal/fixtures"
	"github.com/jrduncans/nwsl-season/internal/telemetry"
)

// sitemapPath is where /robots.txt points crawlers for every season, stage
// and match page, so deep archive pages don't depend on link-following.
const sitemapPath = "/sitemap.xml"

type sitemapURLSet struct {
	XMLName xml.Name     `xml:"urlset"`
	XMLNS   string       `xml:"xmlns,attr"`
	URLs    []sitemapURL `xml:"url"`
}

type sitemapURL struct {
	Loc     string `xml:"loc"`
	LastMod string `xml:"lastmod,omitempty"`
}

// sitemap lists every page navigation links to, every match page, each
// Explore view's page and its team pages, by canonical URL. It needs absolute URLs, so it is a 404
// without a public URL. Like a page, it is built once per data update and
// then served from the page cache.
func (a *application) sitemap(w http.ResponseWriter, r *http.Request) {
	if a.options.PublicURL == "" {
		http.NotFound(w, r)
		return
	}
	urls, err := a.sitemapURLs(r.Context())
	if err != nil {
		recordPageLoadError(r, fmt.Errorf("list sitemap URLs: %w", err), telemetry.ErrorTypeOther)
		http.Error(w, "sitemap unavailable", http.StatusInternalServerError)
		return
	}
	body, err := xml.Marshal(sitemapURLSet{XMLNS: "http://www.sitemaps.org/schemas/sitemap/0.9", URLs: urls})
	if err != nil {
		recordPageLoadError(r, fmt.Errorf("encode sitemap: %w", err), telemetry.ErrorTypeOther)
		http.Error(w, "sitemap unavailable", http.StatusInternalServerError)
		return
	}
	w.Header().Set("Content-Type", "application/xml; charset=utf-8")
	// Like a current-season page, it changes when a sync adds matches.
	a.cachePolicy().setHeaders(w.Header(), pageLive)
	_, _ = w.Write([]byte(xml.Header))
	_, _ = w.Write(body)
}

// sitemapURLs lists the pages of every public stage that has fixtures. A
// stage without any, such as playoffs not yet scheduled, would be an empty
// page; it joins the sitemap once a sync adds its matches.
func (a *application) sitemapURLs(ctx context.Context) ([]sitemapURL, error) {
	root := strings.TrimRight(a.options.PublicURL, "/")
	var urls []sitemapURL
	seen := map[string]bool{}
	add := func(path, lastMod string) {
		if !seen[path] {
			seen[path] = true
			urls = append(urls, sitemapURL{Loc: root + path, LastMod: lastMod})
		}
	}
	var latest time.Time
	for _, entry := range competition.PublicEntries() {
		scope := requestCompetition{Season: entry.Season, Stage: entry.Stage, Entry: entry, Cataloged: true, Valid: true}
		data, err := a.loadSeasonData(ctx, scope.Season, scope.Stage)
		if err != nil {
			return nil, fmt.Errorf("load %s %s: %w", scope.Season, scope.Stage, err)
		}
		if len(data.Games) == 0 {
			continue
		}
		presentation, _, err := a.stagePresentation(ctx, scope, data)
		if err != nil {
			return nil, fmt.Errorf("present %s %s: %w", scope.Season, scope.Stage, err)
		}
		rules, verified := a.rulesForSeason(scope.Season, scope.Stage)
		modified, dateOnly, err := a.stageLastModified(ctx, scope, data)
		if err != nil {
			return nil, fmt.Errorf("date %s %s: %w", scope.Season, scope.Stage, err)
		}
		if modified.After(latest) {
			latest = modified
		}
		lastMod := sitemapDate(modified, dateOnly)
		for _, link := range stageLinks(scope, rules, verified, presentation) {
			add(link.path, lastMod)
		}
		if matchPagesAvailable(scope) {
			for _, game := range data.Games {
				add(stageURL(scope.Season, scope.Entry.Slug)+"/matches/"+url.PathEscape(game.ASAID), lastMod)
			}
		}
	}
	// Model evaluation changes only with a deploy, so it names no date.
	add(modelEvaluationPath, "")
	for _, group := range exploreViewGroups {
		for _, view := range group.Views {
			add(exploreViewPath(view), sitemapDate(latest, false))
		}
	}
	if _, ok := a.store.(historicalStore); ok {
		// The Explore snapshot's archive, rather than a read of its own
		// (about 100 MB): one an archive change has outdated marks the
		// sitemap degraded, so it isn't kept.
		snapshot, err := a.exploreSnapshot(ctx)
		if err != nil {
			return nil, fmt.Errorf("load the Explore archive: %w", err)
		}
		pages, err := exploreTeamPages(snapshot.archive)
		if err != nil {
			return nil, fmt.Errorf("list Explore team pages: %w", err)
		}
		for _, page := range pages {
			add(page, sitemapDate(latest, false))
		}
	}
	return urls, nil
}

// lastChangeStore reads when a stage's data last changed. *cache.DB
// implements it.
type lastChangeStore interface {
	LastChange(ctx context.Context, season, stage string) (time.Time, bool, error)
}

// stageLastModified is when a stage's pages last changed: in the current
// season, when a sync last changed its data, so one that finds nothing new
// leaves the sitemap alone. An earlier season's data no longer changes, so it
// is the day of its last match (dateOnly). It is zero when unknown.
func (a *application) stageLastModified(ctx context.Context, scope requestCompetition, data cache.SeasonData) (modified time.Time, dateOnly bool, err error) {
	if isPastSeason(scope.Season, a.options.CurrentSeason) {
		for _, game := range data.Games {
			if kickoff, err := fixtures.ParseKickoff(game.KickoffUTC); err == nil && kickoff.After(modified) {
				modified = kickoff
			}
		}
		return modified, true, nil
	}
	store, ok := a.store.(lastChangeStore)
	if !ok {
		return time.Time{}, false, nil
	}
	modified, _, err = store.LastChange(ctx, scope.Season, scope.Stage)
	return modified, false, err
}

// sitemapDate formats a <lastmod>: a W3C date or date-time, or empty when
// unknown.
func sitemapDate(modified time.Time, dateOnly bool) string {
	switch {
	case modified.IsZero():
		return ""
	case dateOnly:
		return modified.UTC().Format(time.DateOnly)
	}
	return modified.UTC().Format(time.RFC3339)
}
