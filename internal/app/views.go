package app

import (
	"cmp"
	"fmt"
	"html/template"
	"math"
	"net/url"
	"slices"
	"sort"
	"strconv"
	"time"

	"github.com/jrduncans/nwsl-season/internal/bracket"
	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/competition"
	"github.com/jrduncans/nwsl-season/internal/fixtures"
	"github.com/jrduncans/nwsl-season/internal/scenarios"
	"github.com/jrduncans/nwsl-season/internal/standings"
	"github.com/jrduncans/nwsl-season/internal/strength"
)

// clubLogoOrigin is also the only third-party image source the Content
// Security Policy allows.
const (
	clubLogoOrigin  = "https://american-soccer-analysis-headshots.s3.amazonaws.com"
	clubLogoBaseURL = clubLogoOrigin + "/club_logos/"
)

type seasonPage struct {
	pageHead
	Title                  string
	Season                 string
	Stage                  string
	HomePath               string
	StylesheetPath         string
	ScriptPath             string
	CatalogPage            bool
	SeasonPath             string
	FixturesPath           string
	ScheduleDifficultyPath string
	ForecastPath           string
	ClinchingPath          string
	PlayoffsPath           string
	CurrentPath            string
	Navigation             []navigationItem
	SeasonSelector         []seasonSelectorItem
	StageSelector          []seasonSelectorItem
	Freshness              string
	FreshnessFallback      string
	ScheduleNote           string
	XGWarning              string
	FormatNotice           string
	RefreshFailed          bool
	HasStandings           bool
	HasFixtures            bool
	HasXG                  bool
	HasScheduleDifficulty  bool
	HasForecast            bool
	HasResults             bool
	HasUpcomingFixtures    bool
	HasEliminatedTeams     bool
	ShowFixtureViewToggle  bool
	ShowUpcomingSeason     bool
	FixturesHeading        string
	StandingsNote          string
	StandingsSeeding       bool
	StandingsCaption       string
	StandingsXGCaption     string
	StandingsCaptionSuffix string
	StandingsMode          string
	Phase                  seasonPhase
	Standings              []tableRowView
	Strength               strengthView
	ResultFixtureGroups    []fixtureGroupView
	UpcomingFixtureGroups  []fixtureGroupView
	FixtureTeams           []teamNameView
	Remaining              int
	HasFixtureOutlooks     bool
	MainPageMatches        bool
	// MatchPathPrefix is the relative path under which match pages live, or
	// empty when the competition has none.
	MatchPathPrefix string
}

type bracketPage struct {
	seasonPage
	State             bracket.State
	Rounds            []bracketRoundView
	Diagnostics       []string
	Seeded            bool
	PublicationNotice string
	StandingsPath     string
}

type bracketRoundView struct {
	Label string
	Slots []bracketSlotView
}

type bracketSlotView struct {
	ID                                string
	Label                             string
	HomeSource, AwaySource            bracketSourceView
	HomeWinner, AwayWinner, Completed bool
	Outlook                           *fixtureOutlookView
	HomeTeam, AwayTeam                fixtureTeamView
	Expected                          bool
	SeedPair                          string
	Home                              fixtureTeamView
	Away                              fixtureTeamView
	Winner                            string
	AdvancesTo                        string
	Game                              *bracketGameView
	// Flipped marks a card whose rows follow the bracket path, so its
	// published away side is shown first.
	Flipped bool
	// MatchPath links a published slot to its match page.
	MatchPath string
}

// flip puts the upper feeder's team on top so connectors never cross; the
// Matches list keeps the published home/away order.
func (s *bracketSlotView) flip() {
	s.Home, s.Away = s.Away, s.Home
	s.HomeTeam, s.AwayTeam = s.AwayTeam, s.HomeTeam
	s.HomeSource, s.AwaySource = s.AwaySource, s.HomeSource
	s.HomeWinner, s.AwayWinner = s.AwayWinner, s.HomeWinner
	if s.Game != nil {
		game := *s.Game
		game.HomeScore, game.AwayScore = game.AwayScore, game.HomeScore
		game.HomeXG, game.AwayXG = game.AwayXG, game.HomeXG
		game.HomePenalties, game.AwayPenalties = game.AwayPenalties, game.HomePenalties
		if game.Shootout != "" {
			game.Shootout = fmt.Sprintf("Penalties %s–%s", game.HomePenalties, game.AwayPenalties)
		}
		s.Game = &game
	}
	s.Flipped = !s.Flipped
}

type bracketGameView struct {
	ID, Kickoff, Status, Outcome string
	HomeScore, AwayScore         string
	HomeXG, AwayXG               string
	HomePenalties, AwayPenalties string
	ExtraTime, Shootout          string
}

func (g bracketGameView) HasXG() bool { return g.HomeXG != "" || g.AwayXG != "" }

type seasonPhase string

const (
	seasonPhaseUnknown  seasonPhase = "unknown"
	seasonPhaseUpcoming seasonPhase = "upcoming"
	seasonPhaseActive   seasonPhase = "active"
	seasonPhaseComplete seasonPhase = "complete"
)

type seasonPresentation struct {
	Phase              seasonPhase
	Historical         bool
	FinalStandingsSafe bool
	MainPageMatches    bool
	PlayoffsForecast   bool
}

type navigationItem struct {
	Label   string
	Path    string
	Current bool
	// Section marks the item whose section holds a page that isn't the
	// item's own, such as a match under its stage's match list.
	Section bool
}

type seasonSelectorItem struct {
	Label    string
	Path     string
	Value    string
	Selected bool
}

func seasonSelector(from, selectedSeason string) []seasonSelectorItem {
	entries := competition.PublicEntries()
	items := make([]seasonSelectorItem, 0, len(entries))
	for _, entry := range entries {
		if !entry.Primary {
			continue
		}
		items = append(items, seasonSelectorItem{
			Label: entry.Label, Path: relativeURL(from, stageURL(entry.Season, entry.Slug)), Value: entry.Season, Selected: entry.Season == selectedSeason,
		})
	}
	return items
}

func stageSelector(from, season, selectedStage string) []seasonSelectorItem {
	return stageSelectorForEntries(from, season, selectedStage, competition.PublicEntriesForSeason(season))
}

func stageSelectorForEntries(from, season, selectedStage string, entries []competition.Entry) []seasonSelectorItem {
	if len(entries) < 2 {
		return nil
	}
	items := make([]seasonSelectorItem, 0, len(entries))
	for _, entry := range entries {
		items = append(items, seasonSelectorItem{Label: entry.ShortLabel, Path: relativeURL(from, stageURL(season, entry.Slug)), Value: entry.Slug, Selected: entry.Stage == selectedStage})
	}
	return items
}

// seasonStageSelector keeps the selected competition where that competition
// is cataloged, and falls back to each season's primary stage otherwise.
// seasonStageSelectorWhen links each season to the same page as the current
// one (suffix). When suffixServed reports a season doesn't serve that page,
// the season links to its stage page instead, so the picker never leads to a
// 404. A nil suffixServed keeps the suffix for every season.
func seasonStageSelectorWhen(from, selectedSeason, selectedSlug, suffix string, visible, suffixServed func(competition.Entry) bool) []seasonSelectorItem {
	items := make([]seasonSelectorItem, 0)
	seen := map[string]bool{}
	for _, entry := range competition.PublicEntries() {
		if seen[entry.Season] {
			continue
		}
		candidate, ok := competition.PrimaryEntry(entry.Season)
		if !ok {
			continue
		}
		for _, stage := range competition.PublicEntriesForSeason(entry.Season) {
			if stage.Slug == selectedSlug && visible(stage) {
				candidate = stage
				break
			}
		}
		seen[entry.Season] = true
		target := stageURL(candidate.Season, candidate.Slug)
		if suffixServed == nil || suffixServed(candidate) {
			target += suffix
		}
		items = append(items, seasonSelectorItem{
			Label: candidate.Season, Path: relativeURL(from, target), Value: candidate.Season, Selected: candidate.Season == selectedSeason,
		})
	}
	return items
}

