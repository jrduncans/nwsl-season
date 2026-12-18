package app

import (
	"context"
	"encoding/json"
	"fmt"
	"html/template"
	"net/http"
	"path"
	"slices"
	"strings"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/competition"
	"github.com/jrduncans/nwsl-season/internal/engine"
	"github.com/jrduncans/nwsl-season/internal/forecast"
	"github.com/jrduncans/nwsl-season/internal/forecaststate"
	"github.com/jrduncans/nwsl-season/internal/simulation"
	"github.com/jrduncans/nwsl-season/internal/telemetry"
)

// Forecast Lab's scenarios run in the visitor's browser. A season's data file
// (engine.ForecastLab) has every model's numbers for it. The page links that
// file, the season engine and scenario-worker.js, which feeds one to the other
// and returns the page's scenario root as HTML. The server draws its own pages
// from the same file with the same engine, so both show the same thing.

// forecastLabFile is the data file's name, without a version, under the
// season's forecast path.
const forecastLabFile = "lab.json"

// engineFile and scenarioWorkerFile are what browsers calculate scenarios with.
const (
	engineFile         = "engine.wasm"
	scenarioWorkerFile = "scenario-worker.js"
)

// forecastLab is what a regular season's data file is made from.
type forecastLab struct {
	data       cache.SeasonData
	scope      requestCompetition
	rules      competition.Rules
	verified   bool
	postseason *simulation.Postseason
}

// forecastLabData fits every model and encodes the season's data file.
func (a *application) forecastLabData(ctx context.Context, lab forecastLab) (versionedData, error) {
	data, inventory, places := lab.data, lab.scope.Entry.Inventory, playoffPlaces(lab.rules)
	file := engine.ForecastLab{
		Season: lab.scope.Season, ScheduleNote: forecastScheduleNote(data, inventory, false, false), VenueNote: forecastVenueNote,
		Iterations: a.options.ForecastIterations, PlayoffPlaces: places,
		Teams: []engine.ForecastLabTeam{}, Matches: []engine.ForecastLabMatch{}, Fixtures: []engine.ForecastLabFixture{},
	}
	file.ResultsThrough, _ = latestCompletedMatchDate(data.Games, a.options.Location)

	var question simulation.Question
	for _, entry := range forecast.Catalog() {
		info := entry.Model.Info()
		request := a.forecastRequest(data, forecaststate.State{}, info.ID, places, lab.postseason)
		var err error
		if question, err = simulation.Translate(request); err != nil {
			return versionedData{}, fmt.Errorf("prepare forecast model %s: %w", info.ID, err)
		}
		model := engine.ForecastLabModel{
			ID: info.ID, Name: info.Name, Description: info.Description, Inputs: info.Inputs, Assumptions: info.Assumptions,
			Default: entry.Default, VenuePending: forecastVenuePending(data, info.ID), Seed: question.Request.Seed, Expected: [][2]float64{},
		}
		for _, match := range question.Request.Matches {
			if match.Expected != nil {
				model.Expected = append(model.Expected, *match.Expected)
			}
		}
		if question.Request.Bracket != nil {
			bracket := *question.Request.Bracket
			model.Advance, bracket.Advance = bracket.Advance, nil
			file.Bracket = &bracket
		}
		file.Models = append(file.Models, model)
	}

	// Every model's question has the same teams and matches.
	certainty := a.forecastCertainties(ctx, data, lab.scope, lab.rules, lab.verified, classifySeasonPhase(data, inventory))
	for _, team := range question.Teams {
		view := teamName(team)
		file.Teams = append(file.Teams, engine.ForecastLabTeam{ID: team.ID, Name: view.Name, Code: view.Code, Logo: view.LogoURL})
		file.Clinched = append(file.Clinched, certainPlaces(certainty.clinched[team.ID]))
		file.Eliminated = append(file.Eliminated, certainPlaces(certainty.eliminated[team.ID]))
	}
	number := make(map[string]int, len(question.Games))
	for at, game := range question.Games {
		number[game.ID] = at
		match := question.Request.Matches[at]
		file.Matches = append(file.Matches, engine.ForecastLabMatch{ID: game.ID, Home: match.Home, Away: match.Away, Score: match.Score})
	}
	for _, fixture := range forecastFixtures(data, forecaststate.State{}, a.options.Location, "") {
		file.Fixtures = append(file.Fixtures, engine.ForecastLabFixture{Match: number[fixture.ID], Kickoff: fixture.Kickoff, KickoffUTC: fixture.KickoffUTC})
	}

	body, err := json.Marshal(file)
	if err != nil {
		return versionedData{}, err
	}
	return versionedData{body: body, version: contentVersion(body)}, nil
}

func certainPlaces(places map[int]bool) []int {
	certain := []int{}
	for place := range places {
		certain = append(certain, place)
	}
	slices.Sort(certain)
	return certain
}

// drawForecastLab draws state's scenario from forecasts already calculated:
// its model's, then its comparison's.
func drawForecastLab(ctx context.Context, lab versionedData, state forecaststate.State, results []simulation.Result) (template.HTML, error) {
	request := engine.ForecastLabRequest{Lab: lab.body, Model: state.ModelID, Comparison: state.ComparisonModelID, Assumed: state.Values()}
	for _, result := range results {
		request.Forecasts = append(request.Forecasts, result.Forecast)
	}
	html, err := engine.DrawForecastLab(ctx, request)
	// #nosec G203 -- the engine's templates escape every value (engine/templates).
	return template.HTML(html), err
}

