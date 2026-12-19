package app

import (
	"encoding/json"
	"fmt"
	"net/http"
	"net/url"

	"github.com/jrduncans/nwsl-season/internal/competition"
	"github.com/jrduncans/nwsl-season/internal/history"
)

type explorePage struct {
	pageHead
	// path is the request path, which view links are relative to.
	path string
	exploreScoringPage
	exploreDistributionView
	exploreHomeAdvantageView
	exploreParityView
	exploreThresholdView
	exploreTeamSeasonsView
	exploreHeadToHeadView
	exploreTeamsView
	exploreTeamHistoryView
	exploreSeasonTrendView
	exploreTeamRankingsView
	View                              string
	ViewGroup                         string
	PointsOnly                        bool
	Records                           []exploreRecord
	ChartData                         []exploreChartRecord
	ChartLibraryPath, ChartLabelsPath string
	// GeometryPath is the versioned link to explore-geometry.js, which must
	// load before explore.js (the page's ScriptPath).
	GeometryPath string
	MarginsPath  string
	// PendingPath is the versioned link to explore-pending.js, which runs
	// before the page's content is painted.
	PendingPath string
	// Views is the view registry, for the tabs.
	Views []exploreViewGroup
	// Data links the browser payloads; see explore_data.go.
	Data exploreDataLinks
	// Other holds the server-rendered text and league rows on that basis,
	// rendered beside the page's own and shown by CSS after a switch.
	Other exploreOtherBasisView
	// selection is what the path names.
	selection exploreSelection
	// teamPaths names teams in team views' paths.
	teamPaths exploreTeamPaths
}

// exploreOtherBasisView is what the league views render on the other basis.
// Rows carry their basis key for data-basis-only.
type exploreOtherBasisView struct {
	ActiveStatus     string
	XGIncomplete     bool
	Records          []exploreRecord
	DistributionRows []exploreDistributionSeason
	HomeAdvantage    exploreHomeAdvantageView
}

// tableLabel names a values-table disclosure by its row count, such as
// "Table: all 10 seasons", or "Table: 1 season" for a single row.
func tableLabel(rows int, noun string) string {
	if rows == 1 {
		return "Table: 1 " + noun
	}
	plural := noun + "s"
	if noun == "match" {
		plural = "matches"
	}
	return fmt.Sprintf("Table: all %d %s", rows, plural)
}

// TableLabel is tableLabel for templates.
func (explorePage) TableLabel(rows int, noun string) string { return tableLabel(rows, noun) }

// DistributionTableLabel names Goal distribution's values table on both
// bases, since a season can lack complete non-penalty data.
func (p explorePage) DistributionTableLabel() basisPair {
	return p.otherPair(func(_ history.ScoringBasis, other bool) string {
		if other {
			return tableLabel(len(p.Other.DistributionRows), "season")
		}
		return tableLabel(len(p.DistributionRows), "season")
	})
}

// HomeTableLabel names Home advantage's values table on both bases.
func (p explorePage) HomeTableLabel() basisPair {
	return p.otherPair(func(_ history.ScoringBasis, other bool) string {
		if other {
			return tableLabel(len(p.Other.HomeAdvantage.HomeAdvantageRows), "season")
		}
		return tableLabel(len(p.HomeAdvantageRows), "season")
	})
}

// basisKey names a basis in data-basis and data-basis-only.
func basisKey(basis history.ScoringBasis) string {
	if basis.ExcludesPenalties() {
		return "non-penalty"
	}
	return "all"
}

// BasisKey names the page's basis for data-basis.
func (p explorePage) BasisKey() string { return basisKey(p.Basis) }

// XGIncompleteNote is Scoring trend's incomplete-xG note on both bases.
func (p explorePage) XGIncompleteNote() basisPair {
	note := func(incomplete bool, basis history.ScoringBasis) string {
		if !incomplete {
			return ""
		}
		return basisText(basis, "Some seasons have no complete xG average; their goals remain available.")
	}
	return p.otherPair(func(basis history.ScoringBasis, other bool) string {
		if other {
			return note(p.Other.XGIncomplete, basis)
		}
		return note(p.XGIncomplete, basis)
	})
}