func seasonNavigation(from string, scope requestCompetition, current string, rules competition.Rules, verified bool) []navigationItem {
	return seasonNavigationForPresentation(from, scope, current, rules, verified, seasonPresentation{Phase: seasonPhaseActive})
}

func seasonNavigationForPresentation(from string, scope requestCompetition, current string, rules competition.Rules, verified bool, presentation seasonPresentation) []navigationItem {
	items := stageLinks(scope, rules, verified, presentation)
	navigation := make([]navigationItem, 0, len(items)+1)
	for _, item := range items {
		navigation = append(navigation, navigationItem{
			Label: item.label, Path: relativeURL(from, item.path), Current: current == item.path,
		})
	}
	return append(navigation, navigationItem{Label: "Explore", Path: relativeURL(from, "/explore"), Current: current == "/explore"})
}

// stageLink is one of a stage's pages, by its path from the site root.
type stageLink struct{ label, path string }

// stageLinks are the stage's pages that its navigation links to, in order.
// The sitemap lists the same pages.
func stageLinks(scope requestCompetition, rules competition.Rules, verified bool, presentation seasonPresentation) []stageLink {
	base := stageURL(scope.Season, scope.Entry.Slug)
	items := []stageLink{}
	if scope.standingsAvailable() {
		label := "Standings"
		if presentation.Phase == seasonPhaseUpcoming {
			label = "Season overview"
		}
		items = append(items, stageLink{label, base})
	}
	if scope.Stage != "Regular Season" && scope.Entry.MenuLabel != "" {
		items = append(items, stageLink{scope.Entry.MenuLabel, base})
	}
	if scope.fixturesAvailable() && !presentation.MainPageMatches {
		items = append(items, stageLink{matchesLabel(presentation.Phase), base + "/fixtures"})
	}
	if scope.scheduleDifficultyAvailable() && phaseSupportsRemainingFeatures(presentation.Phase) {
		items = append(items, stageLink{"Schedule difficulty", base + "/schedule-difficulty"})
	}
	if scope.clinchingAvailable(rules, verified) && presentation.Phase != seasonPhaseUpcoming && presentation.Phase != seasonPhaseComplete {
		items = append(items, stageLink{"Clinching scenarios", base + "/clinching"})
	}
	// A decided Playoffs stage redirects its Forecast Lab (redirectDecidedStage).
	if (scope.forecastAvailable(rules, verified) && !presentation.PlayoffsForecast) || (scope.Stage == "Playoffs" && presentation.PlayoffsForecast && presentation.Phase != seasonPhaseComplete) {
		items = append(items, stageLink{"Forecast lab", base + "/forecast"})
	}
	return items
}

// matchesLabel names a stage's match list, both in its navigation and as the
// heading of the page that lists them.
func matchesLabel(phase seasonPhase) string {
	if phase == seasonPhaseUpcoming {
		return "Schedule"
	}
	return "Matches"
}

func phaseSupportsRemainingFeatures(phase seasonPhase) bool {
	return phase != seasonPhaseComplete
}

func classifySeasonPhase(data cache.SeasonData, inventory *competition.InventoryExpectation) seasonPresentation {
	presentation := seasonPresentation{Phase: seasonPhaseUnknown}
	if len(data.Games) == 0 {
		return presentation
	}

	scheduled, terminal, abandoned, unknown := 0, 0, 0, 0
	for _, game := range data.Games {
		switch game.Status {
		case fixtures.PreMatchStatus:
			scheduled++
		case fixtures.CompletedStatus:
			if game.HomeScore.Valid && game.AwayScore.Valid {
				terminal++
			} else {
				unknown++
			}
		case fixtures.AbandonedStatus:
			terminal++
			abandoned++
		default:
			unknown++
		}
	}
	if unknown > 0 {
		return presentation
	}
	if scheduled == len(data.Games) {
		presentation.Phase = seasonPhaseUpcoming
		return presentation
	}
	if scheduled > 0 && terminal > 0 {
		presentation.Phase = seasonPhaseActive
		return presentation
	}
	if scheduled == 0 && terminal == len(data.Games) && verifiedInventoryComplete(data, inventory) {
		presentation.Phase = seasonPhaseComplete
		presentation.FinalStandingsSafe = abandoned == 0
	}
	return presentation
}

func verifiedInventoryComplete(data cache.SeasonData, inventory *competition.InventoryExpectation) bool {
	if inventory == nil || len(data.Games) == 0 {
		return false
	}
	appearances := map[string]int{}
	for _, game := range data.Games {
		appearances[game.HomeTeamID]++
		appearances[game.AwayTeamID]++
	}
	if inventory.Teams > 0 {
		if len(data.Teams) != inventory.Teams {
			return false
		}
		for _, team := range data.Teams {
			if appearances[team.ID] == 0 {
				return false
			}
		}
	}
	_, err := competition.ReconcileInventory(data.Games[0].Season, data.Games[0].Stage, inventory, len(data.Games), appearances)
	return err == nil
}

func stageURL(season, slug string) string {
	return "/seasons/" + url.PathEscape(season) + "/" + url.PathEscape(slug)
}

type strengthView struct {
	Rows                   []strengthRowView
	CompletedMatches       int
	RemainingMatches       int
	AvailableRows          int
	ComparableRows         int
	Baseline               string
	RawBaseline            string
	VenueBaseline          string
	HasBaseline            bool
	HasRawBaseline         bool
	HasIndividualEstimates bool
	BaselinePosition       string
	RawBaselinePosition    string
	VenueBaselinePosition  string
	HomePPG                string
	AwayPPG                string
	VenueGap               string
	// Measure is the difficulty measure the plot shows and sorts by; Shown
	// describes it, and MeasureOptions lists every measure for the switcher.
	Measure        string
	Shown          strengthMeasureOption
	MeasureOptions []strengthMeasureOption
}

// The difficulty measures the plot can show, from most to least adjusted.
const (
	strengthMeasureAdjusted = "adjusted"
	strengthMeasureVenue    = "venue"
	strengthMeasureRaw      = "raw"
)

// strengthMeasureOption is one difficulty measure's league-level values.
type strengthMeasureOption struct {
	Key, Label, Note, Baseline, BaselineLabel, BaselinePosition string
}

// strengthMeasureView is one team's value on one difficulty measure. Delta
// and Label compare it with that measure's league baseline or average.
type strengthMeasureView struct {
	Key, Value, Delta, Label, Direction, Position string
	SortValue                                     float64
}

// Segments is the measure switcher's segmented control.
func (s strengthView) Segments() exploreSegmentGroup {
	options := make([]exploreSegment, 0, len(s.MeasureOptions))
	for _, option := range s.MeasureOptions {
		options = append(options, exploreSegment{Value: option.Key, Label: option.Label, Selected: option.Key == s.Measure})
	}
	return exploreSegmentGroup{Legend: "Adjust for", Name: "difficulty", Form: "difficulty-controls", Options: options}
}

