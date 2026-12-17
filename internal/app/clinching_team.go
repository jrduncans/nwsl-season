package app

import (
	"context"
	"errors"
	"fmt"
	"net/http"
	"net/url"
	"reflect"
	"slices"
	"sort"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/competition"
	"github.com/jrduncans/nwsl-season/internal/forecaststate"
	"github.com/jrduncans/nwsl-season/internal/scenarios"
	"github.com/jrduncans/nwsl-season/internal/simulation"
	"github.com/jrduncans/nwsl-season/internal/standings"
	"github.com/jrduncans/nwsl-season/internal/telemetry/nwslconv"
)

// clinchingTeamPage is one team's clinching page: its season outcomes, then
// each exact finish still possible.
type clinchingTeamPage struct {
	Team    teamNameView
	Builder forecastPage
	// Eliminated marks a team out of every season outcome, whose page says
	// only that.
	Eliminated bool
	Lines      []clinchingLineView
	Finishes   []clinchingFinishView
	// Model names the forecast behind the chances, empty without one.
	Model       string
	Assumptions [][]scenarioRequirementPart
}

// clinchingTeamOption is a link to a team's clinching page.
type clinchingTeamOption struct {
	Team     teamNameView
	Path     string
	Selected bool
}

// clinchingLineView is one season outcome: a sentence when it is settled, and
// otherwise a row for each of the team's own results.
type clinchingLineView struct {
	Title, Chance string
	// Phrase names the outcome inside a sentence.
	Phrase   string
	Clinched bool
	Settled  string
	Rows     []clinchingTonedRow
	// Wins is how many of its own matches a team must win to clinch, shown
	// until the rows exist.
	Wins *clinchingRowView
}

// clinchingFinishView is one exact finish. Rare lists own results that reach
// it only through an exception. Both are empty when the complete answer is too
// long to show.
type clinchingFinishView struct {
	Place, Matchup, Chance string
	Opponents              []clinchingOpponentView
	Rows, Rare             []clinchingTonedRow
}

// clinchingTonedRow is an answer row styled by its Tone: "yes", "no" or "open".
type clinchingTonedRow struct {
	clinchingAnswerView
	Tone string
}

// clinchingMaxOpponents bounds a finish's listed opponents, likeliest first.
const clinchingMaxOpponents = 3

// openClinchingTeam finds slug's team and fills what its page has at any point
// in the season: the title, the control and the team picker. It answers the
// request itself, returning false, for an unknown team or a former slug.
func (a *application) openClinchingTeam(w http.ResponseWriter, r *http.Request, slug string, view *clinchingPage, data cache.SeasonData) (string, *clinchingTeamPage, bool) {
	scope := a.requestScope(r)
	paths := newExploreTeamPaths([]cache.HistoricalSeason{{Entry: scope.Entry, Data: data}})
	pagePath := func(slug string) string {
		return relativeURL(r.URL.Path, clinchingPath(view.Season, scope.Entry.Slug, clinchingRoute{View: clinchingViewTeam, Team: slug}))
	}
	id, current, ok := paths.resolve(slug)
	if !ok || !slices.ContainsFunc(view.Standings, func(row tableRowView) bool { return row.TeamID == id }) || (!current && scenarioAPIRequest(r)) {
		a.notFound(w, r)
		return "", nil, false
	}
	if !current {
		// A renamed team's former slug.
		slug, _ = paths.slug(id)
		redirectRelative(w, pagePath(slug), http.StatusSeeOther)
		return "", nil, false
	}
	front := relativeURL(r.URL.Path, clinchingPath(view.Season, scope.Entry.Slug, clinchingRoute{}))
	team := &clinchingTeamPage{}
	for _, t := range data.Teams {
		if t.ID == id {
			team.Team = teamName(t)
		}
	}
	view.TeamPage = team
	view.TeamPicker = clinchingTeamPicker(view.Contenders, clinchingTeamOption{Team: team.Team, Path: pagePath(slug)})
	view.ViewControl = clinchingModes(clinchingViewTeam, front, pagePath(slug))
	view.Title, view.Description = clinchingTeamMeta(scope, team.Team.Name)
	for i := range view.Navigation {
		view.Navigation[i].Section = view.Navigation[i].Path == front
	}
	return id, team, true
}

