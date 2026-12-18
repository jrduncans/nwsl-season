package app

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"html/template"
	"net/http"
	"slices"
	"strings"

	"github.com/jrduncans/nwsl-season/internal/telemetry"
	"github.com/jrduncans/nwsl-season/internal/telemetry/nwslconv"
	"go.opentelemetry.io/otel/trace"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/competition"
	"github.com/jrduncans/nwsl-season/internal/engine"
	"github.com/jrduncans/nwsl-season/internal/forecast"
	"github.com/jrduncans/nwsl-season/internal/forecaststate"
	"github.com/jrduncans/nwsl-season/internal/simulation"
	"github.com/jrduncans/nwsl-season/internal/standings"
)

func playoffsForecastAvailable(season string, data cache.SeasonData, rules competition.Rules, verified bool) bool {
	entry, ok := competition.Lookup(season, "Regular Season")
	scope := requestCompetition{Season: season, Stage: entry.Stage, Entry: entry, Cataloged: ok}
	return scope.forecastAvailable(rules, verified) && finalStandingsSafe(classifySeasonPhase(data, entry.Inventory)) && forecastPlayoffBracket(season, playoffPlaces(rules)) != nil
}

func (a *application) playoffsForecast(w http.ResponseWriter, r *http.Request, scope requestCompetition) {
	rules, verified := a.rulesForSeason(scope.Season, "Regular Season")
	// Preserve capability gating before cache access for unsupported seasons.
	regular, ok := competition.Lookup(scope.Season, "Regular Season")
	regularScope := requestCompetition{Season: scope.Season, Stage: "Regular Season", Entry: regular, Cataloged: ok}
	if !regularScope.forecastAvailable(rules, verified) {
		a.renderUnavailableFeature(w, r, scope, "Forecast lab")
		return
	}
	data, err := a.loadSeasonData(r.Context(), scope.Season, "Regular Season")
	if err != nil {
		a.renderError(w, r, err)
		return
	}
	if !playoffsForecastAvailable(scope.Season, data, rules, verified) {
		a.renderUnavailableFeature(w, r, scope, "Forecast lab")
		return
	}
	modelID, ok := a.forecastPathModel(w, r)
	if !ok {
		return
	}
	query := scenarioQuery(r)
	state, err := forecaststate.ParsePlayoffs(modelID, query.Get("c"), query["p"], func(id string) bool { _, ok := forecast.Lookup(id); return ok })
	if err != nil {
		scenarioBadRequest(w, err)
		return
	}
	state.ComparisonModelID = forecast.CanonicalID(state.ComparisonModelID)
	if !requireCanonicalScenario(w, r, state.Query()) {
		return
	}
	trace.SpanFromContext(r.Context()).SetAttributes(nwslconv.ForecastTrigger("http"), nwslconv.ForecastModelID(state.ModelID), nwslconv.ForecastComparisonRequested(state.ComparisonModelID != ""), nwslconv.ForecastFixedAssumptionCount(len(state.PlayoffWinners)))
	places := playoffPlaces(rules)
	postseason, err := a.forecastPostseason(r.Context(), scope.Season, data, places)
	if err != nil {
		a.renderError(w, r, err)
		return
	}
	format := forecastPlayoffBracket(scope.Season, places)
	eligible := playoffScenarioSlots(*format, postseason)
	for id, match := range state.PlayoffWinners {
		current, ok := eligible[id]
		samePair := (current.Home == match.Home && current.Away == match.Away) || (current.Home == match.Away && current.Away == match.Home)
		if !ok || !samePair || (match.Winner != current.Home && match.Winner != current.Away) {
			http.Error(w, staleScenarioMessage, http.StatusConflict)
			return
		}
	}
	scenarioPostseason := *postseason
	if len(state.PlayoffWinners) > 0 {
		scenarioPostseason.Scenarios = state.PlayoffWinners
	}
	tasks := a.forecastTasks(data, state, places, &scenarioPostseason)
	if err := simulation.CheckPostseason(tasks[0].request); err != nil {
		http.Error(w, staleScenarioMessage, http.StatusConflict)
		return
	}
	var (
		results       []simulation.Result
		impactResults []simulation.Result
		omitImpact    bool
	)
	if postseason.Unavailable == "" {
		results, err = a.forecasts.results(withForecastTrigger(r.Context(), "http"), tasks)
		if err != nil {
			if r.Context().Err() != nil {
				return
			}
			if errors.Is(err, errForecastOverloaded) {
				shedLoad(w, r, nwslconv.HTTPLoadShedForecast, "Forecast lab is busy; please try again shortly.", "1")
				return
			}
			if errors.Is(err, context.DeadlineExceeded) {
				// The forecast.run span already logged the exception.
				markServerError(r, err, telemetry.ErrorTypeTimeout)
				http.Error(w, "Forecast lab took too long; please try again shortly.", http.StatusServiceUnavailable)
				return
			}
			a.renderError(w, r, err)
			return
		}
		if impactTasks := a.playoffImpactTasks(data, state, places, postseason, *format, eligible); len(impactTasks) > 0 {
			impactResults, err = a.forecasts.results(withForecastTrigger(r.Context(), "http"), impactTasks)
			if r.Context().Err() != nil {
				return
			}
			if err != nil {
				markDegraded(r.Context())
				omitImpact = true
				impactResults = nil
			}
		}
	}
	lab, err := a.playoffsForecastLabData(scope.Season, data, places, *format, postseason)
	if err != nil {
		a.renderError(w, r, err)
		return
	}
	page, err := a.forecastPage(r, data, scope.Season, rules, state)
	if err != nil {
		a.renderError(w, r, err)
		return
	}
	metadata, err := a.loadSeasonPage(r)
	if err != nil {
		a.renderError(w, r, err)
		return
	}
	page.Navigation = metadata.Navigation
	page.Scenario.Browser = a.forecastLabBrowser(r.URL.Path, scope, state.ModelID, lab)
	if page.View, err = drawPlayoffsForecast(r.Context(), lab, state, results, impactResults, omitImpact); err != nil {
		a.renderError(w, r, fmt.Errorf("draw playoffs forecast: %w", err))
		return
	}
	page.Title, page.Description = playoffsForecastMeta(scope)
	a.render(w, r, "forecast", &page)
}