// withMeasure shows key's values and sorts available rows hardest first on
// it, keeping unavailable rows last in their original order. An unknown key
// reports false.
func (s strengthView) withMeasure(key string) (strengthView, bool) {
	index := slices.IndexFunc(s.MeasureOptions, func(option strengthMeasureOption) bool { return option.Key == key })
	if index < 0 {
		return s, false
	}
	s.Measure, s.Shown = key, s.MeasureOptions[index]
	rows := slices.Clone(s.Rows)
	for i := range rows {
		for _, measure := range rows[i].Measures {
			if measure.Key == key {
				rows[i].Shown = measure
			}
		}
	}
	slices.SortStableFunc(rows, func(a, b strengthRowView) int {
		switch {
		case a.Available != b.Available:
			if a.Available {
				return -1
			}
			return 1
		case !a.Available:
			return 0
		}
		return cmp.Compare(b.Shown.SortValue, a.Shown.SortValue)
	})
	s.Rows = rows
	return s, true
}

type strengthRowView struct {
	TeamID                   string
	Position                 int
	Team                     teamNameView
	RemainingFixtures        int
	RemainingHome            int
	RemainingAway            int
	HomeOpponentPPG          string
	AwayOpponentPPG          string
	RawOpponentPPG           string
	VenueAdjustedOpponentPPG string
	ScheduleAdjustedPPG      string
	DeltaFromBaseline        string
	ScheduleLabel            string
	SchedulePosition         string
	ScheduleDirection        string
	ScheduleScale            string
	ScheduleOpacity          string
	PlotPosition             string
	RawPlotPosition          string
	VenuePlotPosition        string
	Fixtures                 []strengthFixtureView
	Available                bool
	NoRemainingFixtures      bool
	// Measures holds the row on every difficulty measure; Shown is the one
	// the plot displays.
	Measures []strengthMeasureView
	Shown    strengthMeasureView
}

type strengthFixtureView struct {
	ID                       string
	Opponent                 teamNameView
	Venue                    string
	OpponentPPG              string
	VenueAdjustedOpponentPPG string
	ScheduleAdjustedPPG      string
	LoadAdjustment           string
	Available                bool
}

type tableRowView struct {
	Position              int
	TeamID                string
	Team                  teamNameView
	Played                int
	Wins                  int
	Draws                 int
	Losses                int
	GoalsFor              int
	GoalsAgainst          int
	GoalDifference        string
	Points                int
	PointsPerGame         string
	GoalsForPerGame       string
	GoalsAgainstPerGame   string
	GoalDifferencePerGame string
	XGForAgainst          string
	XGForAgainstPerGame   string
	XGDifference          string
	XGDifferencePerGame   string
	XPoints               string
	XPointsPerGame        string
	PlayoffLine           bool
	TotalPosition         int
	TotalPlayoffLine      bool
	ResultBadge           string
	ResultTitle           string
	QualificationBadge    string
	QualificationTitle    string
	EliminationBadge      string
	EliminationTitle      string
	TieBreak              string
	ScheduleAvailable     bool
	ScheduleLabel         string
	ScheduleDelta         string
	SchedulePosition      string
	ScheduleDirection     string
	ScheduleScale         string
	ScheduleOpacity       string
	ScheduleRemaining     int
	ScheduleHome          int
	ScheduleAway          int
}

func addTotalPositions(rows []tableRowView, totalTable []standings.TableRow, playoffPlaces int) []tableRowView {
	positions := make(map[string]int, len(totalTable))
	for index, row := range totalTable {
		positions[row.Team.ID] = index + 1
	}
	for index := range rows {
		rows[index].TotalPosition = positions[rows[index].TeamID]
		rows[index].TotalPlayoffLine = rows[index].TotalPosition == playoffPlaces
	}
	return rows
}

type fixtureGroupView struct {
	Label      string
	StartUTC   string
	InProgress bool
	Games      []fixtureView
}

type fixtureView struct {
	ID string
	// MatchPath links the row to its match page; empty where none exists.
	MatchPath  string
	Kickoff    string
	KickoffUTC string
	// HeadingDate (YYYY-MM-DD) and KickoffTime are set only for rows under a
	// date heading, where the row shows the time without repeating the date.
	HeadingDate string
	KickoffTime string
	HomeTeam    teamNameView
	AwayTeam    teamNameView
	HomeCode    string
	AwayCode    string
	HomeSeed    int
	AwaySeed    int
	Score       string
	XG          string
	// NPXG is the match's non-penalty xG, set only when a penalty carried xG.
	NPXG string
	// XGLines show xG (and npxG) per side under the score, home value then
	// label then away value, as on the match page.
	XGLines         []matchLine
	Winner          string
	Completed       bool
	Remaining       bool
	Status          string
	ExpandedMinutes string
	ExtraTime       string
	Shootout        string
	KnockoutGame    bool
	Outlook         *fixtureOutlookView
}

// fixtureTeamView pairs a team with the short code that replaces its name
// in narrow fixture rows.
type fixtureTeamView struct {
	Seed        int
	AdvanceText string
	teamNameView
	Code string
}

func (f fixtureView) Home() fixtureTeamView {
	team := fixtureTeamView{teamNameView: f.HomeTeam, Code: f.HomeCode, Seed: f.HomeSeed}
	if f.Outlook != nil && f.Outlook.Playoff {
		team.AdvanceText = f.Outlook.HomeAdvanceText
	}
	return team
}
func (f fixtureView) Away() fixtureTeamView {
	team := fixtureTeamView{teamNameView: f.AwayTeam, Code: f.AwayCode, Seed: f.AwaySeed}
	if f.Outlook != nil && f.Outlook.Playoff {
		team.AdvanceText = f.Outlook.AwayAdvanceText
	}
	return team
}

// fixtureOutlookView is the pre-match, three-way result distribution shown on
// the fixtures page. Its shares remain numeric so the same values drive the
// displayed percentages and the proportional bar.
type fixtureOutlookView struct {
	// Label replaces "Match outlook", e.g. "Before kickoff" on a completed match.
	Label                              string
	Playoff                            bool
	HomeAdvanceText, AwayAdvanceText   string
	ModelName                          string
	HomeWin, Draw, AwayWin             float64
	HomeWinText, DrawText, AwayWinText string
}

// reversed swaps the sides so the outlook matches a flipped bracket card.
func (o fixtureOutlookView) reversed() fixtureOutlookView {
	o.HomeAdvanceText, o.AwayAdvanceText = o.AwayAdvanceText, o.HomeAdvanceText
	o.HomeWin, o.AwayWin = o.AwayWin, o.HomeWin
	o.HomeWinText, o.AwayWinText = o.AwayWinText, o.HomeWinText
	return o
}

type teamNameView struct {
	ID      string
	Name    string
	LogoURL string
	// Code is shown in place of Name in phone-width tables that offer it.
	Code string
}