// clinchingTeam renders one team's clinching page. Every answer is worked out
// from the season's data as it renders, so nothing is stored for it.
func (a *application) clinchingTeam(w http.ResponseWriter, r *http.Request, slug string, view clinchingPage, rules competition.Rules, data cache.SeasonData, labels map[string]string, games map[string]cache.Game) {
	api := scenarioAPIRequest(r)
	id, team, ok := a.openClinchingTeam(w, r, slug, &view, data)
	if !ok {
		return
	}
	state, err := forecaststate.Parse("clinching", "", scenarioQuery(r)["p"], func(id string) bool { return id == "clinching" })
	if err != nil {
		scenarioBadRequest(w, err)
		return
	}
	for id := range state.Fixed {
		if g, ok := games[id]; !ok || g.Status != simulation.RemainingStatus {
			http.Error(w, staleScenarioMessage, http.StatusConflict)
			return
		}
	}
	query := url.Values{}
	for _, value := range state.Values() {
		query.Add("p", value)
	}
	if api && len(state.Fixed) == 0 {
		scenarioBadRequest(w, errors.New("the clinching page shows this without assumptions"))
		return
	}
	if !requireCanonicalScenario(w, r, query) {
		return
	}
	release, ok := a.clinchingRenders.acquire(w, r)
	if !ok {
		return
	}
	defer release()

	root := a.scenarioRoot(r, clinchingPath(view.Season, a.requestScope(r).Entry.Slug, clinchingRoute{View: clinchingViewTeam, Team: slug}), query)
	view.Scenario = &root

	result, model, err := a.clinchingForecast(r.Context(), data, view.Season, rules, state)
	if errors.Is(err, errForecastOverloaded) && api {
		shedLoad(w, r, nwslconv.HTTPLoadShedForecast, "Clinching scenarios are busy; please try again shortly.", "1")
		return
	}
	odds := simulation.Result{}
	if result != nil {
		odds, team.Model = *result, model
	}
	request := clinchingAnswerRequest(data.Teams, standingsGames(data.Games), rules, id, state.Fixed, odds, a.scoreRecord(r.Context(), view.Season, data))
	answers, err := request.Answer(r.Context())
	if err != nil {
		a.renderError(w, r, fmt.Errorf("answer clinching for %s: %w", id, err))
		return
	}
	team.Builder = a.clinchingScenarioBuilder(data, state, slug, root)
	team.Assumptions = clinchingAssumptionParts(request.Fixed, id, labels, games)
	team.Lines = clinchingLineViews(answers, team.Team.Name, len(state.Fixed) > 0, labels, games)
	team.Finishes = clinchingFinishViews(answers, seedPairs(view.Season), labels, games)
	team.Eliminated = len(answers.Finishes) == 0 && !slices.ContainsFunc(answers.Lines, func(line scenarios.LineAnswer) bool { return line.State != scenarios.LineImpossible })
	a.render(w, r, "clinchingTeam", &view)
}

// clinchingDecisionView is a team's open season outcomes on decision day.
type clinchingDecisionView struct {
	Team  teamNameView
	Path  string
	Lines []clinchingLineView
	// Eliminated are the results that end the team's season.
	Eliminated []clinchingTonedRow
}

// clinchingDecisions answers every open season outcome of view's contenders.
// Once the matchday is the rest of the season, what clinches on the day and
// what a team needs are the same question.
func (a *application) clinchingDecisions(ctx context.Context, view clinchingPage, rules competition.Rules, data cache.SeasonData, labels map[string]string, games map[string]cache.Game) ([]clinchingDecisionView, error) {
	decisions := []clinchingDecisionView{}
	record := a.scoreRecord(ctx, view.Season, data)
	scheduled := standingsGames(data.Games)
	for _, team := range view.Contenders {
		answers, err := clinchingAnswerRequest(data.Teams, scheduled, rules, team.Team.ID, nil, simulation.Result{}, record).Answer(ctx)
		if err != nil {
			return nil, fmt.Errorf("answer clinching for %s: %w", team.Team.ID, err)
		}
		lines := slices.DeleteFunc(clinchingLineViews(answers, team.Team.Name, false, labels, games), func(line clinchingLineView) bool { return line.Settled != "" })
		decision := clinchingDecisionView{Team: team.Team, Path: team.Path}
		// Elimination has its own section, from the same answers, so that each
		// result and tiebreak is in one section or the other.
		for _, line := range answers.Lines {
			if line.Achievement.ID == competition.AchievementPlayoffs && line.State == scenarios.LineOpen {
				decision.Eliminated = slices.DeleteFunc(tonedAnswerRows(answers, mergedMatchRows(answers, line.Misses), missWords, labels, games), func(row clinchingTonedRow) bool { return row.Tone == "no" })
			}
		}
		for i := range lines {
			lines[i].Rows = slices.DeleteFunc(lines[i].Rows, func(row clinchingTonedRow) bool { return row.Tone == "no" })
		}
		lines = slices.DeleteFunc(lines, func(line clinchingLineView) bool { return len(line.Rows) == 0 })
		decision.Lines = lines
		decisions = append(decisions, decision)
	}
	return decisions, nil
}