func otherBasisOf(basis history.ScoringBasis) history.ScoringBasis {
	if basis.ExcludesPenalties() {
		return history.AllShots
	}
	return history.NonPenalty
}

// exploreBasisData is every payload that changes with the scoring basis.
type exploreBasisData struct {
	// DefaultTeamSeason is the season an unspecified season takes on this
	// basis when the query names none. The default team is the same on both
	// bases.
	DefaultTeamSeason string                       `json:"defaultTeamSeason"`
	ChartData         []exploreChartRecord         `json:"chartData"`
	TeamSeasons       []exploreTeamSeason          `json:"teamSeasons"`
	HistoryContext    [4]exploreMetricContext      `json:"historyContext"`
	HomeAdvantage     []exploreHomeAdvantageRecord `json:"homeAdvantage"`
}

// explorePenaltiesSwitch is the Exclude penalties switch. Form names the
// control group it belongs to when it sits outside that group.
type explorePenaltiesSwitch struct {
	PointsOnly bool
	Form       string
}

// PenaltiesSwitch is the data for the penaltiesSelect template.
func (p explorePage) PenaltiesSwitch(form string) explorePenaltiesSwitch {
	return explorePenaltiesSwitch{PointsOnly: p.PointsOnly, Form: form}
}

type exploreChartRecord struct {
	Season string   `json:"season"`
	Played int      `json:"played"`
	Active bool     `json:"active"`
	Goals  *float64 `json:"goals"`
	XG     *float64 `json:"xg"`
	Gap    *float64 `json:"gap"`
	Bins   [5]int   `json:"bins"`
}

type exploreRecord struct {
	// Basis is the row's basis key; see tagBasis.
	Basis                                           string
	Season                                          string
	Played                                          int
	GoalsPerMatch, XGPerMatch, GoalsMinusXGPerMatch string
	Goals, XG, Gap                                  *float64
}

