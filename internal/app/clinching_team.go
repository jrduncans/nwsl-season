package app

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"html/template"
	"net/http"
	"net/url"
	"path"
	"slices"
	"strings"
	"time"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/competition"
	"github.com/jrduncans/nwsl-season/internal/engine"
	"github.com/jrduncans/nwsl-season/internal/fixtures"
	"github.com/jrduncans/nwsl-season/internal/forecast"
	"github.com/jrduncans/nwsl-season/internal/forecaststate"
	"github.com/jrduncans/nwsl-season/internal/scenarios"
	"github.com/jrduncans/nwsl-season/internal/simulation"
	"github.com/jrduncans/nwsl-season/internal/standings"
	"github.com/jrduncans/nwsl-season/internal/telemetry"
	"github.com/jrduncans/nwsl-season/internal/telemetry/nwslconv"
)

// clinchingTeamFile is the clinching team-page data file's name, without a
// content version, under the season's clinching path.
const clinchingTeamFile = "team.json"

// clinchingTeamPage holds a team's identity for the page header and, before
// full rest-of-season scenarios exist, its outlook lines (clinchingTeamOutlook).
type clinchingTeamPage struct {
	Team teamNameView
	// Eliminated marks a team out of every season outcome.
	Eliminated bool
	Lines      []clinchingLineView
	// Model names the forecast behind the outlook chances, empty without one.
	Model string
}

// clinchingTeamOption is a link to a team's clinching page.
type clinchingTeamOption struct {
	Team     teamNameView
	Path     string
	Selected bool
}

// clinchingLineView is one season outcome on an earlier-season team outlook
// page: a settled sentence, or how many wins clinch it without help.
type clinchingLineView struct {
	Title, Chance string
	Settled       string
	Wins          *clinchingRowView
}

// clinchingTeamDataResult is a season's encoded clinching data file and whether
// a degraded input went into it.
type clinchingTeamDataResult struct {
	part        versionedData
	degraded    bool
	degradedErr error
}

// clinchingDecisionLineView is one open season outcome on decision day, with
// its answer rows already drawn by the season engine.
type clinchingDecisionLineView struct {
	Phrase   string
	RowsHTML template.HTML
}

// clinchingDecisionView is a team's open season outcomes on decision day.
type clinchingDecisionView struct {
	Team  teamNameView
	Path  string
	Lines []clinchingDecisionLineView
	// EliminatedHTML are the results that end the team's season, drawn by the
	// season engine.
	EliminatedHTML template.HTML
}

// clinchingTeamPath is the season's clinching data file, under its content
// version.
func clinchingTeamPath(season, stageSlug, version string) string {
	return path.Join(stageURL(season, stageSlug), "clinching", "data", versionedName(clinchingTeamFile, version))
}

func (a *application) clinchingTeamBrowser(fromPath string, scope requestCompetition, teamID string, part versionedData) *scenarioBrowser {
	if !a.options.BrowserScenarios {
		return nil
	}
	return &scenarioBrowser{
		Worker: staticURL(fromPath, scenarioWorkerFile),
		Engine: staticURL(fromPath, engineFile),
		Data:   relativeURL(fromPath, clinchingTeamPath(scope.Season, scope.Entry.Slug, part.version)),
		Kind:   "clinching",
		Team:   teamID,
	}
}