// forecastLabPath is the season's data file, under its content version.
func forecastLabPath(season, stageSlug, version string) string {
	return path.Join(stageURL(season, stageSlug), "forecast", "data", versionedName(forecastLabFile, version))
}

// forecastLabFileHandler serves a season's data file. A season without a
// Forecast Lab has none.
func (a *application) forecastLabFileHandler(w http.ResponseWriter, r *http.Request) {
	file, version := splitVersionedName(r.PathValue("file"))
	scope := a.requestScope(r)
	if file != forecastLabFile || !scope.Valid {
		http.NotFound(w, r)
		return
	}
	if scope.Stage == "Playoffs" {
		a.playoffsForecastLabFileHandler(w, r, scope, file, version)
		return
	}
	rules, verified := a.rulesForSeason(scope.Season, scope.Stage)
	if !scope.forecastAvailable(rules, verified) {
		http.NotFound(w, r)
		return
	}
	decided, err := a.stageDecided(r.Context(), scope, toolForecast)
	if err != nil {
		a.forecastLabError(w, r, err)
		return
	}
	if decided {
		http.NotFound(w, r)
		return
	}
	data, season, rules, err := a.forecastData(r)
	if err != nil {
		a.forecastLabError(w, r, err)
		return
	}
	if playoffsForecastAvailable(season, data, rules, verified) {
		http.NotFound(w, r)
		return
	}
	postseason, err := a.forecastPostseason(r.Context(), season, data, playoffPlaces(rules))
	if err != nil {
		a.forecastLabError(w, r, err)
		return
	}
	lab, err := a.forecastLabData(r.Context(), forecastLab{data: data, scope: scope, rules: rules, verified: verified, postseason: postseason})
	if err != nil {
		a.forecastLabError(w, r, err)
		return
	}
	writeVersionedData(w, r, a.cachePolicy(), pageLive, file, version, lab)
}

func (a *application) playoffsForecastLabFileHandler(w http.ResponseWriter, r *http.Request, scope requestCompetition, file, version string) {
	decided, err := a.stageDecided(r.Context(), scope, toolForecast)
	if err != nil {
		a.forecastLabError(w, r, err)
		return
	}
	if decided {
		http.NotFound(w, r)
		return
	}
	rules, verified := a.rulesForSeason(scope.Season, "Regular Season")
	regular, ok := competition.Lookup(scope.Season, "Regular Season")
	regularScope := requestCompetition{Season: scope.Season, Stage: "Regular Season", Entry: regular, Cataloged: ok}
	if !regularScope.forecastAvailable(rules, verified) {
		http.NotFound(w, r)
		return
	}
	data, err := a.loadSeasonData(r.Context(), scope.Season, "Regular Season")
	if err != nil {
		a.forecastLabError(w, r, err)
		return
	}
	if !playoffsForecastAvailable(scope.Season, data, rules, verified) {
		http.NotFound(w, r)
		return
	}
	places := playoffPlaces(rules)
	postseason, err := a.forecastPostseason(r.Context(), scope.Season, data, places)
	if err != nil {
		a.forecastLabError(w, r, err)
		return
	}
	lab, err := a.playoffsForecastLabData(scope.Season, data, places, *forecastPlayoffBracket(scope.Season, places), postseason)
	if err != nil {
		a.forecastLabError(w, r, err)
		return
	}
	writeVersionedData(w, r, a.cachePolicy(), pageLive, file, version, lab)
}

func (a *application) forecastLabError(w http.ResponseWriter, r *http.Request, err error) {
	if r.Context().Err() != nil {
		return
	}
	recordPageLoadError(r, err, telemetry.ErrorTypeOther)
	http.Error(w, serverErrorMessage, http.StatusInternalServerError)
}

// scenarioBrowser is what a page's script needs to calculate scenarios itself.
// Without it, or if it fails, the script asks the scenario endpoint.
type scenarioBrowser struct {
	Worker, Engine, Data, Model, Kind string
}

func (a *application) forecastLabBrowser(fromPath string, scope requestCompetition, modelID string, lab versionedData) *scenarioBrowser {
	if !a.options.BrowserScenarios {
		return nil
	}
	kind := ""
	if scope.Stage == "Playoffs" {
		kind = "playoffs"
	}
	return &scenarioBrowser{
		Worker: staticURL(fromPath, scenarioWorkerFile), Engine: staticURL(fromPath, engineFile),
		Data: relativeURL(fromPath, forecastLabPath(scope.Season, scope.Entry.Slug, lab.version)), Model: modelID, Kind: kind,
	}
}

const forecastVenueNote = "Two-season home/away history is still syncing; venue rates temporarily use this season only."

// forecastVenuePending reports whether a model should use earlier seasons' home
// advantage that the cache doesn't have yet.
func forecastVenuePending(data cache.SeasonData, modelID string) bool {
	usesXG := strings.HasPrefix(modelID, "xg-poisson-")
	return (usesXG || strings.HasPrefix(modelID, "results-poisson-")) && !historicalVenueReady(data, usesXG)
}