// renderExplore renders the Explore page for the path's selection, or with
// data.Part one of its payloads. The page shows each path's default on the
// all-shots basis; explore.js applies every other choice from the URL
// fragment, redrawing from the payloads, which carry both bases.
//
// Everything it derives from the archive alone comes from the shared
// snapshot, which it must not modify. A path's team or opponent that the
// archive can't show is a 404.
func (a *application) renderExplore(w http.ResponseWriter, r *http.Request, snapshot *exploreSnapshot, selection exploreSelection, data exploreDataRequest) {
	descriptor, _ := exploreViewFor(selection.View)
	basis, otherBasis := history.AllShots, history.NonPenalty
	archive := snapshot.archive
	summaries, otherSummaries := snapshot.summaries.all, snapshot.summaries.nonPenalty
	teams := exploreTeamsFrom(selection, basis, snapshot.teams)
	otherTeams := exploreTeamsFrom(selection, otherBasis, snapshot.teams)
	skipsForecast := descriptor.SkipsForecast
	if data.Part != "" {
		skipsForecast = data.SkipForecast
	}
	page := explorePage{path: r.URL.Path, exploreScoringPage: exploreScoringPageFor(r.URL.Path, summaries, basis), View: selection.View, ViewGroup: exploreGroupOf(selection.View), PointsOnly: pointsOnlyExploreSelection(url.Values{"view": {selection.View}}), Views: exploreViewGroups, selection: selection, teamPaths: snapshot.teamPaths}
	page.exploreDistributionView = exploreDistribution(basis, page.Distributions)
	page.exploreHomeAdvantageView = exploreHomeAdvantage(snapshot.home.on(basis), basis)
	page.exploreThresholdView = exploreThresholdsFrom(r.URL.Path, snapshot.thresholds)
	page.exploreTeamSeasonsView = exploreTeamSeasons(snapshot.teamSeasons.all, snapshot.teamSeasons.nonPenalty)
	// Parity is points-only, so it keeps all-shots eligibility, like
	// Team-seasons and thresholds.
	page.exploreParityView = exploreParity(snapshot.parity, teams.TeamSeasons)
	// Head to head's team is the path's; Season by season keeps its default
	// team on Head to head's pages.
	profile, err := exploreTeamHistory(selection.Team, basis, teams.TeamSeasons, teams.TeamSeasons)
	if err != nil {
		a.notFound(w, r)
		return
	}
	page.exploreTeamHistoryView = profile
	if selection.View == "head-to-head" {
		page.exploreTeamHistoryView, _ = exploreTeamHistory("", basis, teams.TeamSeasons, teams.TeamSeasons)
	}
	page.exploreHeadToHeadView, err = exploreHeadToHead(selection.Opponent, snapshot, profile.HistoryTeam, profile.HistoryTeamOptions)
	if err != nil {
		a.notFound(w, r)
		return
	}
	// The path is valid, so the request needs a render: only now take a slot
	// (renderLimiter.acquire). Redirects and 404s never wait for one.
	release, ok := a.exploreRenders.acquire(w, r)
	if !ok {
		return
	}
	defer release()
	// Populate every eligible active season once so browser selections
	// retain one snapshot. Historical thresholds never depend on forecast
	// availability or capacity.
	if !skipsForecast {
		a.populateExploreForecastBenchmarks(r.Context(), &teams, archive)
		a.populateExploreForecastBenchmarks(r.Context(), &otherTeams, archive)
	}
	otherScoring := exploreScoringPageFor(r.URL.Path, otherSummaries, otherBasis)
	otherHome := exploreHomeAdvantage(snapshot.home.on(otherBasis), otherBasis)
	otherDistribution := exploreDistribution(otherBasis, otherScoring.Distributions)
	page.Other = exploreOtherBasisView{
		ActiveStatus: otherScoring.ActiveStatus, XGIncomplete: otherScoring.XGIncomplete,
		Records: tagBasis(exploreRecords(otherSummaries), otherBasis), DistributionRows: tagBasis(otherDistribution.DistributionRows, otherBasis),
		HomeAdvantage: otherHome,
	}
	page.Other.HomeAdvantage.HomeAdvantageRows = tagBasis(otherHome.HomeAdvantageRows, otherBasis)
	// The payloads hold no path-dependent selection, so every page links the
	// same ones, and the snapshot keeps each encoding. Only an active
	// season's forecast benchmarks can change without a new snapshot, so
	// they name the variant.
	values := map[string]exploreDataValue{
		"shared": {"", func() any {
			return exploreSharedData{H2H: page.H2HData, TeamSeasons: page.TeamSeasonsData, Thresholds: page.ThresholdData, Parity: page.ParityData, Views: exploreViewGroups, Teams: page.teamPaths.slugs, TitleSuffix: titleSuffix, MaxTitleLength: maxTitleLength}
		}},
		basisKey(basis):      {exploreForecastVariant(teams, skipsForecast), func() any { return exploreBasisPayload(basis, summaries, teams) }},
		basisKey(otherBasis): {exploreForecastVariant(otherTeams, skipsForecast), func() any { return exploreBasisPayload(otherBasis, otherSummaries, otherTeams) }},
	}
	parts := make(map[string]versionedData, len(values))
	for key, value := range values {
		if data.Part != "" && key != data.Part {
			continue
		}
		if parts[key], err = snapshot.part(exploreDataPartKey{part: key, variant: value.variant}, func() (versionedData, error) { return encodeExploreData(value.value()) }); err != nil {
			a.renderExploreErrorWithCause(w, r, http.StatusInternalServerError, "Explore unavailable", serverErrorMessage, err)
			return
		}
	}
	if data.Part != "" {
		writeVersionedData(w, r, a.cachePolicy(), pageExplore, data.File, data.Version, parts[data.Part])
		return
	}
	page.Data = exploreDataLinks{
		Shared: exploreDataURL(r.URL.Path, "shared", false, parts["shared"].version),
		Basis:  exploreDataURL(r.URL.Path, basisKey(basis), skipsForecast, parts[basisKey(basis)].version),
		Other:  exploreDataURL(r.URL.Path, basisKey(otherBasis), skipsForecast, parts[basisKey(otherBasis)].version),
	}
	page.exploreTeamsView = teams
	page.exploreSeasonTrendView = exploreSeasonTrend(basis, teams, page.HistoryTeam)
	page.exploreTeamRankingsView = exploreTeamRankings(teams, page.HistoryTeam)
	page.Title, page.Description = exploreViewMeta(descriptor, selection, page.HistoryTeam.Name, page.H2HTeam.Name, page.H2HPair.Opponent.Name)
	page.ScriptPath = staticURL(r.URL.Path, "explore.js")
	if entry, ok := competition.Lookup(a.options.CurrentSeason, "Regular Season"); ok {
		page.LastFetchedKey = lastFetchedKey(entry.Season, entry.Slug)
	}
	page.GeometryPath = staticURL(r.URL.Path, "explore-geometry.js")
	page.PendingPath = staticURL(r.URL.Path, "explore-pending.js")
	page.MarginsPath = staticURL(r.URL.Path, "explore-margins.js")
	page.ChartLibraryPath = staticURL(r.URL.Path, "vendor/chart.js-4.5.1/chart.umd.min.js")
	page.ChartLabelsPath = staticURL(r.URL.Path, "vendor/chartjs-plugin-datalabels-2.2.0/chartjs-plugin-datalabels.min.js")
	scope := a.requestScope(r)
	rules, verified := a.rulesForSeason(scope.Season, scope.Stage)
	presentation := seasonPresentation{Phase: seasonPhaseActive}
	for _, season := range archive {
		if season.Entry.Season == scope.Season && season.Entry.Stage == scope.Stage {
			// The stage pages' own presentation, so Explore links the same
			// pages; for the Regular Season it reads nothing beyond the archive.
			if presentation, _, err = a.stagePresentation(r.Context(), scope, season.Data); err != nil {
				a.renderExploreErrorWithCause(w, r, http.StatusInternalServerError, "Explore unavailable", serverErrorMessage, err)
				return
			}
			break
		}
	}
	page.Navigation = seasonNavigationForPresentation(r.URL.Path, scope, "/explore", rules, verified, presentation)

	// Retain the existing calculation and eligibility rules, while keeping the
	// public workspace independent of historical selection and inventory styling.
	page.Records = tagBasis(exploreRecords(summaries), basis)
	page.DistributionRows = tagBasis(page.DistributionRows, basis)
	page.HomeAdvantageRows = tagBasis(page.HomeAdvantageRows, basis)
	page.ChartData = exploreChartRecords(summaries)
	a.render(w, r, "explore", &page)
}