// clinchingTeamData encodes a season's clinching data file for the engine and
// browsers. When includeForecast is true and the season has a bracket with
// matching seed pairs, it fits the default forecast model so browsers can
// calculate chances too. It reports whether a degraded archive read or failed
// forecast fit went into the bytes (keeping the cause), and propagates
// degradation to ctx.
func (a *application) clinchingTeamData(ctx context.Context, season string, rules competition.Rules, data cache.SeasonData, includeForecast bool) (clinchingTeamDataResult, error) {
	tracked, isDegraded := trackDegraded(ctx)
	scheduled := standingsGames(data.Games)
	achievements := make([]engine.ClinchingAchievement, 0, len(rules.Achievements))
	for _, achievement := range rules.Achievements {
		achievements = append(achievements, engine.ClinchingAchievement{ID: string(achievement.ID), TopK: achievement.TopK})
	}
	record := a.scoreRecord(tracked, season, data)
	pairs := seedPairs(season)
	places := playoffPlaces(rules)
	file := engine.ClinchingTeamData{
		Season:        season,
		PlayoffPlaces: places,
		Achievements:  achievements,
		SeedPairs:     pairs,
		Record:        engine.ScoreRecord{Margin: record.Margin, Goals: record.Goals},
		Complete:      oneMatchdayLeft(scheduled),
		Teams:         []engine.ForecastLabTeam{},
		Matches:       []engine.ForecastLabMatch{},
		Fixtures:      []engine.ForecastLabFixture{},
	}

	teams := slices.Clone(data.Teams)
	slices.SortFunc(teams, func(x, y standings.Team) int { return strings.Compare(x.ID, y.ID) })
	teamIndex := make(map[string]int, len(teams))
	for i, team := range teams {
		teamIndex[team.ID] = i
		view := teamName(team)
		file.Teams = append(file.Teams, engine.ForecastLabTeam{ID: team.ID, Name: view.Name, Code: view.Code, Logo: view.LogoURL})
	}

	sortedGames := slices.Clone(scheduled)
	slices.SortFunc(sortedGames, func(x, y standings.Game) int { return strings.Compare(x.ID, y.ID) })
	matchIndex := make(map[string]int, len(sortedGames))
	pendingIDs := []string{}
	for _, game := range sortedGames {
		home, homeOK := teamIndex[game.HomeTeamID]
		away, awayOK := teamIndex[game.AwayTeamID]
		if !homeOK || !awayOK {
			return clinchingTeamDataResult{}, fmt.Errorf("clinching game %q references an unknown team", game.ID)
		}
		match := engine.ForecastLabMatch{ID: game.ID, Home: home, Away: away}
		switch game.Status {
		case standings.CompletedStatus:
			if game.HomeScore == nil || game.AwayScore == nil {
				return clinchingTeamDataResult{}, fmt.Errorf("completed game %q has no score", game.ID)
			}
			match.Score = &[2]int{*game.HomeScore, *game.AwayScore}
		case simulation.RemainingStatus:
			pendingIDs = append(pendingIDs, game.ID)
		default:
			continue
		}
		matchIndex[game.ID] = len(file.Matches)
		file.Matches = append(file.Matches, match)
	}

	gamesByID := make(map[string]cache.Game, len(data.Games))
	for _, g := range data.Games {
		gamesByID[g.ASAID] = g
	}
	for _, id := range fixtureIDsInKickoffOrder(pendingIDs, gamesByID) {
		g := gamesByID[id]
		kickoffText, kickoffUTC := "", ""
		if kickoff, err := fixtures.ParseKickoff(g.KickoffUTC); err == nil {
			kickoffText = kickoff.In(a.options.Location).Format("Mon Jan 2, 3:04 PM MST")
			kickoffUTC = kickoff.UTC().Format(time.RFC3339)
		}
		file.Fixtures = append(file.Fixtures, engine.ForecastLabFixture{
			Match: matchIndex[id], Kickoff: kickoffText, KickoffUTC: kickoffUTC,
		})
	}

	var fitErr error
	if includeForecast && a.forecasts != nil && len(pairs) > 0 && places == 2*len(pairs) {
		model := forecast.Default().Model
		request := simulation.Request{
			Teams: data.Teams, Games: scheduled, XGoals: forecastXGoals(data),
			HistoricalVenue: forecastVenueSample(data), Model: model,
			Iterations: a.options.ForecastIterations, PlayoffPlaces: places, SeedPairs: pairs,
		}
		if question, err := simulation.Translate(request); err != nil {
			fitErr = fmt.Errorf("fit forecast model: %w", err)
			markDegraded(tracked)
		} else {
			expected := make([][2]float64, 0, len(pendingIDs))
			for _, match := range question.Request.Matches {
				if match.Expected != nil {
					expected = append(expected, *match.Expected)
				}
			}
			file.Forecast = &engine.ClinchingTeamForecast{
				ModelName:  model.Info().Name,
				Iterations: a.options.ForecastIterations,
				Seed:       question.Request.Seed,
				Expected:   expected,
			}
		}
	}

	body, err := json.Marshal(file)
	if err != nil {
		return clinchingTeamDataResult{}, err
	}
	degraded := isDegraded()
	var degradedErr error
	if degraded {
		if fitErr != nil {
			degradedErr = fitErr
		} else {
			degradedErr = errors.New("score-record archive unavailable or rebuilding")
		}
	}
	return clinchingTeamDataResult{
		part:        versionedData{body: body, version: contentVersion(body)},
		degraded:    degraded,
		degradedErr: degradedErr,
	}, nil
}