// playoffsForecastLabData encodes the season's playoff data file. Withheld
// pages omit model fits and advance matrices, showing factual bracket progress
// without fitting through an unsafe snapshot.
func (a *application) playoffsForecastLabData(season string, data cache.SeasonData, places int, format competition.BracketFormat, postseason *simulation.Postseason) (versionedData, error) {
	file := engine.PlayoffsLab{
		Season:        season,
		Warning:       postseason.Unavailable,
		Iterations:    a.options.ForecastIterations,
		PlayoffPlaces: places,
		Teams:         []engine.ForecastLabTeam{},
		Qualifiers:    []engine.PlayoffsQualifier{},
		Rounds:        []engine.PlayoffsRound{},
		Slots:         []engine.PlayoffsSlot{},
	}

	// Order teams by ID, matching simulation.Translate.
	teams := slices.Clone(data.Teams)
	slices.SortFunc(teams, func(a, b standings.Team) int { return strings.Compare(a.ID, b.ID) })
	teamNumber := make(map[string]int, len(teams))
	for i, team := range teams {
		teamNumber[team.ID] = i
		view := teamName(team)
		file.Teams = append(file.Teams, engine.ForecastLabTeam{ID: team.ID, Name: view.Name, Code: view.Code, Logo: view.LogoURL})
	}

	for _, qualifier := range playoffQualifiers(season, data, len(format.Slots)+1) {
		if num, ok := teamNumber[qualifier.ID]; ok {
			file.Qualifiers = append(file.Qualifiers, engine.PlayoffsQualifier{Team: num, Seed: qualifier.Seed})
		}
	}

	roundIndex := make(map[string]int, len(format.Rounds))
	for i, round := range format.Rounds {
		roundIndex[round.ID] = i
		file.Rounds = append(file.Rounds, engine.PlayoffsRound{ID: round.ID, Label: round.Label, Singular: singularRoundLabel(round.Label)})
	}
	slots := sortedBracketSlots(format, roundIndex)
	slotNumber := make(map[string]int, len(slots))
	for i, slot := range slots {
		slotNumber[slot.ID] = i
	}
	labels := bracketSlotLabels(format)
	sources := make(map[string][]string, len(format.Connections))
	for _, connection := range format.Connections {
		sources[connection.DestinationSlotID] = connection.SourceSlotIDs
	}
	for _, slot := range slots {
		sides := engine.ForecastSides{Seeds: slot.SeedPair}
		if from := sources[slot.ID]; len(from) == 2 {
			sides.Winners = &[2]int{slotNumber[from[0]], slotNumber[from[1]]}
		}
		file.Slots = append(file.Slots, engine.PlayoffsSlot{
			ID: slot.ID, Label: labels[slot.ID], Round: roundIndex[slot.RoundID], Sides: sides,
		})
	}

	for seed := 1; seed <= places; seed++ {
		id := postseason.Seeds[seed]
		if id == "" {
			break
		}
		num, ok := teamNumber[id]
		if !ok {
			break
		}
		file.Seeds = append(file.Seeds, num)
	}

	for i, slot := range slots {
		match, ok := postseason.Slots[slot.ID]
		if !ok {
			continue
		}
		home, homeOK := teamNumber[match.Home]
		away, awayOK := teamNumber[match.Away]
		if !homeOK || !awayOK {
			continue
		}
		entry := engine.ForecastPlayoffMatch{Slot: i, Home: home, Away: away, Hosted: match.Hosted}
		if match.Winner != "" {
			if winner, ok := teamNumber[match.Winner]; ok {
				entry.Winner = &winner
			}
		}
		file.Matches = append(file.Matches, entry)
	}

	for _, id := range postseason.Eliminated {
		num, ok := teamNumber[id]
		if !ok {
			continue
		}
		entry := engine.PlayoffsEliminated{Team: num}
		if roundID := postseason.EliminatedRounds[id]; roundID != "" {
			if ri, ok := roundIndex[roundID]; ok {
				entry.Round = &ri
			}
		}
		file.Eliminated = append(file.Eliminated, entry)
	}

	for _, entry := range forecast.Catalog() {
		info := entry.Model.Info()
		model := engine.PlayoffsLabModel{
			ID: info.ID, Name: info.Name, Description: info.Description, Default: entry.Default,
		}
		if postseason.Unavailable == "" {
			request := a.forecastRequest(data, forecaststate.State{}, info.ID, places, postseason)
			question, err := simulation.Translate(request)
			if err != nil {
				return versionedData{}, fmt.Errorf("prepare playoff forecast model %s: %w", info.ID, err)
			}
			model.Seed = question.Request.Seed
			if question.Request.Bracket != nil {
				model.Advance = question.Request.Bracket.Advance
			}
		}
		file.Models = append(file.Models, model)
	}

	body, err := json.Marshal(file)
	if err != nil {
		return versionedData{}, err
	}
	return versionedData{body: body, version: contentVersion(body)}, nil
}