// exploreChartRecords is Scoring trend and Goal distribution's payload.
func exploreChartRecords(summaries []history.SeasonScoring) []exploreChartRecord {
	var records []exploreChartRecord
	for _, summary := range summaries {
		if summary.PlotEligible {
			records = append(records, exploreChartRecord{
				Season: summary.Season, Played: summary.Played, Active: summary.InProgress(),
				Goals: summary.GoalsPerMatch, XG: summary.XGPerMatch, Gap: summary.GoalsMinusXGPerMatch, Bins: summary.GoalBins,
			})
		}
	}
	return records
}

// exploreRecords is the Scoring table's rows.
func exploreRecords(summaries []history.SeasonScoring) []exploreRecord {
	var records []exploreRecord
	for _, summary := range summaries {
		if !summary.PlotEligible {
			continue
		}
		records = append(records, exploreRecord{
			Season: summary.Season, Played: summary.Played,
			GoalsPerMatch: scoringRateText(summary.GoalsPerMatch), XGPerMatch: scoringRateText(summary.XGPerMatch),
			GoalsMinusXGPerMatch: scoringRateText(summary.GoalsMinusXGPerMatch),
			Goals:                summary.GoalsPerMatch, XG: summary.XGPerMatch, Gap: summary.GoalsMinusXGPerMatch,
		})
	}
	return records
}

// basisRow is a league table row that names its scoring basis.
type basisRow interface {
	exploreRecord | exploreDistributionSeason | exploreHomeAdvantageRow
}

// tagBasis marks league table rows with their basis, so the page can hold
// both bases' rows and show one.
func tagBasis[Row basisRow](rows []Row, basis history.ScoringBasis) []Row {
	key := basisKey(basis)
	tagged := make([]Row, len(rows))
	for i, row := range rows {
		switch typed := any(&row).(type) {
		case *exploreRecord:
			typed.Basis = key
		case *exploreDistributionSeason:
			typed.Basis = key
		case *exploreHomeAdvantageRow:
			typed.Basis = key
		}
		tagged[i] = row
	}
	return tagged
}