// clinchingTeamFileHandler serves a season's clinching team-page data file.
// It answers 404 whenever full clinching team pages aren't available. When the
// build is degraded (failed archive read, stale archive cache, or failed
// forecast fit), only a request matching the degraded version's hash is served;
// a mismatched or unversioned request gets an uncached 500 so browsers fall
// back to /api/ instead of being redirected to degraded data.
func (a *application) clinchingTeamFileHandler(w http.ResponseWriter, r *http.Request) {
	file, version := splitVersionedName(r.PathValue("file"))
	scope := a.requestScope(r)
	if file != clinchingTeamFile || !scope.Valid {
		http.NotFound(w, r)
		return
	}
	if _, ok := a.store.(interface {
		ScenarioForSnapshot(context.Context, string, string, string) (cache.ScenarioSnapshot, bool, error)
	}); !ok {
		http.NotFound(w, r)
		return
	}
	rules, verified := a.rulesForSeason(scope.Season, scope.Stage)
	if !scope.clinchingAvailable(rules, verified) {
		http.NotFound(w, r)
		return
	}
	decided, err := a.stageDecided(r.Context(), scope, toolClinching)
	if err != nil {
		a.forecastLabError(w, r, err)
		return
	}
	if decided {
		http.NotFound(w, r)
		return
	}
	data, err := a.loadSeasonData(r.Context(), scope.Season, scope.Stage)
	if err != nil {
		if errors.Is(err, errUncatalogedSeasonNotFound) {
			http.NotFound(w, r)
			return
		}
		a.forecastLabError(w, r, err)
		return
	}
	if classifySeasonPhase(data, scope.Entry.Inventory).Phase == seasonPhaseComplete {
		http.NotFound(w, r)
		return
	}
	if _, available := scenarios.RestOfSeason(scenarioScheduledGames(data.Games)); !available {
		http.NotFound(w, r)
		return
	}
	built, err := a.clinchingTeamData(r.Context(), scope.Season, rules, data, true)
	if err != nil {
		a.forecastLabError(w, r, err)
		return
	}
	if built.degraded && version != built.part.version {
		requested := version
		if requested == "" {
			requested = "unversioned"
		}
		recordPageLoadError(r, fmt.Errorf("clinching data file is degraded; requested version %s: %w", requested, built.degradedErr), telemetry.ErrorTypeOther)
		w.Header().Set("Cache-Control", cacheControlNoStore)
		http.Error(w, serverErrorMessage, http.StatusInternalServerError)
		return
	}
	writeVersionedData(w, r, a.cachePolicy(), pageLive, file, version, built.part)
}