type errorPage struct {
	pageHead
	RecoveryPath      string
	Title             string
	Message           string
	HomePath          string
	StylesheetPath    string
	ScriptPath        string
	CatalogPage       bool
	Navigation        []navigationItem
	SeasonSelector    []seasonSelectorItem
	StageSelector     []seasonSelectorItem
	Freshness         string
	FreshnessFallback string
}
type clinchingPage struct {
	seasonPage
	// TeamPage is one team's clinching page. Contenders links to the page of
	// each team that can still make the playoffs, once those pages exist, and
	// TeamPicker changes team on one of them. TeamView is the full team page's
	// scenario root contents, drawn by the season engine.
	TeamPage   *clinchingTeamPage
	TeamView   template.HTML
	Contenders []clinchingTeamOption
	TeamPicker []clinchingTeamOption
	// Entries is the front page: one entry per team, then EliminatedTeams.
	// MatchdayNote covers the teams with nothing to settle, or says that the
	// search for scenarios stopped early.
	Entries         []clinchingEntryView
	EliminatedTeams []teamNameView
	MatchdayNote    string
	// WinsOnly marks the part of the season before any team has clinched or
	// been eliminated, or can be this matchday.
	WinsOnly bool
	// DecisionDay replaces the matchday scenarios with each contender's
	// answers once the matchday is the rest of the season.
	DecisionDay []clinchingDecisionView
	// Scenario is a team page's scenario root, set when results can be assumed.
	Scenario *scenarioRoot
	// ViewControl switches between this matchday and a team's page.
	ViewControl      *exploreSegmentGroup
	State            string
	Slate            scenarios.Slate
	SlateStartsAtUTC string
	SlateLatestUTC   string
	SlateStartDate   string
	SlateLatestDate  string
	// SlateLatestDay is SlateLatestDate without a month it shares with the
	// start.
	SlateLatestDay string
	// Actionable and Elimination are what the matchday can settle, and NoHelp
	// what each team clinches by winning its own matches.
	Actionable  []clinchingRowView
	NoHelp      []clinchingRowView
	Elimination []clinchingRowView
	// Eliminated has the teams already out of the playoffs, by ID.
	Eliminated map[string]bool
}
type clinchingRowView struct {
	Team        teamNameView
	Achievement string
	// Label names a clinched outcome as a badge, such as "Home playoff game".
	Label  string
	Groups []clinchingGroupView
	// Rows are the matchday's one-line answers, worked out from Groups.
	Rows []clinchingTonedRow
	// Elimination marks a row about being eliminated rather than clinching,
	// which changes its result labels.
	Elimination                        bool
	NoHelp                             string
	NoHelpFixtureParts                 []scenarioRequirementPart
	NoHelpFixtureCount                 int
	AchievementRank, StandingsPosition int
}

func tableViews(table []standings.TableRow, playoffPlaces int) []tableRowView {
	rows := make([]tableRowView, 0, len(table))
	for index, row := range table {
		gd := row.Record.GoalDifference()
		gdText := signedIntegerText(gd)
		tieBreak := ""
		if row.TieBreak.Undetermined {
			tieBreak = "Official order unresolved: " + row.TieBreak.Reason
		}
		rows = append(rows, tableRowView{
			Position: index + 1, TeamID: row.Team.ID, Team: teamName(row.Team),
			Played: row.Record.Played, Wins: row.Record.Wins, Draws: row.Record.Draws, Losses: row.Record.Losses,
			GoalsFor: row.Record.GoalsFor, GoalsAgainst: row.Record.GoalsAgainst, GoalDifference: gdText,
			Points: row.Record.Points, PointsPerGame: fmt.Sprintf("%.2f", pointsPerGame(row.Record)),
			GoalsForPerGame:       perGameText(row.Record.GoalsFor, row.Record.Played),
			GoalsAgainstPerGame:   perGameText(row.Record.GoalsAgainst, row.Record.Played),
			GoalDifferencePerGame: signedPerGameText(gd, row.Record.Played),
			PlayoffLine:           index+1 == playoffPlaces, TieBreak: tieBreak,
		})
	}
	return rows
}

// addXGValues adds team-model xG only for completed fixtures. A partial xG
// refresh must never make an incomplete total look like a complete one.
func addXGValues(rows []tableRowView, data cache.SeasonData) ([]tableRowView, int, int) {
	type total struct {
		matches        int
		goalsFor       float64
		goalsAgainst   float64
		xPoints        float64
		xPointsMatches int
	}

	completed := make(map[string]cache.Game)
	for _, game := range data.Games {
		if game.Status == fixtures.CompletedStatus {
			completed[game.ASAID] = game
		}
	}
	totals := make(map[string]*total, len(data.Teams))
	for _, team := range data.Teams {
		totals[team.ID] = &total{}
	}
	available := 0
	seen := make(map[string]bool)
	for _, xg := range data.XGoals {
		game, completedGame := completed[xg.GameID]
		if !completedGame || seen[xg.GameID] || xg.Availability != cache.XGAvailable || !xg.HomeXG.Valid || !xg.AwayXG.Valid {
			continue
		}
		home, away := totals[game.HomeTeamID], totals[game.AwayTeamID]
		if home == nil || away == nil {
			continue
		}
		seen[xg.GameID] = true
		available++
		home.matches++
		home.goalsFor += xg.HomeXG.Float64
		home.goalsAgainst += xg.AwayXG.Float64
		away.matches++
		away.goalsFor += xg.AwayXG.Float64
		away.goalsAgainst += xg.HomeXG.Float64
		if xg.HomeXPoints.Valid && xg.AwayXPoints.Valid {
			home.xPoints += xg.HomeXPoints.Float64
			home.xPointsMatches++
			away.xPoints += xg.AwayXPoints.Float64
			away.xPointsMatches++
		}
	}
	for index := range rows {
		value := totals[rows[index].TeamID]
		if value == nil || value.matches == 0 {
			rows[index].XGForAgainst, rows[index].XGForAgainstPerGame = "—", "—"
			rows[index].XGDifference, rows[index].XGDifferencePerGame = "—", "—"
			rows[index].XPoints, rows[index].XPointsPerGame = "—", "—"
			continue
		}
		difference := value.goalsFor - value.goalsAgainst
		rows[index].XGForAgainst = fmt.Sprintf("%.2f/%.2f", value.goalsFor, value.goalsAgainst)
		rows[index].XGForAgainstPerGame = fmt.Sprintf("%.2f/%.2f", value.goalsFor/float64(value.matches), value.goalsAgainst/float64(value.matches))
		rows[index].XGDifference = signedFloatText(difference)
		rows[index].XGDifferencePerGame = signedFloatText(difference / float64(value.matches))
		if value.xPointsMatches == value.matches {
			rows[index].XPoints = fmt.Sprintf("%.2f", value.xPoints)
			rows[index].XPointsPerGame = fmt.Sprintf("%.2f", value.xPoints/float64(value.matches))
		} else {
			rows[index].XPoints, rows[index].XPointsPerGame = "—", "—"
		}
	}
	return rows, available, len(completed)
}