// otherPair pairs a text built on the page's basis with the same text built
// on the other basis.
func (p explorePage) otherPair(text func(basis history.ScoringBasis, other bool) string) basisPair {
	return p.Pair(text(p.Basis, false), text(otherBasisOf(p.Basis), true))
}

// ActiveStatusNote is Scoring trend's in-progress note on both bases.
func (p explorePage) ActiveStatusNote() basisPair {
	return p.otherPair(func(_ history.ScoringBasis, other bool) string {
		if other {
			return p.Other.ActiveStatus
		}
		return p.ActiveStatus
	})
}

// HomeNotes are Home advantage's coverage and in-progress notes on both
// bases.
func (p explorePage) HomeNotes() []basisPair {
	view := func(other bool) exploreHomeAdvantageView {
		if other {
			return p.Other.HomeAdvantage
		}
		return p.exploreHomeAdvantageView
	}
	return []basisPair{
		p.otherPair(func(basis history.ScoringBasis, other bool) string {
			if missing := view(other).HomeAdvantageXGMissing; missing != "" {
				return fmt.Sprintf("%s is incomplete in %s, so those seasons have no %[1]s mark.", basisText(basis, "xG"), missing)
			}
			return ""
		}),
		p.otherPair(func(_ history.ScoringBasis, other bool) string {
			if missing := view(other).HomeAdvantageXPointsMissing; missing != "" {
				return fmt.Sprintf("xPoints is incomplete in %s, so those seasons have no xPoints mark.", missing)
			}
			return ""
		}),
		p.otherPair(func(_ history.ScoringBasis, other bool) string { return view(other).HomeAdvantageActiveStatus }),
	}
}

// ViewHref links a view's page from this one. The tabs link views without
// other selections, so search engines can follow them to each view's page;
// explore.js adds the visitor's choices.
//
// From a team's page, the other team views link that team's page.
func (p explorePage) ViewHref(key string) string {
	view, _ := exploreViewFor(key)
	target := exploreViewPath(view)
	if current, _ := exploreViewFor(p.View); current.TeamSegments > 0 && view.TeamSegments > 0 {
		if slug, ok := p.teamPaths.slug(p.selection.Team); ok {
			target += "/" + url.PathEscape(slug)
		}
	}
	return relativeURL(p.path, target)
}

// exploreViewMeta is a view page's title and meta description. A page that
// names its team, and for Head to head its opponent, names them too, and a
// season page names its season.
func exploreViewMeta(view exploreView, selection exploreSelection, historyTeam, h2hTeam, opponent string) (title, description string) {
	team := historyTeam
	if view.Key == "head-to-head" {
		team = h2hTeam
	}
	switch {
	case selection.Season != "" && selection.Team != "" && team != "":
		return fmt.Sprintf(view.TeamSeasonTitle, team, selection.Season), fmt.Sprintf(view.TeamSeasonDescription, team, selection.Season)
	case selection.Season != "":
		return fmt.Sprintf(view.SeasonTitle, selection.Season), fmt.Sprintf(view.SeasonDescription, selection.Season)
	case view.TeamSegments == 0 || selection.Team == "" || team == "":
		return view.Title, view.Description
	case view.TeamSegments > 1 && selection.Opponent != "" && opponent != "":
		return fmt.Sprintf(view.PairTitle, team, opponent), fmt.Sprintf(view.PairDescription, team, opponent)
	}
	return fmt.Sprintf(view.TeamTitle, team), fmt.Sprintf(view.TeamDescription, team)
}

// exploreDataValue is a payload Explore links and the forecast variant that
// keys its encoding (exploreDataPartKey).
type exploreDataValue struct {
	variant string
	value   func() any
}

// exploreForecastVariant names the forecast benchmarks a basis payload
// carries: "off" when it skips them, otherwise their encoding for active
// seasons, which is empty when no season is active.
func exploreForecastVariant(teams exploreTeamsView, skipsForecast bool) string {
	if skipsForecast {
		return "off"
	}
	var active []exploreTeamSeason
	for _, season := range teams.TeamSeasons {
		if season.Active {
			active = append(active, exploreTeamSeason{Season: season.Season, Benchmarks: season.Benchmarks})
		}
	}
	if len(active) == 0 {
		return ""
	}
	body, err := json.Marshal(active)
	if err != nil {
		return "unencodable"
	}
	return string(body)
}
