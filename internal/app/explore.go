package app

import (
	"encoding/json"
	"fmt"
	"net/http"
	"net/url"
	"strings"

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
	// Views is the view registry, for the tabs.
	Views []exploreViewGroup
	// Data links the browser payloads; see explore_data.go.
	Data exploreDataLinks
	// hasOtherBasis reports whether the page holds the other basis too, so
	// explore.js switches penalties in place. It is false when the selection
	// is invalid on that basis.
	hasOtherBasis bool
	// Other holds the server-rendered text and league rows on that basis,
	// rendered beside the page's own and shown by CSS after a switch.
	Other exploreOtherBasisView
	query url.Values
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
// selection form it belongs to when it sits outside that form.
type explorePenaltiesSwitch struct {
	PointsOnly, NonPenalty bool
	Form                   string
}

// PenaltiesSwitch is the data for the penaltiesSelect template.
func (p explorePage) PenaltiesSwitch(form string) explorePenaltiesSwitch {
	return explorePenaltiesSwitch{PointsOnly: p.PointsOnly, NonPenalty: p.NonPenalty, Form: form}
}

// PointsNoteShown reports whether the current view shows official points or
// ASA xPoints beside the non-penalty basis, so it must carry the points note.
func (p explorePage) PointsNoteShown(panel string) bool {
	view, _ := exploreViewFor(panel)
	return p.NonPenalty && p.View == panel && view.PointsNote.matches(p.query, view.Defaults) && !p.PointsOnly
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

// renderExplore renders the Explore page, or with data.Part one of its
// payloads.
//
// Everything it derives from the archive alone comes from the shared
// snapshot, which it must not modify.
func (a *application) renderExplore(w http.ResponseWriter, r *http.Request, snapshot *exploreSnapshot, basis history.ScoringBasis, data exploreDataRequest) {
	view := exploreRequestedView(r.URL.Query())
	descriptor, ok := exploreViewFor(view)
	if !ok {
		a.renderExploreBadRequest(w, r, unknownExploreViewError())
		return
	}
	// Both bases share this archive snapshot, allowing Team-seasons to switch
	// penalties in place. Points always keep all-shots eligibility.
	archive := snapshot.archive
	summaries := snapshot.summaries.on(basis)
	allSummaries, npSummaries := snapshot.summaries.all, snapshot.summaries.nonPenalty
	thresholds, err := exploreThresholdsFrom(r.URL.Path, r.URL.Query(), snapshot.thresholds)
	if err != nil {
		a.renderExploreBadRequest(w, r, err)
		return
	}
	teams, err := exploreTeamsFrom(r.URL.Query(), snapshot.teams)
	if err != nil {
		a.renderExploreBadRequest(w, r, err)
		return
	}
	skipsForecast := descriptor.SkipsForecast
	if data.Part != "" {
		skipsForecast = data.SkipForecast
	}
	page := explorePage{path: r.URL.Path, exploreScoringPage: exploreScoringPageFor(r.URL.Path, summaries, basis), exploreTeamsView: teams, View: view, ViewGroup: exploreGroupOf(view), PointsOnly: pointsOnlyExploreSelection(r.URL.Query()), Views: exploreViewGroups, query: r.URL.Query(), teamPaths: snapshot.teamPaths}
	// The Explore workspace keeps its own selection in the query, so the
	// penalties forms change only the penalties parameter.
	page.PenaltiesFormFields = exploreFormFields(withPenalties(r.URL.Query(), history.AllShots))
	page.exploreDistributionView, err = exploreDistribution(r.URL.Query(), page.Distributions)
	if err != nil {
		a.renderExploreBadRequest(w, r, err)
		return
	}
	page.exploreHomeAdvantageView, err = exploreHomeAdvantage(r.URL.Query(), snapshot.home.on(basis), basis)
	if err != nil {
		a.renderExploreBadRequest(w, r, err)
		return
	}
	// Head to head validates its shared team against official eligibility below.
	// Keep the other views' payload on the requested basis, including when they
	// are reached by an in-place tab switch from Head to head.
	profileQuery := r.URL.Query()
	if view == "head-to-head" || view == "season-trend" {
		profileQuery = cloneQuery(profileQuery)
	}
	if view == "head-to-head" {
		profileQuery.Del("team")
	}
	if view == "season-trend" {
		// `series` belongs to Season by season. Match by match carries valid
		// choices through its form, but ignores malformed carried values.
		ignoreInvalidExploreSeries(profileQuery)
	}
	page.exploreThresholdView = thresholds
	page.exploreTeamSeasonsView, err = exploreTeamSeasons(r.URL.Query(), snapshot.teamSeasons.all, snapshot.teamSeasons.nonPenalty)
	if err != nil {
		a.renderExploreBadRequest(w, r, err)
		return
	}
	officialQuery := cloneQuery(r.URL.Query())
	officialQuery.Del("penalties")
	if view == "season-trend" {
		ignoreInvalidExploreSeries(officialQuery)
	}
	officialTeams, err := exploreTeamsFrom(officialQuery, snapshot.teams)
	if err != nil {
		a.renderExploreBadRequest(w, r, err)
		return
	}
	// Parity is points-only, so it keeps all-shots eligibility on either
	// basis, like Team-seasons and thresholds.
	page.exploreParityView, err = exploreParity(r.URL.Query(), snapshot.parity, officialTeams.TeamSeasons)
	if err != nil {
		a.renderExploreBadRequest(w, r, err)
		return
	}
	officialProfile, err := exploreTeamHistory(officialQuery, officialTeams.TeamSeasons)
	if err != nil {
		a.renderExploreBadRequest(w, r, err)
		return
	}
	page.exploreTeamHistoryView, err = exploreTeamHistoryFor(profileQuery, teams.TeamSeasons, officialTeams.TeamSeasons)
	if err != nil {
		a.renderExploreBadRequest(w, r, err)
		return
	}
	page.exploreHeadToHeadView, err = exploreHeadToHead(r.URL.Query(), snapshot, officialProfile.HistoryTeam, officialProfile.HistoryTeamOptions)
	if err != nil {
		a.renderExploreBadRequest(w, r, err)
		return
	}
	page.exploreSeasonTrendView, err = exploreSeasonTrend(r.URL.Query(), teams, page.HistoryTeam)
	if err != nil {
		a.renderExploreBadRequest(w, r, err)
		return
	}
	if view == "season-trend" && r.URL.Query().Has("trend-sort") && r.URL.Query().Get("trend-sort") != page.TrendSort {
		query := r.URL.Query()
		query.Del("trend-sort")
		query.Del("trend-order")
		redirectRelative(w, exploreRedirectTarget(r.URL.Path, query.Encode(), page.teamPaths), http.StatusFound)
		return
	}
	if view == "season-trend" && page.TrendLegacySmoothing {
		query := r.URL.Query()
		query.Del("trend-mode")
		query.Del("window")
		query.Set("smoothing", page.TrendSmoothing)
		redirectRelative(w, exploreRedirectTarget(r.URL.Path, query.Encode(), page.teamPaths), http.StatusFound)
		return
	}
	// parseHeadToHeadSeries already normalized rendering and generated links.
	// After validating every selection, redirect explicit default/legacy URLs
	// to that same canonical state instead of only rendering it canonically.
	if view == "head-to-head" && r.URL.Query().Get("h2h-series") != "" && page.H2HSeries == "actual" {
		query := r.URL.Query()
		query.Del("h2h-series")
		redirectRelative(w, exploreRedirectTarget(r.URL.Path, query.Encode(), page.teamPaths), http.StatusFound)
		return
	}
	// Every selection is valid and canonical, so the request needs a render:
	// only now take a slot (renderLimiter.acquire). Redirects and validation
	// errors never wait for one.
	release, ok := a.exploreRenders.acquire(w, r)
	if !ok {
		return
	}
	defer release()
	// Validate selections before spending forecast capacity. Populate every
	// eligible active season once so browser selections retain one snapshot.
	// Historical thresholds never depend on forecast availability or capacity.
	updates := a.exploreUpdateTimes()
	if !skipsForecast {
		a.populateExploreForecastBenchmarks(r.Context(), &teams, archive, updates)
	}
	otherBasis, otherSummaries, otherTeams := history.NonPenalty, npSummaries, exploreTeamsView{}
	if basis.ExcludesPenalties() {
		otherBasis, otherSummaries, otherTeams = history.AllShots, allSummaries, officialTeams
	} else {
		otherTeams, err = exploreTeamsFrom(withPenalties(r.URL.Query(), otherBasis), snapshot.teams)
	}
	if err == nil && !skipsForecast {
		a.populateExploreForecastBenchmarks(r.Context(), &otherTeams, archive, updates)
	}
	var otherHome exploreHomeAdvantageView
	var otherDistribution exploreDistributionView
	otherScoring := exploreScoringPageFor(r.URL.Path, otherSummaries, otherBasis)
	if err == nil {
		otherHome, err = exploreHomeAdvantage(withPenalties(r.URL.Query(), otherBasis), snapshot.home.on(otherBasis), otherBasis)
	}
	if err == nil {
		otherDistribution, err = exploreDistribution(withPenalties(r.URL.Query(), otherBasis), otherScoring.Distributions)
	}
	if err == nil {
		page.Other = exploreOtherBasisView{
			ActiveStatus: otherScoring.ActiveStatus, XGIncomplete: otherScoring.XGIncomplete,
			Records: tagBasis(exploreRecords(otherSummaries), otherBasis), DistributionRows: tagBasis(otherDistribution.DistributionRows, otherBasis),
			HomeAdvantage: otherHome,
		}
		page.Other.HomeAdvantage.HomeAdvantageRows = tagBasis(otherHome.HomeAdvantageRows, otherBasis)
		page.hasOtherBasis = true
	}
	// The payloads hold no query-dependent selection, so every page on a
	// basis links the same ones, and the snapshot keeps each encoding. Only
	// an active season's forecast benchmarks can change without a new
	// snapshot, so they name the variant.
	values := map[string]exploreDataValue{
		"shared": {"", func() any {
			return exploreSharedData{H2H: page.H2HData, TeamSeasons: page.TeamSeasonsData, Thresholds: page.ThresholdData, Parity: page.ParityData, Views: exploreViewGroups, Teams: page.teamPaths.slugs, TitleSuffix: titleSuffix, MaxTitleLength: maxTitleLength}
		}},
		basisKey(basis): {exploreForecastVariant(teams, skipsForecast), func() any { return exploreBasisPayload(basis, summaries, teams) }},
	}
	if page.hasOtherBasis {
		values[basisKey(otherBasis)] = exploreDataValue{exploreForecastVariant(otherTeams, skipsForecast), func() any { return exploreBasisPayload(otherBasis, otherSummaries, otherTeams) }}
	}
	parts := make(map[string]exploreDataPart, len(values))
	for key, value := range values {
		if data.Part != "" && key != data.Part {
			continue
		}
		if parts[key], err = snapshot.part(exploreDataPartKey{part: key, variant: value.variant}, func() (exploreDataPart, error) { return encodeExploreData(value.value()) }); err != nil {
			a.renderExploreErrorWithCause(w, r, http.StatusInternalServerError, "Explore unavailable", err.Error(), err)
			return
		}
	}
	if data.Part != "" {
		writeExploreData(w, r, data, parts[data.Part])
		return
	}
	page.Data = exploreDataLinks{
		Shared: exploreDataURL(r.URL.Path, "shared", false, parts["shared"].version),
		Basis:  exploreDataURL(r.URL.Path, basisKey(basis), skipsForecast, parts[basisKey(basis)].version),
	}
	if page.hasOtherBasis {
		page.Data.Other = exploreDataURL(r.URL.Path, basisKey(otherBasis), skipsForecast, parts[basisKey(otherBasis)].version)
	}
	page.exploreTeamsView = teams
	page.exploreSeasonTrendView, _ = exploreSeasonTrend(r.URL.Query(), teams, page.HistoryTeam)
	page.exploreTeamRankingsView = exploreTeamRankings(teams, page.HistoryTeam)
	page.Title, page.Description = exploreViewMeta(descriptor, r.URL.Query(), page.HistoryTeam.Name, page.H2HTeam.Name, page.H2HPair.Opponent.Name)
	page.ScriptPath = staticURL(r.URL.Path, "explore.js")
	page.GeometryPath = staticURL(r.URL.Path, "explore-geometry.js")
	page.MarginsPath = staticURL(r.URL.Path, "explore-margins.js")
	page.ChartLibraryPath = staticURL(r.URL.Path, "vendor/chart.js-4.5.1/chart.umd.min.js")
	page.ChartLabelsPath = staticURL(r.URL.Path, "vendor/chartjs-plugin-datalabels-2.2.0/chartjs-plugin-datalabels.min.js")
	scope := a.requestScope(r)
	rules, verified := a.rulesForSeason(scope.Season, scope.Stage)
	presentation := seasonPresentation{Phase: seasonPhaseActive}
	for _, season := range archive {
		if season.Entry.Season == scope.Season && season.Entry.Stage == scope.Stage {
			presentation = classifySeasonPhase(season.Data, scope.Entry.Inventory)
			presentation.Historical = historicalCatalogScope(scope)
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
	page.resolveSelectionLinks()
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
// on the other basis, which is empty when the page has no other basis.
func (p explorePage) otherPair(text func(basis history.ScoringBasis, other bool) string) basisPair {
	other := ""
	if p.hasOtherBasis {
		other = text(otherBasisOf(p.Basis), true)
	}
	return p.Pair(text(p.Basis, false), other)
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

// ViewHref links a view's page from this one, keeping the penalties basis.
// The tabs link views without other selections, so search engines can follow
// them to each view's page.
//
// From a team's page, the other team views link that team's page.
func (p explorePage) ViewHref(key string) string {
	view, _ := exploreViewFor(key)
	target := exploreViewPath(view)
	if current, _ := exploreViewFor(p.View); current.TeamSegments > 0 && view.TeamSegments > 0 {
		if slug, ok := p.teamPaths.slug(p.query.Get("team")); ok {
			target += "/" + url.PathEscape(slug)
		}
	}
	href := relativeURL(p.path, target)
	if p.NonPenalty {
		href += "?" + penaltiesParam + "=" + penaltiesExclude
	}
	return href
}

// resolveSelectionLinks points the shown panel's selection links straight at
// the URLs they would redirect to, and leaves hidden panels' links without
// URLs. Nobody can follow a hidden link, but crawlers would combine each
// panel's selections with every other's. explore.js sets a panel's links
// whenever it shows the panel.
func (p *explorePage) resolveSelectionLinks() {
	resolve := func(panel string, link *string) {
		if p.View != panel {
			*link = ""
			return
		}
		*link = p.canonicalLink(*link)
	}
	for panel, columns := range map[string][]exploreTeamColumn{
		"teams": p.TeamColumns, "team-history": p.HistoryColumns, "head-to-head": p.H2HColumns,
		"distribution": p.DistributionColumns, "home-advantage": p.HomeAdvantageColumns,
		"parity": p.ParityColumns, "team-seasons": p.TeamSeasonsColumns,
	} {
		for i := range columns {
			resolve(panel, &columns[i].URL)
		}
	}
	for i := range p.TrendTableColumns {
		resolve("season-trend", &p.TrendTableColumns[i].URL)
	}
	for i := range p.ParityRows {
		resolve("parity", &p.ParityRows[i].SeasonURL)
	}
	for i := range p.ThresholdHeaders {
		resolve("thresholds", &p.ThresholdHeaders[i].URL)
	}
	for i := range p.ThresholdTableRows {
		resolve("thresholds", &p.ThresholdTableRows[i].URL)
	}
	for display, link := range p.TeamDisplayURLs {
		resolve("teams", &link)
		p.TeamDisplayURLs[display] = link
	}
}

// canonicalLink is the canonical URL, relative to the page, of a query-only
// selection link. Each link keeps the teams the page names: a hidden panel may
// fill in another default team, which would make a link on one pair's page
// open another pair, or a team against itself.
func (p *explorePage) canonicalLink(link string) string {
	rawQuery, isQuery := strings.CutPrefix(link, "?")
	if !isQuery {
		return link
	}
	query, err := url.ParseQuery(rawQuery)
	if err != nil {
		return link
	}
	view, _ := exploreViewFor(p.View)
	query.Set("view", view.Key)
	for _, name := range exploreTeamParams[:view.TeamSegments] {
		if values, named := p.query[name]; named {
			query[name] = values
		}
	}
	return exploreRedirectTarget(p.path, query.Encode(), p.teamPaths)
}

// exploreViewMeta is a view page's title and meta description. A page that
// names its team, and for Head to head its opponent, names them too.
func exploreViewMeta(view exploreView, query url.Values, historyTeam, h2hTeam, opponent string) (title, description string) {
	team := historyTeam
	if view.Key == "head-to-head" {
		team = h2hTeam
	}
	switch {
	case view.TeamSegments == 0 || !query.Has("team") || team == "":
		return view.Title, view.Description
	case view.TeamSegments > 1 && query.Has("opponent") && opponent != "":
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