func strengthViewFrom(result strength.Result) strengthView {
	hasBaseline := result.ComparableRows > 1 && result.AvailableRows == result.ComparableRows
	rows := make([]strengthRowView, 0, len(result.Rows))
	for index, row := range result.Rows {
		view := strengthRowView{
			TeamID: row.Team.ID, Position: index + 1, Team: teamName(row.Team), RemainingFixtures: row.RemainingFixtures,
			RemainingHome: row.RemainingHome, RemainingAway: row.RemainingAway, Available: row.Available,
			ScheduleLabel: row.ScheduleLabel, NoRemainingFixtures: row.UnavailableReason == strength.UnavailableNoRemainingFixtures,
		}
		if row.Available {
			if row.RemainingHome > 0 {
				view.HomeOpponentPPG = fmt.Sprintf("%.2f", row.HomeOpponentPPG)
			} else {
				view.HomeOpponentPPG = "—"
			}
			if row.RemainingAway > 0 {
				view.AwayOpponentPPG = fmt.Sprintf("%.2f", row.AwayOpponentPPG)
			} else {
				view.AwayOpponentPPG = "—"
			}
			view.RawOpponentPPG = fmt.Sprintf("%.2f", row.RawOpponentPPG)
			view.VenueAdjustedOpponentPPG = fmt.Sprintf("%.2f", row.VenueAdjustedOpponentPPG)
			view.ScheduleAdjustedPPG = fmt.Sprintf("%.2f", row.ScheduleAdjustedPPG)
			if hasBaseline {
				view.DeltaFromBaseline = scheduleDeltaText(row.DeltaFromBaseline)
			} else {
				view.DeltaFromBaseline, view.ScheduleLabel = "—", "Not comparable"
			}
		} else {
			view.HomeOpponentPPG, view.AwayOpponentPPG = "—", "—"
			view.RawOpponentPPG, view.VenueAdjustedOpponentPPG, view.ScheduleAdjustedPPG = "—", "—", "—"
			view.DeltaFromBaseline, view.ScheduleLabel = "—", "Unavailable"
		}
		for _, fixture := range row.Fixtures {
			fixtureView := strengthFixtureView{
				ID: fixture.ID, Opponent: teamName(fixture.Opponent),
				Venue: "Away", Available: fixture.Available,
			}
			if fixture.Home {
				fixtureView.Venue = "Home"
			}
			if fixture.Available {
				fixtureView.OpponentPPG = fmt.Sprintf("%.2f", fixture.OpponentPPG)
				fixtureView.VenueAdjustedOpponentPPG = fmt.Sprintf("%.2f", fixture.VenueAdjustedOpponentPPG)
				fixtureView.ScheduleAdjustedPPG = fmt.Sprintf("%.2f", fixture.ScheduleAdjustedPPG)
				fixtureView.LoadAdjustment = relativeLoadText(fixture.TeamCongestion, fixture.OpponentCongestion)
			} else {
				fixtureView.OpponentPPG = "—"
				fixtureView.VenueAdjustedOpponentPPG = "—"
				fixtureView.ScheduleAdjustedPPG = "—"
				fixtureView.LoadAdjustment = "—"
			}
			view.Fixtures = append(view.Fixtures, fixtureView)
		}
		rows = append(rows, view)
	}
	var adjustedMin, adjustedMax, rawMin, rawMax, venueMin, venueMax float64
	var rawSum, venueSum float64
	availableCount := 0
	for _, row := range result.Rows {
		if !row.Available {
			continue
		}
		if availableCount == 0 || row.ScheduleAdjustedPPG < adjustedMin {
			adjustedMin = row.ScheduleAdjustedPPG
		}
		if availableCount == 0 || row.ScheduleAdjustedPPG > adjustedMax {
			adjustedMax = row.ScheduleAdjustedPPG
		}
		if availableCount == 0 || row.RawOpponentPPG < rawMin {
			rawMin = row.RawOpponentPPG
		}
		if availableCount == 0 || row.RawOpponentPPG > rawMax {
			rawMax = row.RawOpponentPPG
		}
		if availableCount == 0 || row.VenueAdjustedOpponentPPG < venueMin {
			venueMin = row.VenueAdjustedOpponentPPG
		}
		if availableCount == 0 || row.VenueAdjustedOpponentPPG > venueMax {
			venueMax = row.VenueAdjustedOpponentPPG
		}
		rawSum += row.RawOpponentPPG
		venueSum += row.VenueAdjustedOpponentPPG
		availableCount++
	}
	for index := range rows {
		if !rows[index].Available {
			continue
		}
		rows[index].PlotPosition = plotPosition(result.Rows[index].ScheduleAdjustedPPG, adjustedMin, adjustedMax)
		rows[index].RawPlotPosition = plotPosition(result.Rows[index].RawOpponentPPG, rawMin, rawMax)
		rows[index].VenuePlotPosition = plotPosition(result.Rows[index].VenueAdjustedOpponentPPG, venueMin, venueMax)
	}
	maxDelta := 0.0
	for _, row := range result.Rows {
		if row.Available && math.Abs(row.DeltaFromBaseline) > maxDelta {
			maxDelta = math.Abs(row.DeltaFromBaseline)
		}
	}
	for index := range rows {
		if !rows[index].Available {
			continue
		}
		delta := result.Rows[index].DeltaFromBaseline
		ratio := 0.0
		if maxDelta > 0 {
			ratio = math.Abs(delta) / maxDelta
		}
		position := 50.0
		if maxDelta > 0 {
			// Keep the scaled marker inside the compact track with a small
			// visual margin at either edge.
			position += delta / maxDelta * 38
		}
		direction := scheduleDirection(delta)
		rows[index].SchedulePosition = fmt.Sprintf("%.1f", position)
		rows[index].ScheduleDirection = direction
		rows[index].ScheduleScale = fmt.Sprintf("%.2f", 0.85+ratio*0.55)
		rows[index].ScheduleOpacity = fmt.Sprintf("%.2f", 0.45+ratio*0.55)
	}
	view := strengthView{
		Rows: rows, CompletedMatches: result.CompletedMatches, RemainingMatches: result.RemainingMatches,
		AvailableRows: result.AvailableRows, ComparableRows: result.ComparableRows,
		HasBaseline: hasBaseline, HasIndividualEstimates: result.AvailableRows > 0,
		Baseline:         fmt.Sprintf("%.2f", result.Baseline),
		BaselinePosition: plotPosition(result.Baseline, adjustedMin, adjustedMax),
		HomePPG:          fmt.Sprintf("%.2f", result.HomePPG), AwayPPG: fmt.Sprintf("%.2f", result.AwayPPG), VenueGap: signedFloatText(result.VenueGap),
	}
	if hasBaseline {
		view.HasRawBaseline = true
		view.RawBaseline = fmt.Sprintf("%.2f", rawSum/float64(availableCount))
		view.RawBaselinePosition = plotPosition(rawSum/float64(availableCount), rawMin, rawMax)
		view.VenueBaseline = fmt.Sprintf("%.2f", venueSum/float64(availableCount))
		view.VenueBaselinePosition = plotPosition(venueSum/float64(availableCount), venueMin, venueMax)
	}
	view.MeasureOptions = []strengthMeasureOption{{
		Key: strengthMeasureAdjusted, Label: "Venue and load", BaselineLabel: "League baseline",
		Baseline: view.Baseline, BaselinePosition: view.BaselinePosition,
		Note: "Each team’s remaining opponents’ points per game, adjusted for home or away and for both teams’ recent schedule load.",
	}}
	if hasBaseline {
		view.MeasureOptions = append(view.MeasureOptions, strengthMeasureOption{
			Key: strengthMeasureVenue, Label: "Venue only", BaselineLabel: "League average",
			Baseline: view.VenueBaseline, BaselinePosition: view.VenueBaselinePosition,
			Note: "Each team’s remaining opponents’ points per game, adjusted for home or away only.",
		}, strengthMeasureOption{
			Key: strengthMeasureRaw, Label: "None", BaselineLabel: "League average",
			Baseline: view.RawBaseline, BaselinePosition: view.RawBaselinePosition,
			Note: "Each team’s remaining opponents’ points per game, with no adjustment.",
		})
	}
	for index, row := range result.Rows {
		adjusted := strengthMeasureView{
			Key: strengthMeasureAdjusted, Value: rows[index].ScheduleAdjustedPPG, Delta: rows[index].DeltaFromBaseline,
			Label: rows[index].ScheduleLabel, Direction: rows[index].ScheduleDirection, Position: rows[index].PlotPosition,
			SortValue: row.ScheduleAdjustedPPG,
		}
		rows[index].Measures = []strengthMeasureView{adjusted}
		if hasBaseline && row.Available {
			rawAverage, venueAverage := rawSum/float64(availableCount), venueSum/float64(availableCount)
			rows[index].Measures = append(rows[index].Measures,
				comparedMeasure(strengthMeasureVenue, row.VenueAdjustedOpponentPPG, venueAverage, rows[index].VenuePlotPosition),
				comparedMeasure(strengthMeasureRaw, row.RawOpponentPPG, rawAverage, rows[index].RawPlotPosition))
		}
	}
	view, _ = view.withMeasure(strengthMeasureAdjusted)
	return view
}

