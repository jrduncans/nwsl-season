//go:build e2e

package e2e

// Scenarios with past seasons, for Explore. The static site's preview makes them up
// (publisher/examples/preview_tests/scenarios.rs).
const (
	scenarioTeams       = "teams"
	scenarioTeamHistory = "team-history"
	scenarioNoXG        = "no-xg"
	scenarioSeasonTrend = "season-trend"
	scenarioOverview    = "overview"
	scenarioThresholds  = "thresholds"
	scenarioEmpty       = "empty"
	scenarioSingle      = "single"
	// The first meeting of Bay and Houston in 2025 has no xG.
	scenarioMeetingWithoutXG = "teams-meeting-without-xg"
	// No match has a penalty split, so non-penalty values are unavailable.
	scenarioNoPenaltySplit = "team-history-no-penalty-split"
	// Portland has only home matches against Washington, so that Away is empty.
	scenarioPortlandHosts = "team-history-portland-hosts"
	// Portland and Boston Legacy have their first match in the last round.
	scenarioFirstMeeting = "team-history-first-meeting"
	// Only 2025, for a chart with both end labels and nothing left out between.
	scenarioOneSeason = "team-history-one-season"
	// Each team has played eight matches of 2026.
	scenarioEarly = "team-history-early"
	// No match has xG.
	scenarioTrendNoXG = "season-trend-no-xg"
	// 2026 has no expected points, and no stadium is a known one.
	scenarioTrendNoXPoints = "season-trend-no-xpoints"
)

// explorePointsOnlyCase describes whether one Explore URL has only points, and so hides
// the Penalties choice.
type explorePointsOnlyCase struct {
	Query      string
	Selector   string
	PointsOnly bool
}

// explorePointsOnlyCases covers explore.js's points-only rule.
func explorePointsOnlyCases() []explorePointsOnlyCase {
	return []explorePointsOnlyCase{
		{Query: "", Selector: `[data-panel=teams] .penalties-select`},
		{Query: "view=trend&metric=goals", Selector: `[data-panel=trend] .penalties-select`},
		{Query: "view=parity", Selector: `[data-panel=parity] .penalties-select`, PointsOnly: true},
		{Query: "view=teams&measure=points", Selector: `[data-panel=teams] .penalties-select`, PointsOnly: true},
		{Query: "view=teams&measure=points&display=gap", Selector: `[data-panel=teams] .penalties-select`, PointsOnly: true},
		{Query: "view=teams&measure=points&display=scatter", Selector: `[data-panel=teams] .penalties-select`, PointsOnly: true},
		{Query: "view=teams&measure=points&display=table", Selector: `[data-panel=teams] .penalties-select`},
		{Query: "view=teams&measure=points&display=quadrant", Selector: `[data-panel=teams] .penalties-select`},
		{Query: "view=team-history&measure=points", Selector: `[data-panel=team-history] .penalties-select`, PointsOnly: true},
		{Query: "view=team-history&measure=for", Selector: `[data-panel=team-history] .penalties-select`},
		{Query: "view=season-trend&trend-view=points", Selector: `[data-trend-chart-card] .penalties-select`, PointsOnly: true},
		{Query: "view=season-trend&trend-view=relative&average-series=points", Selector: `[data-trend-chart-card] .penalties-select`, PointsOnly: true},
		{Query: "view=season-trend&trend-view=relative&average-series=xpoints", Selector: `[data-trend-chart-card] .penalties-select`, PointsOnly: true},
		{Query: "view=season-trend&trend-view=compare", Selector: `[data-trend-chart-card] .penalties-select`},
		{Query: "view=head-to-head&h2h-series=points", Selector: `[data-h2h-penalties-label]`, PointsOnly: true},
		{Query: "view=head-to-head&h2h-series=actual", Selector: `[data-h2h-penalties-label]`},
		{Query: "view=team-seasons", Selector: `[data-team-seasons-penalties-control]`, PointsOnly: true},
		{Query: "view=team-seasons&team-seasons-measure=for", Selector: `[data-team-seasons-penalties-control]`},
		{Query: "view=home-advantage", Selector: `[data-panel=home-advantage] .penalties-select`},
	}
}

// exploreOpponentCase describes whether one Explore URL offers Adjust for
// opponents, for a season with opponent ratings.
type exploreOpponentCase struct {
	Query string
	Shown bool
}

// exploreOpponentCases covers explore.js's opponent-adjustment rule.
func exploreOpponentCases() []exploreOpponentCase {
	return []exploreOpponentCase{
		{Query: "view=season-trend", Shown: true},
		{Query: "view=season-trend&trend-view=balance&smoothing=5", Shown: true},
		{Query: "view=season-trend&trend-view=difference&opponents=adjusted", Shown: true},
		{Query: "view=season-trend&trend-view=compare&opponents=adjusted"},
		{Query: "view=season-trend&trend-view=points", Shown: true},
		{Query: "view=season-trend&trend-view=points&smoothing=none&opponents=adjusted", Shown: true},
		{Query: "view=season-trend&trend-view=relative"},
		{Query: "view=team-history"},
		{Query: ""},
	}
}
