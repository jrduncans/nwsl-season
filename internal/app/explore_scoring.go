package app

import (
	"context"
	"fmt"
	"math"
	"net/http"
	"regexp"
	"slices"
	"strconv"
	"strings"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/history"
	"github.com/jrduncans/nwsl-season/internal/telemetry"
)

var seasonYearPattern = regexp.MustCompile(`^[0-9]{4}$`)

// historicalStore is deliberately optional: Explore is available only to
// cache implementations that can supply one coherent historical snapshot.
// It must not fall back to individual season reads.
type historicalStore interface {
	HistoricalRegularSeasons(context.Context) ([]cache.HistoricalSeason, error)
}

// legacyHistory redirects the retired History scoring page to Explore's
// Scoring trend.
func (a *application) legacyHistory(w http.ResponseWriter, r *http.Request) {
	trend, _ := exploreViewFor("trend")
	redirectRelative(w, relativeURL(r.URL.Path, exploreViewPath(trend)), http.StatusMovedPermanently)
}

// exploreSelectionFromPath resolves what a request's path names. The query
// string is ignored. Each view has its own path, with the default view at
// bare /explore; a team view's page may name its team after the slug, as
// Head to head's may its opponent after that; and a SeasonSegment view's page
// may end with a season (parseExplorePath).
//
// A renamed team's former slug redirects to its current one. Unknown view or
// team slugs, and seasons outside the regular-season catalog, are 404s.
func (a *application) exploreSelectionFromPath(w http.ResponseWriter, r *http.Request, snapshot *exploreSnapshot) (exploreSelection, bool) {
	var parts []string
	for _, name := range []string{"slug", "team", "opponent"} {
		if part := r.PathValue(name); part != "" {
			parts = append(parts, part)
		}
	}
	parsed, ok := parseExplorePath(parts)
	if !ok {
		http.NotFound(w, r)
		return exploreSelection{}, false
	}
	selection := exploreSelection{View: parsed.view.Key, Season: parsed.season}
	if selection.Season != "" && !exploreSeasonValid(snapshot, selection.Season) {
		http.NotFound(w, r)
		return exploreSelection{}, false
	}
	renamed := false
	for i, segment := range parsed.teams {
		id, current, known := snapshot.teamPaths.resolve(segment)
		if !known {
			http.NotFound(w, r)
			return exploreSelection{}, false
		}
		renamed = renamed || !current
		if i == 0 {
			selection.Team = id
		} else {
			selection.Opponent = id
		}
	}
	if renamed {
		redirectRelative(w, relativeURL(r.URL.Path, exploreSelectionPath(selection, snapshot.teamPaths)), http.StatusPermanentRedirect)
		return exploreSelection{}, false
	}
	return selection, true
}

// exploreSeasonValid reports whether a season path names a regular season
// that Compare teams offers, which includes seasons without a comparison: the
// page shows their empty state.
func exploreSeasonValid(snapshot *exploreSnapshot, season string) bool {
	return slices.ContainsFunc(snapshot.teams.all.seasons, func(row exploreTeamSeason) bool { return row.Season == season })
}

func (a *application) explore(w http.ResponseWriter, r *http.Request) {
	snapshot, err := a.exploreSnapshot(r.Context())
	if err != nil {
		if r.Context().Err() != nil {
			// The client went away while waiting; the build carries on. A
			// canceled context logs at DEBUG.
			recordPageLoadError(r, err, telemetry.ErrorTypeCanceled)
			return
		}
		status, message, cause := exploreSnapshotFailure(err)
		a.renderExploreErrorWithCause(w, r, status, "Explore unavailable", message, cause)
		return
	}
	// Team slugs and seasons come from the archive, so the path is resolved
	// once it has loaded.
	selection, ok := a.exploreSelectionFromPath(w, r, snapshot)
	if !ok {
		return
	}
	a.renderExplore(w, r, snapshot, selection, exploreDataRequest{})
}

// renderExploreErrorWithCause records cause on the request span when status
// is a server error, then renders the Explore error page.
func (a *application) renderExploreErrorWithCause(w http.ResponseWriter, r *http.Request, status int, title, message string, cause error) {
	if status >= http.StatusInternalServerError && cause != nil {
		recordPageLoadError(r, cause, telemetry.ErrorTypeOther)
	}
	w.Header().Set("Content-Type", "text/html; charset=utf-8")
	w.WriteHeader(status)
	a.renderErrorPage(w, r, errorPage{
		Title: title, Message: message,
		HomePath: relativeURL(r.URL.Path, "/"), StylesheetPath: staticURL(r.URL.Path, "site.css"), ScriptPath: staticURL(r.URL.Path, "standings.js"),
		Navigation: []navigationItem{
			{Label: "Standings", Path: relativeURL(r.URL.Path, "/")},
			{Label: "Explore", Path: relativeURL(r.URL.Path, "/explore"), Current: true},
		},
		CatalogPage: true,
	})
}

// exploreScoringPage is the league-scoring part of the Explore page: the
// Scoring trend status, the goal distribution, and the scoring basis shared by
// every view.
type exploreScoringPage struct {
	Title, HomePath, StylesheetPath, ScriptPath string
	CatalogPage                                 bool
	Navigation                                  []navigationItem
	// HasTrendData is true when at least one season can be plotted on the
	// Scoring trend; ActiveStatus names plotted seasons still in progress.
	HasTrendData        bool
	ActiveStatus        string
	XGIncomplete        bool
	Distributions       []exploreDistributionSeason
	HasDistributionBars bool
	// Basis is the scoring basis of every figure on the page.
	Basis      history.ScoringBasis
	NonPenalty bool
}