// scheduleDirection picks a difficulty mark's style from the same rule as the
// text label, so a mark never disagrees with "Near average".
func scheduleDirection(delta float64) string {
	switch strength.LabelForDelta(delta) {
	case strength.LabelHarder:
		return "harder"
	case strength.LabelEasier:
		return "easier"
	default:
		return "average"
	}
}

// comparedMeasure is a team's value on a measure compared with the league
// average of that measure, labeled with the same rule as the baseline delta.
func comparedMeasure(key string, value, average float64, position string) strengthMeasureView {
	delta := value - average
	return strengthMeasureView{
		Key: key, Value: fmt.Sprintf("%.2f", value), Delta: scheduleDeltaText(delta),
		Label: strength.LabelForDelta(delta), Direction: scheduleDirection(delta), Position: position, SortValue: value,
	}
}

func relativeLoadText(teamCongestion, opponentCongestion float64) string {
	change := (math.Exp(teamCongestion-opponentCongestion) - 1) * 100
	if math.Abs(change) < 0.05 {
		return "No relative load effect"
	}
	if change > 0 {
		return "Team more loaded (" + signedDecimalText(change, 1) + "%)"
	}
	return "Opponent more loaded (" + signedDecimalText(change, 1) + "%)"
}

func plotPosition(value, minimum, maximum float64) string {
	if maximum <= minimum {
		return "50.0"
	}
	position := (value - minimum) / (maximum - minimum) * 100
	if position < 5 {
		position = 5
	}
	if position > 95 {
		position = 95
	}
	return fmt.Sprintf("%.1f", position)
}

func addScheduleIndicators(rows []tableRowView, strength strengthView) []tableRowView {
	byID := make(map[string]strengthRowView, len(strength.Rows))
	for _, row := range strength.Rows {
		byID[row.TeamID] = row
	}
	for index := range rows {
		if row, ok := byID[rows[index].TeamID]; ok {
			rows[index].ScheduleAvailable = strength.HasBaseline && row.Available
			rows[index].ScheduleLabel = row.ScheduleLabel
			rows[index].ScheduleDelta = row.DeltaFromBaseline
			rows[index].SchedulePosition = row.SchedulePosition
			rows[index].ScheduleDirection = row.ScheduleDirection
			rows[index].ScheduleScale = row.ScheduleScale
			rows[index].ScheduleOpacity = row.ScheduleOpacity
			rows[index].ScheduleRemaining = row.RemainingFixtures
			rows[index].ScheduleHome = row.RemainingHome
			rows[index].ScheduleAway = row.RemainingAway
		}
	}
	return rows
}

func fixtureGroupsWithOutlooksFor(data cache.SeasonData, location *time.Location, outlooks map[string]fixtureOutlookView, includeXG bool) []fixtureGroupView {
	teams := make(map[string]teamNameView, len(data.Teams))
	codes := make(map[string]string, len(data.Teams))
	for _, team := range data.Teams {
		teams[team.ID] = teamName(team)
		codes[team.ID] = scenarioTeamCode(team)
	}
	xgoals := make(map[string]cache.GameXG, len(data.XGoals))
	for _, xg := range data.XGoals {
		if xg.Availability == cache.XGAvailable && xg.HomeXG.Valid && xg.AwayXG.Valid {
			xgoals[xg.GameID] = xg
		}
	}
	groups := []fixtureGroupView{}
	groupIndex := map[string]int{}
	for _, game := range data.Games {
		kickoff, _ := fixtures.ParseKickoff(game.KickoffUTC)
		localKickoff := kickoff.In(location)
		label := localKickoff.Format("Monday, January 2")
		dated := false
		factualStage := game.KnockoutGame || (game.Stage != "" && game.Stage != "Regular Season")
		if factualStage && game.Stage != "NWSL Challenge Cup Group Stage" {
			if game.Status == standings.CompletedStatus {
				label = "Results"
			} else {
				label = "Schedule"
			}
		} else if !factualStage && game.Matchday.Valid {
			label = fmt.Sprintf("Matchday %d", game.Matchday.Int64)
		} else {
			dated = true
		}
		index, ok := groupIndex[label]
		if !ok {
			index = len(groups)
			groupIndex[label] = index
			groups = append(groups, fixtureGroupView{Label: label, StartUTC: kickoff.UTC().Format(time.RFC3339)})
		} else if existing, err := time.Parse(time.RFC3339, groups[index].StartUTC); err != nil || kickoff.Before(existing) {
			groups[index].StartUTC = kickoff.UTC().Format(time.RFC3339)
		}
		view := fixtureView{
			ID: game.ASAID, Kickoff: localKickoff.Format("Mon Jan 2, 3:04 PM MST"), KickoffUTC: kickoff.UTC().Format(time.RFC3339),
			HomeTeam: teams[game.HomeTeamID], AwayTeam: teams[game.AwayTeamID],
			HomeCode: codes[game.HomeTeamID], AwayCode: codes[game.AwayTeamID],
			Completed:    game.Status == standings.CompletedStatus,
			Remaining:    game.Status == remainingStatus,
			Status:       game.Status,
			KnockoutGame: game.KnockoutGame,
			Shootout:     shootoutText(game),
		}
		if dated {
			view.HeadingDate = localKickoff.Format(time.DateOnly)
			view.KickoffTime = localKickoff.Format("3:04 PM MST")
		}
		if game.KnockoutGame && game.ExpandedMinutes.Valid {
			view.ExpandedMinutes = fmt.Sprintf("%d minutes", game.ExpandedMinutes.Int64)
		}
		if game.ExtraTime.Valid && game.ExtraTime.Bool {
			view.ExtraTime = "After extra time"
		}
		if outlook, ok := outlooks[game.ASAID]; ok && view.Remaining {
			view.Outlook = &outlook
		}
		if view.Completed && game.HomeScore.Valid && game.AwayScore.Valid {
			view.Score = fmt.Sprintf("%d–%d", game.HomeScore.Int64, game.AwayScore.Int64)
			view.Winner = fixtureWinner(game)
			if includeXG {
				if xg, ok := xgoals[game.ASAID]; ok {
					view.XG = fmt.Sprintf("%.2f–%.2f", xg.HomeXG.Float64, xg.AwayXG.Float64)
					view.XGLines = []matchLine{{Label: "xG", Home: fmt.Sprintf("%.2f", xg.HomeXG.Float64), Away: fmt.Sprintf("%.2f", xg.AwayXG.Float64)}}
					if split := xg.Penalties; split != nil && (split.HomeXG > 0 || split.AwayXG > 0) {
						homeNP, awayNP := math.Max(0, xg.HomeXG.Float64-split.HomeXG), math.Max(0, xg.AwayXG.Float64-split.AwayXG)
						view.NPXG = fmt.Sprintf("%.2f–%.2f", homeNP, awayNP)
						view.XGLines = append(view.XGLines, matchLine{Label: "npxG", Title: "Non-penalty expected goals", Home: fmt.Sprintf("%.2f", homeNP), Away: fmt.Sprintf("%.2f", awayNP)})
					}
				}
			}
		}
		groups[index].Games = append(groups[index].Games, view)
	}
	return groups
}

// shootoutText keeps paired penalty tallies in published home–away order on
// both match surfaces. A flag or tally missing from the cache is not a result.
func shootoutText(game cache.Game) string {
	if !game.Penalties.Valid || !game.Penalties.Bool || !game.HomePenalties.Valid || !game.AwayPenalties.Valid {
		return ""
	}
	return fmt.Sprintf("Penalties %d–%d", game.HomePenalties.Int64, game.AwayPenalties.Int64)
}