// oneMatchdayLeft reports whether no team has more than one match left, so
// complete answers stay short.
func oneMatchdayLeft(games []standings.Game) bool {
	left := map[string]int{}
	for _, game := range games {
		if game.Status == simulation.RemainingStatus {
			left[game.HomeTeamID]++
			left[game.AwayTeamID]++
		}
	}
	for _, matches := range left {
		if matches > 1 {
			return false
		}
	}
	return true
}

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

// clinchingTeam renders one team's clinching page through the season engine.
// Every answer is worked out from the season's data file, which browsers use
// directly when Options.BrowserScenarios is enabled.
func (a *application) clinchingTeam(w http.ResponseWriter, r *http.Request, slug string, view clinchingPage, rules competition.Rules, data cache.SeasonData, games map[string]cache.Game) {
	api := scenarioAPIRequest(r)
	id, _, ok := a.openClinchingTeam(w, r, slug, &view, data)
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

	built, err := a.clinchingTeamData(r.Context(), view.Season, rules, data, true)
	if err != nil {
		a.renderError(w, r, fmt.Errorf("prepare clinching team data: %w", err))
		return
	}
	scope := a.requestScope(r)
	root := a.scenarioRoot(r, clinchingPath(view.Season, scope.Entry.Slug, clinchingRoute{View: clinchingViewTeam, Team: slug}), query)
	root.Browser = a.clinchingTeamBrowser(r.URL.Path, scope, id, built.part)
	view.Scenario = &root

	result, _, err := a.clinchingForecast(r.Context(), data, view.Season, rules, state)
	if errors.Is(err, errForecastOverloaded) && api {
		shedLoad(w, r, nwslconv.HTTPLoadShedForecast, "Clinching scenarios are busy; please try again shortly.", "1")
		return
	}
	request := engine.ClinchingTeamRequest{Data: built.part.body, Team: id, Assumed: state.Values()}
	if result != nil {
		request.Forecast = &result.Forecast
	} else {
		request.OmitForecast = true
	}
	html, err := engine.DrawClinchingTeam(r.Context(), request)
	if err != nil {
		a.renderError(w, r, fmt.Errorf("draw clinching team %s: %w", id, err))
		return
	}
	// #nosec G203 -- the engine's templates escape every value (engine/templates).
	view.TeamView = template.HTML(html)
	a.render(w, r, "clinchingTeam", &view)
}

// clinchingDecisions answers every open season outcome of view's contenders
// through the season engine. Once the matchday is the rest of the season, what
// clinches on the day and what a team needs are the same question.
func (a *application) clinchingDecisions(ctx context.Context, view clinchingPage, rules competition.Rules, data cache.SeasonData) ([]clinchingDecisionView, error) {
	built, err := a.clinchingTeamData(ctx, view.Season, rules, data, false)
	if err != nil {
		return nil, fmt.Errorf("prepare clinching decisions data: %w", err)
	}
	teamIDs := make([]string, 0, len(view.Contenders))
	for _, contender := range view.Contenders {
		teamIDs = append(teamIDs, contender.Team.ID)
	}
	drawn, err := engine.DrawClinchingDecisions(ctx, engine.ClinchingDecisionsRequest{Data: built.part.body, Teams: teamIDs})
	if err != nil {
		return nil, fmt.Errorf("draw clinching decisions: %w", err)
	}
	decisions := make([]clinchingDecisionView, 0, len(view.Contenders))
	for i, contender := range view.Contenders {
		decision := clinchingDecisionView{
			Team: contender.Team,
			Path: contender.Path,
			// #nosec G203 -- the engine's templates escape every value (engine/templates).
			EliminatedHTML: template.HTML(drawn[i].EliminatedHTML),
		}
		for _, line := range drawn[i].Lines {
			// #nosec G203 -- the engine's templates escape every value (engine/templates).
			decision.Lines = append(decision.Lines, clinchingDecisionLineView{Phrase: line.Phrase, RowsHTML: template.HTML(line.RowsHTML)})
		}
		decisions = append(decisions, decision)
	}
	return decisions, nil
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