// sortedBracketSlots orders slots by round then ID, matching simulation.preparePlayoffs.
func sortedBracketSlots(format competition.BracketFormat, roundIndex map[string]int) []competition.BracketSlot {
	slots := slices.Clone(format.Slots)
	slices.SortFunc(slots, func(a, b competition.BracketSlot) int {
		if diff := roundIndex[a.RoundID] - roundIndex[b.RoundID]; diff != 0 {
			return diff
		}
		return strings.Compare(a.ID, b.ID)
	})
	return slots
}

// playoffImpactTasks builds the conditional simulation tasks for By match in
// the exact order the engine expects: non-final eligible unassumed slots in
// round and slot-ID order, better seed first.
func (a *application) playoffImpactTasks(data cache.SeasonData, state forecaststate.State, places int, postseason *simulation.Postseason, format competition.BracketFormat, eligible map[string]simulation.PostseasonMatch) []forecastTask {
	seeds := map[string]int{}
	for seed, id := range postseason.Seeds {
		seeds[id] = seed
	}
	roundIndex := make(map[string]int, len(format.Rounds))
	for i, round := range format.Rounds {
		roundIndex[round.ID] = i
	}
	slots := sortedBracketSlots(format, roundIndex)
	last := len(format.Rounds) - 1
	var tasks []forecastTask
	for ri, round := range format.Rounds {
		if ri == last {
			continue
		}
		for _, slot := range slots {
			if slot.RoundID != round.ID {
				continue
			}
			match, ok := eligible[slot.ID]
			if !ok {
				continue
			}
			if _, fixed := state.PlayoffWinners[slot.ID]; fixed {
				continue
			}
			sides := [2]string{match.Home, match.Away}
			if seeds[sides[0]] > seeds[sides[1]] {
				sides[0], sides[1] = sides[1], sides[0]
			}
			for _, winner := range sides {
				next := state.WithPlayoffWinner(slot.ID, simulation.PostseasonMatch{Home: match.Home, Away: match.Away, Winner: winner})
				scenario := *postseason
				scenario.Scenarios = next.PlayoffWinners
				tasks = append(tasks, a.forecastTasks(data, next, places, &scenario)[0])
			}
		}
	}
	return tasks
}