// fixtureWinner names the side that won a completed match ("home" or "away"),
// using the shootout when a knockout match finished level. A draw has none.
func fixtureWinner(game cache.Game) string {
	home, away := game.HomeScore.Int64, game.AwayScore.Int64
	if home == away && game.Penalties.Valid && game.Penalties.Bool && game.HomePenalties.Valid && game.AwayPenalties.Valid {
		home, away = game.HomePenalties.Int64, game.AwayPenalties.Int64
	}
	switch {
	case home > away:
		return "home"
	case away > home:
		return "away"
	}
	return ""
}

func bracketPageFor(page seasonPage, format competition.BracketFormat, data cache.SeasonData) bracketPage {
	view := bracket.Build(format, data.Games)
	return bracketPageFrom(page, format, data, view)
}

func seededBracketPageFor(page seasonPage, format competition.BracketFormat, data cache.SeasonData, seeds playoffSeeds, standingsPath string) bracketPage {
	view := bracket.BuildWithSeeds(format, data.Games, seeds.Seeds)
	data.Teams = append(append([]standings.Team(nil), data.Teams...), seeds.Teams...)
	result := bracketPageFrom(page, format, data, view)
	result.applySeeds(seeds.Seeds)
	// A fully published bracket has no expectations left to label.
	if view.State == bracket.StateReady {
		return result
	}
	result.Seeded = true
	result.ShowFixtureViewToggle = false
	result.StandingsPath = standingsPath
	return result
}

func bracketPageFrom(page seasonPage, format competition.BracketFormat, data cache.SeasonData, view bracket.View) bracketPage {
	teams := make(map[string]teamNameView, len(data.Teams))
	codes := make(map[string]string, len(data.Teams))
	for _, team := range data.Teams {
		teams[team.ID] = teamName(team)
		codes[team.ID] = scenarioTeamCode(team)
	}
	xgoals := make(map[string]cache.GameXG, len(data.XGoals))
	for _, value := range data.XGoals {
		if value.Availability == cache.XGAvailable {
			xgoals[value.GameID] = value
		}
	}
	result := bracketPage{seasonPage: page, State: view.State}
	for _, diagnostic := range view.Diagnostics {
		result.Diagnostics = append(result.Diagnostics, diagnostic.Message)
	}
	connections := make(map[string]string, len(format.Connections))
	rounds := make(map[string]string, len(format.Rounds))
	for _, round := range format.Rounds {
		rounds[round.ID] = round.Label
	}
	for _, connection := range format.Connections {
		destination := ""
		for _, slot := range format.Slots {
			if slot.ID == connection.DestinationSlotID {
				destination = rounds[slot.RoundID]
				break
			}
		}
		for _, source := range connection.SourceSlotIDs {
			connections[source] = destination
		}
	}
	slots := map[string]bracket.Slot{}
	for _, round := range view.Rounds {
		for _, slot := range round.Slots {
			slots[slot.ID] = slot
		}
	}
	slotLabels := bracketSlotLabels(format)
	entrant := func(id, source string) fixtureTeamView {
		if id != "" && id != bracket.TBD {
			return bracketEntrant(id, teams, codes)
		}
		label := bracket.TBD
		if feeder, ok := slots[source]; ok {
			// A decided feeder advances its winner even before the other
			// side of this slot is known.
			if feeder.Winner.TeamID != bracket.TBD && feeder.Winner.TeamID != "" {
				return bracketEntrant(feeder.Winner.TeamID, teams, codes)
			}
			label = "Winner of " + slotLabels[source]
		}
		return fixtureTeamView{Name: label}
	}
	feeders := bracketSources(format, view)
	feederOrder := map[string][]string{}
	for _, connection := range format.Connections {
		feederOrder[connection.DestinationSlotID] = connection.SourceSlotIDs
	}
	for _, round := range view.Rounds {
		row := bracketRoundView{Label: round.Label}
		for _, slot := range round.Slots {
			item := bracketSlotView{ID: slot.ID, Expected: slot.SeedPair != nil && slot.Game == nil, Home: bracketEntrant(slot.Home.TeamID, teams, codes), Away: bracketEntrant(slot.Away.TeamID, teams, codes), Winner: bracketEntrantName(slot.Winner.TeamID, teams), AdvancesTo: connections[slot.ID]}
			item.Label = slotLabels[slot.ID]
			from := feeders[slot.ID]
			item.HomeSource, item.AwaySource = from[0], from[1]
			item.HomeWinner = slot.Winner.TeamID != bracket.TBD && slot.Winner.TeamID == slot.Home.TeamID
			item.AwayWinner = slot.Winner.TeamID != bracket.TBD && slot.Winner.TeamID == slot.Away.TeamID
			item.Completed = item.HomeWinner || item.AwayWinner
			item.Home = entrant(slot.Home.TeamID, from[0].ID)
			item.Away = entrant(slot.Away.TeamID, from[1].ID)
			item.HomeTeam, item.AwayTeam = item.Home, item.Away
			if slot.Game != nil {
				game := bracketGameViewFor(*slot.Game, xgoals)
				item.Game = &game
			}
			if order := feederOrder[slot.ID]; len(order) == 2 && from[0].ID == order[1] {
				item.flip()
			}
			row.Slots = append(row.Slots, item)
		}
		result.Rounds = append(result.Rounds, row)
	}
	return result
}

func bracketEntrantName(id string, teams map[string]teamNameView) string {
	if id == bracket.TBD || id == "" {
		return bracket.TBD
	}
	if team, ok := teams[id]; ok {
		return team.Name
	}
	return id
}

// bracketEntrant carries the team's short code so narrow bracket cards can
// show it in place of the full name, as fixture rows do on phones.
func bracketEntrant(id string, teams map[string]teamNameView, codes map[string]string) fixtureTeamView {
	return fixtureTeamView{ID: id, Name: bracketEntrantName(id, teams), LogoURL: teams[id].LogoURL, Code: codes[id]}
}

func bracketGameViewFor(game cache.Game, xgoals map[string]cache.GameXG) bracketGameView {
	view := bracketGameView{ID: game.ASAID, Status: game.Status, Shootout: shootoutText(game)}
	if kickoff, err := fixtures.ParseKickoff(game.KickoffUTC); err == nil {
		view.Kickoff = kickoff.UTC().Format(time.RFC3339)
	}
	if game.HomeScore.Valid && game.AwayScore.Valid {
		view.HomeScore, view.AwayScore = strconv.FormatInt(game.HomeScore.Int64, 10), strconv.FormatInt(game.AwayScore.Int64, 10)
	}
	if xg, ok := xgoals[game.ASAID]; ok {
		if xg.HomeXG.Valid {
			view.HomeXG = fmt.Sprintf("%.2f", xg.HomeXG.Float64)
		}
		if xg.AwayXG.Valid {
			view.AwayXG = fmt.Sprintf("%.2f", xg.AwayXG.Float64)
		}
	}
	if game.ExtraTime.Valid && game.ExtraTime.Bool {
		view.ExtraTime = "After extra time"
	}
	if view.Shootout != "" {
		view.HomePenalties, view.AwayPenalties = strconv.FormatInt(game.HomePenalties.Int64, 10), strconv.FormatInt(game.AwayPenalties.Int64, 10)
	}
	return view
}

// fixtureGroupsByStatus separates the fixtures-page views without splitting a
// matchday. A group joins Results as soon as it has a result; the browser also
// promotes a group once its first kickoff has passed, using the visitor's clock.
// Result matchdays are shown newest first; unfinished matchdays remain in
// kickoff order.
func fixtureGroupsByStatus(data cache.SeasonData, location *time.Location) (results, upcoming []fixtureGroupView) {
	return fixtureGroupsByStatusWithOutlooks(data, location, nil)
}