// PointsNote says that official points and ASA xPoints keep penalties.
func (exploreScoringPage) PointsNote() string { return pointsBasisNote }

// GoalsWord names the goals being counted: "goals" or "non-penalty goals".
func (p exploreScoringPage) GoalsWord() string {
	if p.NonPenalty {
		return "non-penalty goals"
	}
	return "goals"
}

// T rewrites a label for the page's scoring basis.
func (p exploreScoringPage) T(text string) string { return basisText(p.Basis, text) }

// basisPair is one text on each scoring basis. The "basisText" template
// renders both and CSS shows the page's basis (the data-basis attribute
// explore.js updates when it switches basis in place), so the switch needs no
// server render.
type basisPair struct{ All, NP string }

// Both is a label on both bases.
func (exploreScoringPage) Both(text string) basisPair {
	return basisPair{All: text, NP: basisText(history.NonPenalty, text)}
}

// Pair orients a text on the page's basis and the same text on the other
// basis as a basisPair.
func (p exploreScoringPage) Pair(current, other string) basisPair {
	if p.NonPenalty {
		return basisPair{All: other, NP: current}
	}
	return basisPair{All: current, NP: other}
}

// NP is a label on the non-penalty basis, for data-aria-np.
func (exploreScoringPage) NP(text string) string { return basisText(history.NonPenalty, text) }

type exploreDistributionSeason struct {
	// Basis is the row's basis key; see tagBasis.
	Basis                  string
	Season, AccessibleName string
	GoalsName              string
	Total                  int
	GoalsEligible          bool
	Segments               []exploreDistributionSegment
}

type exploreDistributionSegment struct {
	Index    int
	Label    string
	Count    int
	Percent  string
	X, Width string
	HasWidth bool
}

func exploreScoringPageFor(fromPath string, summaries []history.SeasonScoring, basis history.ScoringBasis) exploreScoringPage {
	page := exploreScoringPage{
		HomePath:       relativeURL(fromPath, "/"),
		StylesheetPath: staticURL(fromPath, "site.css"),
		CatalogPage:    true,
		Basis:          basis,
		NonPenalty:     basis.ExcludesPenalties(),
		Distributions:  make([]exploreDistributionSeason, 0, len(summaries)),
	}
	active := []string{}
	for _, summary := range summaries {
		if summary.PlotEligible && summary.GoalsPerMatch != nil && !math.IsNaN(*summary.GoalsPerMatch) && !math.IsInf(*summary.GoalsPerMatch, 0) && *summary.GoalsPerMatch >= 0 {
			page.HasTrendData = true
			if summary.InProgress() {
				active = append(active, fmt.Sprintf("%s: in progress through %d matches", summary.Season, summary.Played))
			}
		}
		if summary.PlotEligible && summary.XGPerMatch == nil {
			page.XGIncomplete = true
		}
		distribution := exploreDistributionSeasonFor(summary)
		page.Distributions = append(page.Distributions, distribution)
		if distribution.GoalsEligible {
			page.HasDistributionBars = true
		}
	}
	page.ActiveStatus = strings.Join(active, "; ")
	return page
}

func scoringRateText(value *float64) string {
	if value == nil {
		return "Unavailable"
	}
	return fmt.Sprintf("%.2f", *value)
}

func exploreDistributionSeasonFor(summary history.SeasonScoring) exploreDistributionSeason {
	segments := make([]exploreDistributionSegment, 0, len(summary.GoalBins))
	parts := make([]string, 0, len(summary.GoalBins))
	position := 0.0
	// Non-penalty bins count only matches with a penalty breakdown.
	covered := summary.Played
	goalsName := "goals"
	if summary.Basis.ExcludesPenalties() {
		covered = summary.GoalsCovered
		goalsName = "non-penalty goals"
	}
	for index, count := range summary.GoalBins {
		label := goalBinLabel(index)
		percent := binPercent(count, covered)
		width := "0"
		if covered > 0 {
			width = formatChartNumber(float64(count) / float64(covered) * 100)
		}
		segments = append(segments, exploreDistributionSegment{Index: index, Label: label, Count: count, Percent: percent, X: formatChartNumber(position), Width: width, HasWidth: count > 0})
		parts = append(parts, fmt.Sprintf("%s %s: %d matches (%s)", label, goalsName, count, percent))
		if covered > 0 {
			position += float64(count) / float64(covered) * 100
		}
	}
	return exploreDistributionSeason{
		Season:         summary.Season,
		AccessibleName: fmt.Sprintf("%s: %s; %d completed matches total", summary.Season, strings.Join(parts, ", "), covered),
		Total:          covered, GoalsEligible: summary.PlotEligible && covered > 0, Segments: segments,
		GoalsName: goalsName,
	}
}

func formatChartNumber(value float64) string {
	return strconv.FormatFloat(value, 'f', -1, 64)
}

func goalBinLabel(index int) string {
	if index >= 4 {
		return "4+"
	}
	return fmt.Sprint(index)
}

func binPercent(count, played int) string {
	if played == 0 {
		return "Unavailable"
	}
	return fmt.Sprintf("%.1f%%", float64(count)/float64(played)*100)
}

// TrendMetricControl picks Scoring trend's series. Only explore.js draws the
// chart, so the radios join no form and the script selects the URL's metric.
func (exploreScoringPage) TrendMetricControl() exploreSegmentGroup {
	return exploreSegmentGroup{Legend: "Show", Name: "metric", Options: exploreSegments("compare",
		exploreSegment{Value: "compare", Label: "Goals and xG"}, exploreSegment{Value: "goals", Label: "Goals"},
		exploreSegment{Value: "xg", Label: "xG"}, exploreSegment{Value: "gap", Label: "Goals − xG"})}
}