// drawPlayoffsForecast draws state's playoff scenario from forecasts already
// calculated: the model's, an optional comparison's, and By match's conditional
// runs.
func drawPlayoffsForecast(ctx context.Context, lab versionedData, state forecaststate.State, results, impact []simulation.Result, omitImpact bool) (template.HTML, error) {
	request := engine.PlayoffsForecastRequest{
		Lab: lab.body, Model: state.ModelID, Comparison: state.ComparisonModelID, Assumed: state.Values(), OmitImpact: omitImpact,
	}
	for _, result := range results {
		request.Forecasts = append(request.Forecasts, result.Forecast)
	}
	for _, result := range impact {
		request.Impact = append(request.Impact, result.Forecast)
	}
	html, err := engine.DrawPlayoffsForecast(ctx, request)
	// #nosec G203 -- the engine's templates escape every value (engine/templates).
	return template.HTML(html), err
}

// Eligible slots use recorded advancement only; one assumption cannot make
// another match eligible before its participants are established by the cache.
func playoffScenarioSlots(format competition.BracketFormat, state *simulation.Postseason) map[string]simulation.PostseasonMatch {
	result := map[string]simulation.PostseasonMatch{}
	if state == nil || state.Unavailable != "" {
		return result
	}
	sources := map[string][]string{}
	for _, connection := range format.Connections {
		sources[connection.DestinationSlotID] = connection.SourceSlotIDs
	}
	for _, slot := range format.Slots {
		actual := state.Slots[slot.ID]
		if actual.Winner != "" {
			continue
		}
		match := actual
		if match.Home == "" {
			if slot.SeedPair != nil {
				match.Home, match.Away = state.Seeds[slot.SeedPair[0]], state.Seeds[slot.SeedPair[1]]
			} else {
				from := sources[slot.ID]
				match.Home, match.Away = state.Slots[from[0]].Winner, state.Slots[from[1]].Winner
			}
		}
		if match.Home != "" && match.Away != "" {
			result[slot.ID] = match
		}
	}
	return result
}

type playoffQualifier struct {
	ID   string
	Seed int
}

func playoffQualifiers(season string, data cache.SeasonData, places int) []playoffQualifier {
	table, err := competition.OfficialStandings(season, data.Teams, standingsGames(data.Games), standings.OrderOfficialTotal)
	if err != nil {
		return nil
	}
	var result []playoffQualifier
	for i, row := range table {
		if i >= places {
			break
		}
		safe := true
		if row.TieBreak.Undetermined {
			for j, other := range table {
				if j >= places && slices.Contains(row.TieBreak.TiedTeamIDs, other.Team.ID) {
					safe = false
				}
			}
		}
		if safe {
			result = append(result, playoffQualifier{ID: row.Team.ID, Seed: i + 1})
		}
	}
	return result
}