func fixtureGroupsByStatusWithOutlooks(data cache.SeasonData, location *time.Location, outlooks map[string]fixtureOutlookView) (results, upcoming []fixtureGroupView) {
	return fixtureGroupsByStatusWithOutlooksFor(data, location, outlooks, true)
}

func fixtureGroupsByStatusWithOutlooksFor(data cache.SeasonData, location *time.Location, outlooks map[string]fixtureOutlookView, includeXG bool) (results, upcoming []fixtureGroupView) {
	for _, group := range fixtureGroupsWithOutlooksFor(data, location, outlooks, includeXG) {
		hasResult := false
		hasUnfinished := false
		for _, game := range group.Games {
			if game.Completed || game.Status == fixtures.AbandonedStatus {
				hasResult = true
			} else {
				hasUnfinished = true
			}
		}
		group.InProgress = hasResult && hasUnfinished
		if hasResult {
			results = append(results, group)
		} else {
			upcoming = append(upcoming, group)
		}
	}
	for left, right := 0, len(results)-1; left < right; left, right = left+1, right-1 {
		results[left], results[right] = results[right], results[left]
	}
	return results, upcoming
}

func fixtureTeams(teams []standings.Team) []teamNameView {
	values := make([]teamNameView, 0, len(teams))
	for _, team := range teams {
		values = append(values, teamName(team))
	}
	sort.Slice(values, func(i, j int) bool {
		if values[i].Name == values[j].Name {
			return values[i].ID < values[j].ID
		}
		return values[i].Name < values[j].Name
	})
	return values
}

func displayName(team standings.Team) string { return standings.DisplayName(team) }

func scenarioTeamCode(team standings.Team) string {
	for _, value := range []string{team.Abbreviation, team.ShortName, team.Name, team.ID} {
		if value != "" {
			return value
		}
	}
	return "Unknown team"
}

func teamName(team standings.Team) teamNameView {
	return teamNameView{ID: team.ID, Name: displayName(team), LogoURL: clubLogoURL(team.ID), Code: scenarioTeamCode(team)}
}

func clubLogoURL(teamID string) string {
	if teamID == "" {
		return ""
	}
	return clubLogoBaseURL + url.PathEscape(teamID) + ".png"
}

func pointsPerGame(record standings.Record) float64 {
	if record.Played == 0 {
		return 0
	}
	return float64(record.Points) / float64(record.Played)
}

func perGameText(value, played int) string {
	if played == 0 {
		return "0.00"
	}
	return decimalText(float64(value)/float64(played), 2)
}

func signedPerGameText(value, played int) string {
	return plusText(perGameText(value, played))
}

func signedFloatText(value float64) string {
	return signedDecimalText(value, 2)
}

func scheduleDeltaText(value float64) string {
	return signedFloatText(math.Round(value*100) / 100)
}

// addResultBadges gives each row of a finished table one badge naming the
// best outcome its place earned under the season's rules, and lists every
// earned outcome in its title. Places follow the official total order, even
// when the reader switches to per-game or xG statistics. Unresolved ranks
// earn no badge.
func addResultBadges(rows []tableRowView, table []standings.TableRow, rules competition.Rules) []tableRowView {
	positions := map[string]int{}
	for i, row := range table {
		if !row.TieBreak.Undetermined {
			positions[row.Team.ID] = i + 1
		}
	}
	for i := range rows {
		place := positions[rows[i].TeamID]
		if place == 0 {
			continue
		}
		var phrases []string
		// Rules list outcomes from the smallest place threshold up, so the
		// first one earned is the best.
		for _, achievement := range rules.Achievements {
			if place > achievement.TopK {
				continue
			}
			if rows[i].ResultBadge == "" {
				rows[i].ResultBadge = achievement.Label
			}
			phrases = append(phrases, achievement.ID.Phrase())
		}
		if len(phrases) > 0 {
			rows[i].ResultTitle = "Earned " + joinConditions(phrases) + "."
		}
	}
	return rows
}

func officialStandingsNote(season string, adjustmentsUnavailable bool) string {
	note := "Ties: goal difference, wins, goals scored, head-to-head points, then head-to-head goals scored."
	if season < "2022" {
		note = "Ties: head-to-head, goal difference, goals scored, then away and home records."
	}
	if adjustmentsUnavailable {
		return note + " Official forfeit and deduction adjustments are unavailable because cached games are incomplete."
	}
	override := competition.HistoricalOutcomeOverrides()[season]
	if len(override.Awards) > 0 {
		note += " Official records include awarded 3–0 forfeits; xG includes played matches only."
	}
	for _, deduction := range override.Deductions {
		note += fmt.Sprintf(" Official points include a %d-point disciplinary deduction.", deduction.Points)
	}
	return note
}

func singularRoundLabel(label string) string {
	switch label {
	case "Quarterfinals":
		return "Quarterfinal"
	case "Semifinals":
		return "Semifinal"
	}
	return label
}

func (p *bracketPage) applyOutlooks(outlooks map[string]fixtureOutlookView) {
	for ri := range p.Rounds {
		for si := range p.Rounds[ri].Slots {
			slot := &p.Rounds[ri].Slots[si]
			if outlook, ok := outlooks[slot.ID]; ok {
				value := outlook
				if slot.Flipped {
					value = value.reversed()
				}
				slot.Outlook = &value
			}
		}
	}
}

// applyMatchPaths links slots whose fixture ASA has published. Expected
// pairings without a fixture stay unlinked.
func (p *bracketPage) applyMatchPaths() {
	for ri := range p.Rounds {
		for si := range p.Rounds[ri].Slots {
			slot := &p.Rounds[ri].Slots[si]
			if slot.Game != nil {
				slot.MatchPath = matchPath(p.MatchPathPrefix, slot.Game.ID)
			}
		}
	}
}

// Seeds annotate identities without changing published sides or historical paths.
func (p *bracketPage) applySeeds(seeds map[int]string) {
	for ri := range p.Rounds {
		for si := range p.Rounds[ri].Slots {
			slot := &p.Rounds[ri].Slots[si]
			for seed, id := range seeds {
				if slot.Home.ID == id {
					slot.Home.Seed = seed
				}
				if slot.Away.ID == id {
					slot.Away.Seed = seed
				}
			}
			slot.HomeTeam, slot.AwayTeam = slot.Home, slot.Away
		}
	}
}

func (p *seasonPage) applySeeds(seeds map[int]string) {
	for _, groups := range [][]fixtureGroupView{p.ResultFixtureGroups, p.UpcomingFixtureGroups} {
		for gi := range groups {
			for fi := range groups[gi].Games {
				game := &groups[gi].Games[fi]
				for seed, id := range seeds {
					if game.HomeTeam.ID == id {
						game.HomeSeed = seed
					}
					if game.AwayTeam.ID == id {
						game.AwaySeed = seed
					}
				}
			}
		}
	}
}

func competitionPresentation(scope requestCompetition, data cache.SeasonData) seasonPresentation {
	presentation := classifySeasonPhase(data, scope.Entry.Inventory)
	if scope.Entry.Kind == competition.StageKindKnockout && scope.Entry.BracketFormat != nil && len(data.Games) == len(scope.Entry.BracketFormat.Slots) {
		complete := true
		for _, game := range data.Games {
			if game.Status != fixtures.CompletedStatus || !validPlayoffRow(game) || fixtureWinner(game) == "" {
				complete = false
			}
		}
		if complete {
			presentation.Phase = seasonPhaseComplete
		}
	}
	return presentation
}