// clinchingLineTitle names a season outcome as a heading.
func clinchingLineTitle(id competition.AchievementID) string {
	switch id {
	case competition.AchievementShield:
		return "Shield"
	case competition.AchievementPlayoffBye:
		return "Playoff bye"
	case competition.AchievementHomePlayoff:
		return "Home playoff game"
	case competition.AchievementPlayoffs:
		return "Playoffs"
	}
	return capitalize(string(id))
}

func clinchingLineViews(answers scenarios.Answers, name string, assumed bool, labels map[string]string, games map[string]cache.Game) []clinchingLineView {
	lines := make([]clinchingLineView, 0, len(answers.Lines))
	for _, line := range answers.Lines {
		view := clinchingLineView{Title: clinchingLineTitle(line.Achievement.ID), Phrase: line.Achievement.ID.Phrase()}
		switch line.State {
		case scenarios.LineClinched:
			view.Clinched = true
			view.Settled = clinchedSentence(name, line.Achievement.ID, assumed)
		case scenarios.LineImpossible:
			view.Settled = impossibleSentence(name, line.Achievement.ID, assumed)
		default:
			view.Chance = chanceText(line.Chance)
			view.Rows = tonedAnswerRows(answers, mergedMatchRows(answers, line.Rows), clinchWords, labels, games)
		}
		lines = append(lines, view)
	}
	return lines
}

// mergedMatchRows joins the results of a team's only remaining match that
// have the same answer, so "Win or draw" is one row. It keeps rows for more
// matches as they are: their results don't join into a phrase as short.
func mergedMatchRows(answers scenarios.Answers, rows []scenarios.AnswerRow) []scenarios.AnswerRow {
	if len(answers.GameIDs) != 1 {
		return rows
	}
	merged := []scenarios.AnswerRow{}
	for _, row := range rows {
		if last := len(merged) - 1; last >= 0 && row.Answer.Kind != scenarios.AnswerMany && reflect.DeepEqual(merged[last].Answer, row.Answer) {
			merged[last].Own = slices.Concat(merged[last].Own, row.Own)
			continue
		}
		merged = append(merged, row)
	}
	return merged
}

func clinchedSentence(name string, id competition.AchievementID, assumed bool) string {
	if assumed {
		return fmt.Sprintf("%s will have clinched %s with these assumptions.", name, id.Phrase())
	}
	return fmt.Sprintf("%s has clinched %s.", name, id.Phrase())
}

func impossibleSentence(name string, id competition.AchievementID, assumed bool) string {
	verb, given := "get", ""
	switch id {
	case competition.AchievementPlayoffs:
		verb = "make"
	case competition.AchievementShield:
		verb = "win"
	}
	if assumed {
		given = " with these assumptions"
	}
	return fmt.Sprintf("%s can’t %s %s%s.", name, verb, eliminationAchievementPhrase(id), given)
}

func clinchingFinishViews(answers scenarios.Answers, pairs [][2]int, labels map[string]string, games map[string]cache.Game) []clinchingFinishView {
	finishes := make([]clinchingFinishView, 0, len(answers.Finishes))
	for _, finish := range answers.Finishes {
		view := clinchingFinishView{Place: ordinalRank(finish.Place), Chance: chanceText(finish.Chance)}
		for _, pair := range pairs {
			for i, seed := range pair {
				if seed == finish.Place {
					_, view.Matchup = clinchingFinishHeading(seed, pair[1-i])
				}
			}
		}
		view.Rows = tonedAnswerRows(answers, finish.Rows, finishWords(finish.Place), labels, games)
		view.Rare = tonedAnswerRows(answers, finish.Rare, finishWords(finish.Place), labels, games)
		opponents := slices.Clone(finish.Opponents)
		sort.SliceStable(opponents, func(i, j int) bool { return opponents[i].Share > opponents[j].Share })
		for _, opponent := range opponents[:min(clinchingMaxOpponents, len(opponents))] {
			view.Opponents = append(view.Opponents, clinchingOpponentView{Code: labels[opponent.TeamID], Team: *teamPart(opponent.TeamID, labels).Team, Likelihood: likelihoodText(opponent.Share, opponent.Share >= 1-1e-12)})
		}
		finishes = append(finishes, view)
	}
	return finishes
}

// chanceText is a chance for something the exact answer says is possible but
// not certain, empty without a forecast.
func chanceText(chance *float64) string {
	if chance == nil {
		return ""
	}
	return likelihoodText(max(*chance, 1e-9), false)
}

func tonedAnswerRows(answers scenarios.Answers, rows []scenarios.AnswerRow, words clinchingAnswerWords, labels map[string]string, games map[string]cache.Game) []clinchingTonedRow {
	views := make([]clinchingTonedRow, 0, len(rows))
	for _, row := range rows {
		view := clinchingTonedRow{clinchingAnswerView: clinchingAnswerRow(answers, row, words, labels, games), Tone: "open"}
		switch {
		case row.Answer.Kind == scenarios.AnswerYes:
			view.Tone = "yes"
		case row.Answer.Kind == scenarios.AnswerNo && len(row.Answer.Assumed) == 0:
			// With an exception it is possible, though only barely.
			view.Tone = "no"
		}
		views = append(views, view)
	}
	return views
}

// clinchingScenarioBuilder is the Assume match results control for state.
func (a *application) clinchingScenarioBuilder(data cache.SeasonData, state forecaststate.State, slug string, root scenarioRoot) forecastPage {
	builder := forecastPage{ClinchingTeam: slug, Scenario: root, StateValues: state.Values(), Teams: forecastTeamOptions(data.Teams)}
	builder.AllFixtures = forecastFixtures(data, state, a.options.Location, "")
	builder.Fixtures = builder.AllFixtures
	builder.AtFixedLimit = len(state.Fixed) >= forecaststate.MaxFixed
	builder.CanAdd = len(builder.Fixtures) > 0 && !builder.AtFixedLimit
	builder.Remaining = len(builder.AllFixtures) + len(state.Fixed)
	builder.FixedCount = len(state.Fixed)
	if builder.CanAdd {
		builder.DefaultHome, builder.DefaultAway = builder.Fixtures[0].Home, builder.Fixtures[0].Away
	}
	builder.Assumptions = forecastAssumptions(data, state, func(id string) string { return state.Without(id).Query().Encode() }, a.options.Location)
	return builder
}

// clinchingContenders links each team that can still make the playoffs, in
// table order.
func clinchingContenders(view clinchingPage, results []cache.ScenarioResult, data cache.SeasonData, scope requestCompetition, from string) []clinchingTeamOption {
	last := 0
	for _, result := range results {
		last = max(last, result.TopK)
	}
	eliminated := map[string]bool{}
	for _, result := range results {
		if result.TopK == last && result.AlreadyEliminated {
			eliminated[result.TeamID] = true
		}
	}
	paths := newExploreTeamPaths([]cache.HistoricalSeason{{Entry: scope.Entry, Data: data}})
	options := []clinchingTeamOption{}
	for _, row := range view.Standings {
		i := slices.IndexFunc(data.Teams, func(team standings.Team) bool { return team.ID == row.TeamID })
		if i < 0 || eliminated[row.TeamID] {
			continue
		}
		slug, _ := paths.slug(row.TeamID)
		options = append(options, clinchingTeamOption{Team: teamName(data.Teams[i]), Path: relativeURL(from, clinchingPath(view.Season, scope.Entry.Slug, clinchingRoute{View: clinchingViewTeam, Team: slug}))})
	}
	return options
}
