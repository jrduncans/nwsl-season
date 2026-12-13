package app

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"html/template"
	"io/fs"
	"net/http"
	"net/url"
	"path"
	"slices"
	"sort"
	"strings"
	"sync"
	"time"

	evaluationdata "github.com/jrduncans/nwsl-season/docs"
	"github.com/jrduncans/nwsl-season/internal/backtest"
	"github.com/jrduncans/nwsl-season/internal/bracket"
	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/clinching"
	"github.com/jrduncans/nwsl-season/internal/competition"
	"github.com/jrduncans/nwsl-season/internal/fixtures"
	"github.com/jrduncans/nwsl-season/internal/scenarios"
	"github.com/jrduncans/nwsl-season/internal/standings"
	"github.com/jrduncans/nwsl-season/internal/strength"
	"github.com/jrduncans/nwsl-season/internal/telemetry"
	"github.com/jrduncans/nwsl-season/internal/telemetry/nwslconv"
	"go.opentelemetry.io/otel/attribute"
	"go.opentelemetry.io/otel/trace"
)

const (
	defaultSeason   = "2026"
	defaultStage    = "Regular Season"
	remainingStatus = fixtures.PreMatchStatus

	// Forecast Lab simulates complete seasons and is deliberately constrained so
	// a few expensive requests cannot consume the entire HTTP process.
	defaultForecastConcurrency = 4
	defaultForecastTimeout     = 15 * time.Second
)

// Store reads page data from the local cache.
type Store interface {
	Status(context.Context, string, string) (cache.Status, error)
	Season(context.Context, string, string) (cache.SeasonData, error)
}

// Options contains season rules that are intentionally explicit at the HTTP boundary.
type Options struct {
	CurrentSeason       string
	Stage               string
	Rules               competition.Rules
	ForecastIterations  int
	ForecastConcurrency int
	ForecastTimeout     time.Duration
	Location            *time.Location
	// PublicURL is the absolute site root for social sharing tags. Empty
	// leaves out the tags that need an absolute URL, such as the share image.
	PublicURL string
	// EdgeCachePurge reports that the server purges Cloudflare's edge cache by
	// tag after a sync changes data, so pages may stay at the edge much longer.
	// See cache_headers.go.
	EdgeCachePurge bool
	// ExploreConcurrency bounds concurrent Explore renders; see
	// renderLimiter.
	ExploreConcurrency int
	// MaxInFlight bounds the requests handled at once and RequestTimeout
	// how long each may take; see requestBounds.
	MaxInFlight    int
	RequestTimeout time.Duration
	// Turnstile, when set, makes scenario endpoint requests carry a
	// verified Cloudflare Turnstile token. See TurnstileOptions.
	Turnstile *TurnstileOptions
	// renderWait is how long a request waits for an Explore or heavy
	// clinching render slot.
	renderWait time.Duration
}

// NewHandler wires the application routes using the current-season defaults.
func NewHandler(store Store) http.Handler {
	return NewHandlerWithOptions(store, Options{})
}

// NewHandlerWithOptions wires the application routes with explicit season rules.
func NewHandlerWithOptions(store Store, options Options) http.Handler {
	return NewApplication(store, options)
}

// Application is the HTTP application plus its process-local forecast cache.
// It exposes forecast warm-up for server startup while still implementing
// http.Handler for callers that only need to serve requests.
type Application struct {
	handler http.Handler
	app     *application
}

// NewApplication wires the application routes with explicit season rules.
func NewApplication(store Store, options Options) *Application {
	return newApplicationWithForecastExecutor(store, options, nil)
}

// ServeHTTP implements http.Handler.
func (a *Application) ServeHTTP(w http.ResponseWriter, r *http.Request) {
	a.handler.ServeHTTP(w, r)
}

func newHandlerWithForecastExecutor(store Store, options Options, forecasts *forecastExecutor) http.Handler {
	return newApplicationWithForecastExecutor(store, options, forecasts)
}

func newApplicationWithForecastExecutor(store Store, options Options, forecasts *forecastExecutor) *Application {
	options = defaultOptions(options)
	pages := template.Must(template.New("").Funcs(template.FuncMap{"shareImageURL": func() string { return shareImageURL(options.PublicURL) }, "preloads": preloads, "staticSibling": staticSibling, "documentTitle": documentTitle, "pageDescription": pageDescription, "scenarioLinkText": scenarioLinkText, "sitePath": sitePath}).ParseFS(pageFiles, "templates/*.html"))
	staticFS, err := fs.Sub(pageFiles, "static")
	if err != nil {
		panic(err)
	}

	if forecasts == nil {
		forecasts = newForecastExecutor(options.ForecastConcurrency, options.ForecastTimeout)
	}
	application := &application{store: store, options: options, mount: mountPath(options.PublicURL), pages: pages, forecasts: forecasts,
		clinchingRenders:     newRenderLimiter(clinchingRenderConcurrency, options.renderWait, "Clinching scenarios are busy; please try again shortly.", nwslconv.HTTPLoadShedClinchingRender),
		exploreRenders:       newRenderLimiter(options.ExploreConcurrency, options.renderWait, "Explore is busy; please try again shortly.", nwslconv.HTTPLoadShedExploreRender),
		scenarioCalculations: make(chan struct{}, scenarioCalculationConcurrency),
		rendered:             newRenderedPages(pageBuildVersion(options), defaultPageCacheBytes)}
	mux := http.NewServeMux()
	bounds := newRequestBounds(options.MaxInFlight, options.RequestTimeout)
	handle := func(pattern string, handler http.HandlerFunc) { mux.Handle(pattern, bounds.wrap(handler)) }
	// page routes go through the page cache, inside the bounds and after the
	// mux has named the route for telemetry.
	page := func(pattern string, handler http.HandlerFunc) { handle(pattern, application.cached(handler)) }
	handle("GET /", application.root)
	handle("GET /seasons", application.seasons)
	page("GET /explore", application.explore)
	page("GET /explore/{slug}", application.explore)
	page("GET /explore/{slug}/{team}", application.explore)
	page("GET /explore/{slug}/{team}/{opponent}", application.explore)
	handle("GET "+exploreDataPath+"{part}", application.exploreData)
	page("GET /seasons/{season}/{stage}", application.season)
	page("GET /seasons/{season}/{stage}/fixtures", application.fixtures)
	page("GET /seasons/{season}/{stage}/schedule-difficulty", application.scheduleDifficulty)
	page("GET /seasons/{season}/{stage}/forecast", application.forecast)
	page("GET /seasons/{season}/{stage}/forecast/{model}", application.forecast)
	handle("GET /seasons/{season}/{stage}/model-evaluation", application.stageModelEvaluation)
	handle("GET "+modelEvaluationPath, application.modelEvaluation)
	// Clinching views and their deeper pages are a fixed list of paths per
	// data update; see clinchingRoute.
	for _, pattern := range clinchingPatterns {
		page("GET /seasons/{season}/{stage}/clinching"+pattern, application.clinching)
	}
	// The scenario endpoint: each scenario page's path under /api, with the
	// scenario in the query. See scenario_api.go.
	for _, route := range []struct {
		pattern string
		page    http.HandlerFunc
	}{
		{"/forecast", application.forecast},
		{"/forecast/{model}", application.forecast},
		{"/clinching/seeding", application.clinching},
		{"/clinching/seeding/{team}", application.clinching},
	} {
		handle("GET "+scenarioAPIPrefix+"/seasons/{season}/{stage}"+route.pattern, application.scenarioAPI(route.page))
	}
	page("GET /seasons/{season}/{stage}/matches/{id}", application.match)
	handle("GET "+communityPath, application.community)
	handle("GET "+privacyPath, application.privacy)
	handle("GET /healthz", health)
	handle("GET /robots.txt", robotsTxt(options.PublicURL, application.cachePolicy()))
	page("GET "+sitemapPath, application.sitemap)
	for iconPath := range rootIcons {
		handle("GET "+iconPath, rootIcon)
	}
	handle("GET /cache/status", func(w http.ResponseWriter, r *http.Request) {
		application.statusMemo.serve(w, r, cacheStatus(store, options.CurrentSeason, options.Stage, options.Rules.Version))
	})
	mux.Handle("GET /static/", bounds.wrap(http.StripPrefix("/static/", staticHandler(staticFS, application.cachePolicy()))))
	policy := contentSecurityPolicy
	if options.Turnstile != nil {
		policy = contentSecurityPolicyWithTurnstile
	}
	return &Application{handler: withSecurityHeaders(policy, withServerErrorTelemetry(withCacheHeaders(application.cachePolicy(), withBasePath(application.mount, mux)))), app: application}
}

func (a *application) cachePolicy() cachePolicy {
	return cachePolicy{currentSeason: a.options.CurrentSeason, purged: a.options.EdgeCachePurge, mount: a.mount}
}

func (a *application) clinching(w http.ResponseWriter, r *http.Request) {
	scope := a.requestScope(r)
	route, routed := parseClinchingRoute(r)
	if !scope.Valid || !routed {
		a.notFound(w, r)
		return
	}
	if a.redirectDecidedStage(w, r, scope, toolClinching) {
		return
	}
	rules, verified := a.rulesForSeason(scope.Season, scope.Stage)
	if !scope.clinchingAvailable(rules, verified) {
		a.renderUnavailableFeature(w, r, scope, "Clinching scenarios")
		return
	}
	page, err := a.loadSeasonPage(r)
	if err != nil {
		a.renderError(w, r, err)
		return
	}
	if page.Phase == seasonPhaseComplete {
		a.renderUnavailableFeatureWithNavigation(w, r, scope, "Clinching scenarios", page.Navigation)
		return
	}
	rules, _ = a.rulesForSeason(page.Season, page.Stage)
	page.Title, page.Description = clinchingMeta(scope)
	view := clinchingPage{seasonPage: page, StatusScriptPath: staticURL(r.URL.Path, "clinching-status.js"), Actionable: []clinchingRowView{}, NoHelp: []clinchingRowView{}, Elimination: []clinchingRowView{}, Eliminated: []clinchingStatusGroupView{}, AlreadyClinched: []clinchingStatusGroupView{}, SlateGroups: []fixtureGroupView{}}
	store, ok := a.store.(interface {
		ScenarioForSnapshot(context.Context, string, string, string) (cache.ScenarioSnapshot, bool, error)
	})
	if !ok || page.Season == "" {
		view.State = "Scenario calculations are unavailable."
		a.render(w, r, "clinching", &view)
		return
	}
	data, err := a.loadSeasonData(r.Context(), page.Season, page.Stage)
	if err != nil {
		a.renderError(w, r, err)
		return
	}
	teamLabels := map[string]string{}
	teamNames := map[string]string{}
	teamViews := map[string]teamNameView{}
	for _, t := range data.Teams {
		teamLabels[t.ID] = scenarioTeamCode(t)
		teamNames[t.ID] = displayName(t)
		teamViews[t.ID] = teamName(t)
	}
	standingsPositions := map[string]int{}
	for _, row := range page.Standings {
		standingsPositions[row.TeamID] = row.Position
	}
	games := map[string]cache.Game{}
	for _, g := range data.Games {
		games[g.ASAID] = g
	}
	alreadyClinchedRows := []clinchingRowView{}
	qualification := map[string]cache.QualificationStatus{}
	if store, ok := a.store.(interface {
		QualificationForSnapshot(context.Context, string, string) (cache.QualificationSnapshot, bool, error)
	}); ok {
		value, found, err := store.QualificationForSnapshot(r.Context(), data.FixtureSnapshotID, rules.Version)
		if err != nil {
			a.renderError(w, r, err)
			return
		}
		if found {
			for _, status := range value.Statuses {
				qualification[status.TeamID+"\x00"+string(status.Achievement)] = status
				if status.Status == clinching.Clinched {
					alreadyClinchedRows = append(alreadyClinchedRows, clinchingRowView{Team: teamViews[status.TeamID], Achievement: status.Achievement.Phrase(), AchievementRank: status.TopK, StandingsPosition: standingsPositions[status.TeamID]})
				}
			}
		}
	}
	view.AlreadyClinched = groupClinchingStatusRows(highestClinchedRows(alreadyClinchedRows))
	next, found, err := store.ScenarioForSnapshot(r.Context(), data.FixtureSnapshotID, rules.Version, scenarios.DefinitionVersion)
	if err != nil {
		a.renderError(w, r, err)
		return
	}
	if !found {
		view.State = "Recalculation pending."
		a.render(w, r, "clinching", &view)
		return
	}
	// Rest-of-season scenarios exist once two or fewer matchdays are left. On
	// decision day the next slate is the rest of the season, so only that
	// view is shown.
	snapshot := next
	seasonSlate, seasonAvailable := scenarios.DefineSeasonSlate(scenarioScheduledGames(data.Games))
	decisionDay := seasonAvailable && scenarios.CoversSameFixtures(next.Run.Slate, seasonSlate)
	if route.View != clinchingViewNextMatchday && !seasonAvailable {
		a.notFound(w, r)
		return
	}
	if decisionDay && route.View == clinchingViewRestOfSeason && !route.Scenarios {
		// On decision day the bare path is the rest of the season.
		redirectRelative(w, relativeURL(r.URL.Path, clinchingPath(page.Season, scope.Entry.Slug, clinchingRoute{})), http.StatusSeeOther)
		return
	}
	seeding := route.View == clinchingViewSeeding
	view.RestOfSeason = decisionDay || route.View != clinchingViewNextMatchday
	if seasonAvailable {
		selected := clinchingViewNextMatchday
		if view.RestOfSeason {
			selected = clinchingViewRestOfSeason
		}
		restPath := clinchingPath(page.Season, scope.Entry.Slug, clinchingRoute{View: clinchingViewRestOfSeason})
		if decisionDay {
			restPath = clinchingPath(page.Season, scope.Entry.Slug, clinchingRoute{})
		}
		options := []exploreSegment{{Value: clinchingViewRestOfSeason, Label: "Rest of season", Path: relativeURL(r.URL.Path, restPath)}, {Value: clinchingViewSeeding, Label: "Seeding", Path: relativeURL(r.URL.Path, clinchingPath(page.Season, scope.Entry.Slug, clinchingRoute{View: clinchingViewSeeding}))}}
		if !decisionDay {
			options = append([]exploreSegment{{Value: clinchingViewNextMatchday, Label: "Next matchday", Path: relativeURL(r.URL.Path, clinchingPath(page.Season, scope.Entry.Slug, clinchingRoute{}))}}, options...)
		}
		if seeding {
			selected = clinchingViewSeeding
		}
		view.ViewControl = &exploreSegmentGroup{Legend: "Scenarios for", Name: "view", Subject: true, Options: exploreSegments(selected, options...)}
	}
	var seedings scenarioSeedingStore
	var seedingRequest seedingRequest
	if seeding {
		// Refusals and redirects take no render slot.
		var ok bool
		if seedingRequest, ok = a.prepareSeeding(w, r, route, view, data, teamLabels, games); !ok {
			return
		}
	}
	if view.RestOfSeason {
		// Rest-of-season and seeding renders are the heavy ones; see
		// clinchingRenderConcurrency.
		release, ok := a.clinchingRenders.acquire(w, r)
		if !ok {
			return
		}
		defer release()
		loadSeason := store.ScenarioForSnapshot
		if seeding {
			// The seeding view reads one team's seeding clauses, not the batch.
			if s, ok := a.store.(scenarioSeedingStore); ok {
				seedings, loadSeason = s, s.ScenarioRunForSnapshot
			}
		}
		season, found, err := loadSeason(r.Context(), data.FixtureSnapshotID, rules.Version, scenarios.SeasonDefinitionVersion)
		if err != nil {
			a.renderError(w, r, err)
			return
		}
		if !found {
			if seeding {
				a.renderSeeding(w, r, seedingRequest, view, rules, data, cache.ScenarioSnapshot{Run: cache.ScenarioRun{Slate: seasonSlate}}, nil, teamLabels, games)
				return
			}
			view.State = "Recalculation pending."
			a.render(w, r, "clinching", &view)
			return
		}
		snapshot = season
	}
	groupOptions := clinchingGroupOptions{SummaryLimit: maxScenarioSummaryPaths, RestOfSeason: view.RestOfSeason}
	headingTeams := teamNames
	if view.RestOfSeason {
		groupOptions.SummaryLimit = maxSeasonSummaryPaths
		headingTeams = teamLabels
	}
	view.Slate = snapshot.Run.Slate
	view.SlateStartsAtUTC = snapshot.Run.Slate.StartsAtUTC.UTC().Format(time.RFC3339)
	view.SlateLatestUTC = snapshot.Run.Slate.LatestKickoffUTC.UTC().Format(time.RFC3339)
	view.SlateStartDate = snapshot.Run.Slate.StartsAtUTC.In(a.options.Location).Format("Jan 2")
	view.SlateLatestDate = snapshot.Run.Slate.LatestKickoffUTC.In(a.options.Location).Format("Jan 2")
	view.SlateCutoffUTC = snapshot.Run.Slate.CutoffUTC.UTC().Format(time.RFC3339)
	view.SlateCutoff = snapshot.Run.Slate.CutoffUTC.In(a.options.Location).Format("Mon Jan 2, 3:04 PM MST")
	slateIDs := map[string]bool{}
	for _, id := range snapshot.Run.Slate.FixtureIDs {
		slateIDs[id] = true
	}
	slateData := data
	slateData.Games = make([]cache.Game, 0, len(snapshot.Run.Slate.FixtureIDs))
	for _, game := range data.Games {
		if slateIDs[game.ASAID] {
			slateData.Games = append(slateData.Games, game)
		}
	}
	view.SlateGroups = fixtureGroups(slateData, a.options.Location)
	if seeding {
		a.renderSeeding(w, r, seedingRequest, view, rules, data, snapshot, seedings, teamLabels, games)
		return
	}
	teamPaths := newExploreTeamPaths([]cache.HistoricalSeason{{Entry: scope.Entry, Data: data}})
	// Score conditions, and so the archive scan, exist only for the rest of the season.
	var history scenarioHistory
	if view.RestOfSeason {
		history = a.scenarioHistory(r.Context(), page.Season)
		view.HistoryNote = history.Note()
	}
	eliminatedRows := []clinchingRowView{}
	for _, v := range snapshot.Results {
		team := teamViews[v.TeamID]
		achievement := eliminationAchievementPhrase(v.Achievement)
		if v.AlreadyEliminated {
			eliminatedRows = append(eliminatedRows, clinchingRowView{Team: team, Achievement: achievement, AchievementRank: v.TopK, StandingsPosition: standingsPositions[v.TeamID]})
		} else if v.CanBeEliminated {
			row := clinchingRowView{Team: team, Achievement: achievement, AchievementRank: v.TopK, StandingsPosition: standingsPositions[v.TeamID], Groups: clinchingGroupViews(v.EliminationClauses, v.TeamID, teamLabels, headingTeams, games, groupOptions), Necessary: []string{}, Elimination: true}
			if v.BudgetLimited() {
				row.Limitation = "Scenario search was incomplete."
			}
			view.Elimination = append(view.Elimination, row)
		}
	}
	for _, v := range snapshot.Results {
		team := teamViews[v.TeamID]
		achievement := v.Achievement.Phrase()
		noHelp := ""
		noHelpGuaranteed := false
		noHelpPath := clinching.NoHelpPath{}
		if status, ok := qualification[v.TeamID+"\x00"+string(v.Achievement)]; ok {
			noHelpPath = status.NoHelp
			noHelp = noHelpText(status.NoHelp, team.Name, achievement)
			noHelpGuaranteed = status.NoHelp.State == clinching.NoHelpGuaranteed && len(status.NoHelp.FixtureIDs) > 0
		}
		if !v.CanClinch && !noHelpGuaranteed {
			continue
		}
		row := clinchingRowView{Team: team, Achievement: achievement, AchievementRank: v.TopK, StandingsPosition: standingsPositions[v.TeamID], NoHelp: noHelp, Necessary: []string{}, Disciplinary: v.DisciplinaryPossible}
		if v.Rivals != nil {
			row.Groups = rivalGroupViews(v.Result, v.TeamID, teamLabels, headingTeams, games, standingsPositions)
		} else {
			row.Groups = clinchingGroupViews(v.Clauses, v.TeamID, teamLabels, headingTeams, games, groupOptions)
		}
		if view.RestOfSeason {
			slug, _ := teamPaths.slug(v.TeamID)
			groupRoute := func(group, page int) clinchingRoute {
				return clinchingRoute{View: clinchingViewRestOfSeason, Team: slug, Achievement: string(v.Achievement), Group: group, Scenarios: true, Page: page}
			}
			for i := range row.Groups {
				if oversizedGroup(row.Groups[i]) {
					row.Groups[i].OverviewAnchor = fmt.Sprintf("clinching-%s-%s-%d", v.TeamID, v.Achievement, i+1)
					row.Groups[i].ScenariosURL = relativeURL(r.URL.Path, clinchingPath(page.Season, scope.Entry.Slug, groupRoute(i+1, 1)))
				}
			}
			if route.Scenarios && route.Team == slug && route.Achievement == string(v.Achievement) {
				i := route.Group - 1
				if i >= len(row.Groups) || row.Groups[i].ScenariosURL == "" {
					a.notFound(w, r)
					return
				}
				clauses := clausesForGroup(v.Clauses, row.Groups[i], v.TeamID, games)
				cached := scenarios.SeedingResult{Seeds: []scenarios.SeedFinish{{Seed: 1, Clauses: clauses}}}
				cards, ok := seedingAlternatives(cached, 1, v.TeamID, route.Page, teamLabels, games, nil, history)
				if !ok {
					a.notFound(w, r)
					return
				}
				cards.BackURL = relativeURL(r.URL.Path, clinchingPath(page.Season, scope.Entry.Slug, clinchingRoute{View: clinchingViewRestOfSeason})) + "#" + row.Groups[i].OverviewAnchor
				if decisionDay {
					cards.BackURL = relativeURL(r.URL.Path, clinchingPath(page.Season, scope.Entry.Slug, clinchingRoute{})) + "#" + row.Groups[i].OverviewAnchor
				}
				if cards.HasPrevious {
					cards.Previous = scenarioLink{URL: relativeURL(r.URL.Path, clinchingPath(page.Season, scope.Entry.Slug, groupRoute(i+1, route.Page-1)))}
				}
				if cards.HasNext {
					cards.Next = scenarioLink{URL: relativeURL(r.URL.Path, clinchingPath(page.Season, scope.Entry.Slug, groupRoute(i+1, route.Page+1)))}
				}
				details := &clinchingDetailsView{Team: team.Name, Achievement: achievement, Group: row.Groups[i], Cards: cards, Disciplinary: v.DisciplinaryPossible}
				if v.BudgetLimited() {
					details.Limitation = "Scenario search was incomplete; additional scenarios may exist."
				} else if v.Limitation == scenarios.LimitationSeasonMultiwayTie {
					details.Limitation = "Some multiway tiebreak scenarios are not listed."
				}
				view.ClinchingDetails = details
				a.render(w, r, "clinchingAlternatives", &view)
				return
			}
		}
		if noHelpGuaranteed {
			row.NoHelpFixtures = noHelpFixtureText(noHelpPath, v.TeamID, games, teamLabels)
			row.NoHelpFixtureCount = len(noHelpPath.FixtureIDs)
			row.NoHelpFixtureParts = rivalFixtureParts(noHelpPath.FixtureIDs, v.TeamID, teamLabels, games)
		}
		for _, n := range v.Necessary {
			// The team's own results already head every result group.
			if game := games[n.GameID]; game.HomeTeamID == v.TeamID || game.AwayTeamID == v.TeamID {
				continue
			}
			row.Necessary = append(row.Necessary, conditionText(n, teamLabels, games))
			row.NecessaryParts = append(row.NecessaryParts, requirementParts(scenarioRequirement{GameID: n.GameID, Mask: outcomeMask(n.AllowedOutcomes)}, "", teamLabels, games))
		}
		if !v.CanClinch {
			view.NoHelp = append(view.NoHelp, row)
			continue
		}
		if !view.RestOfSeason && noHelpGuaranteed && row.NoHelpFixtures != "" {
			for _, id := range noHelpPath.FixtureIDs {
				if !slateIDs[id] {
					// Keep the season-long path with the other no-help cards,
					// even when this outcome also has a matchday scenario.
					view.NoHelp = append(view.NoHelp, row)
					row.NoHelp, row.NoHelpFixtures, row.NoHelpFixtureParts, row.NoHelpFixtureCount = "", "", nil, 0
					break
				}
			}
		}
		if len(noHelpPath.FixtureIDs) == 1 && repeatsUnconditionalWin(row.Groups, v.TeamID, noHelpPath.FixtureIDs[0], games) {
			// The card already lists this win as its own unconditional row.
			row.NoHelp, row.NoHelpFixtures, row.NoHelpFixtureParts, row.NoHelpFixtureCount = "", "", nil, 0
		}
		if view.RestOfSeason && len(row.Groups) > 0 {
			// These groups already show every no-help path. A single group
			// also states its shared requirements directly.
			row.NoHelp, row.NoHelpFixtures = "", ""
			if len(row.Groups) == 1 {
				row.Necessary = nil
			}
		}
		switch {
		case v.BudgetLimited():
			row.Limitation = "Scenario search was incomplete."
		case v.Limitation == scenarios.LimitationSeasonMultiwayTie && (v.Rivals == nil || v.Rivals.HasWithheld()):
			row.Limitation = "Scenarios where three or more teams finish level on points, goal difference, wins, goals scored, and head-to-head points, and still play each other, are not listed."
		}
		view.Actionable = append(view.Actionable, row)
	}
	for i := range view.Actionable {
		for j := range view.Actionable[i].Groups {
			if view.Actionable[i].Groups[j].ScenariosURL == "" {
				presentScenarioGroups(view.Actionable[i].Groups[j:j+1], teamLabels, games, nil, history)
			}
		}
	}
	sort.Slice(view.Actionable, func(i, j int) bool { return clinchingRowLess(view.Actionable[i], view.Actionable[j]) })
	sort.Slice(view.NoHelp, func(i, j int) bool { return clinchingNoHelpRowLess(view.NoHelp[i], view.NoHelp[j]) })
	sort.Slice(view.Elimination, func(i, j int) bool { return clinchingRowLess(view.Elimination[i], view.Elimination[j]) })
	view.Eliminated = groupClinchingStatusRows(eliminatedRows)
	view.NoHelpTeams = groupClinchingRowsByTeam(view.NoHelp)
	view.ActionableTeams = groupClinchingRowsByTeam(view.Actionable)
	view.EliminationTeams = groupClinchingRowsByTeam(view.Elimination)
	if route.Scenarios {
		// No team, outcome or group matched the path.
		a.notFound(w, r)
		return
	}
	a.render(w, r, "clinching", &view)
}

// The clinching page's views; rest of season and seeding name their paths.
const (
	clinchingViewNextMatchday = "next-matchday"
	clinchingViewRestOfSeason = "rest-of-season"
	clinchingViewSeeding      = "seeding"
)

// scenarioScheduledGames converts cached games for slate definition. A game
// with an unreadable kickoff leaves the rest-of-season view unavailable.
func scenarioScheduledGames(games []cache.Game) []scenarios.ScheduledGame {
	scheduled := make([]scenarios.ScheduledGame, 0, len(games))
	for _, g := range games {
		kickoff, err := fixtures.ParseKickoff(g.KickoffUTC)
		if err != nil {
			return nil
		}
		game := scenarios.ScheduledGame{ID: g.ASAID, Status: g.Status, HomeTeamID: g.HomeTeamID, AwayTeamID: g.AwayTeamID, KickoffUTC: kickoff}
		if g.Matchday.Valid {
			matchday := int(g.Matchday.Int64)
			game.Matchday = &matchday
		}
		scheduled = append(scheduled, game)
	}
	return scheduled
}

func clinchingRowLess(left, right clinchingRowView) bool {
	if left.AchievementRank != right.AchievementRank {
		return left.AchievementRank < right.AchievementRank
	}
	if left.StandingsPosition != right.StandingsPosition {
		if left.StandingsPosition == 0 {
			return false
		}
		if right.StandingsPosition == 0 {
			return true
		}
		return left.StandingsPosition < right.StandingsPosition
	}
	if left.Team.Name != right.Team.Name {
		return left.Team.Name < right.Team.Name
	}
	return left.Achievement < right.Achievement
}

func clinchingNoHelpRowLess(left, right clinchingRowView) bool {
	if left.NoHelpFixtureCount != right.NoHelpFixtureCount {
		return left.NoHelpFixtureCount < right.NoHelpFixtureCount
	}
	return clinchingRowLess(left, right)
}

func groupClinchingStatusRows(rows []clinchingRowView) []clinchingStatusGroupView {
	sort.Slice(rows, func(i, j int) bool { return clinchingRowLess(rows[i], rows[j]) })
	groups := []clinchingStatusGroupView{}
	byAchievement := map[string]int{}
	teamsByGroup := []map[string]bool{}
	for index, row := range rows {
		groupIndex, ok := byAchievement[row.Achievement]
		if !ok {
			groupIndex = len(groups)
			byAchievement[row.Achievement] = groupIndex
			groups = append(groups, clinchingStatusGroupView{Achievement: row.Achievement, Teams: []teamNameView{}})
			teamsByGroup = append(teamsByGroup, map[string]bool{})
		}
		teamKey := row.Team.ID
		if teamKey == "" {
			teamKey = fmt.Sprintf("\x00%d", index)
		}
		if !teamsByGroup[groupIndex][teamKey] {
			teamsByGroup[groupIndex][teamKey] = true
			groups[groupIndex].Teams = append(groups[groupIndex].Teams, row.Team)
		}
	}
	return groups
}

// highestClinchedRows keeps each team's highest clinched outcome, the one
// with the fewest qualifying places, since it implies every lower one.
func highestClinchedRows(rows []clinchingRowView) []clinchingRowView {
	best := map[string]int{}
	for index, row := range rows {
		if current, ok := best[row.Team.ID]; !ok || row.AchievementRank < rows[current].AchievementRank {
			best[row.Team.ID] = index
		}
	}
	kept := make([]clinchingRowView, 0, len(best))
	for index, row := range rows {
		if best[row.Team.ID] == index {
			kept = append(kept, row)
		}
	}
	return kept
}

// groupClinchingRowsByTeam keeps rows in order and gathers each team's rows
// under its first appearance.
func groupClinchingRowsByTeam(rows []clinchingRowView) []clinchingTeamView {
	groups := []clinchingTeamView{}
	byTeam := map[string]int{}
	for _, row := range rows {
		index, ok := byTeam[row.Team.ID]
		if !ok {
			byTeam[row.Team.ID] = len(groups)
			groups = append(groups, clinchingTeamView{Team: row.Team, Paths: []clinchingRowView{}})
			index = len(groups) - 1
		}
		groups[index].Paths = append(groups[index].Paths, row)
	}
	return groups
}

type application struct {
	store   Store
	options Options
	// mount is the path a reverse proxy forwards unchanged; see withBasePath.
	mount     string
	pages     *template.Template
	forecasts *forecastExecutor
	// historyCache holds the archive summary behind historical score comparisons.
	historyCache scenarioHistoryCache
	// exploreCache holds everything Explore derives from the archive alone.
	exploreCache exploreSnapshotCache
	// clinchingRenders bounds concurrent rest-of-season and seeding renders.
	clinchingRenders *renderLimiter
	// exploreRenders bounds concurrent Explore page and payload renders.
	exploreRenders *renderLimiter
	// scenarioCalculations bounds the forecast calculations scenario
	// endpoint requests run at once; see withScenarioGate.
	scenarioCalculations chan struct{}
	// revisionMemo shares one revision read among a second's requests.
	revisionMemo revisionMemo
	// statusMemo shares one /cache/status response among a second's requests.
	statusMemo statusMemo
	// seasonMemo keeps each stage's season data until the page revision moves.
	seasonMemo seasonMemo
	// rendered keeps rendered pages per data revision; see page_cache.go.
	rendered *renderedPages
}

func defaultOptions(options Options) Options {
	if options.CurrentSeason == "" {
		options.CurrentSeason = defaultSeason
	}
	if options.Stage == "" {
		options.Stage = defaultStage
	}
	if !hasRules(options.Rules) {
		if rules, ok := competition.ForSeason(options.CurrentSeason, options.Stage); ok {
			options.Rules = rules
		}
	}
	if hasRules(options.Rules) {
		if err := options.Rules.Validate(); err != nil {
			panic(fmt.Sprintf("invalid application rules: %v", err))
		}
	}
	if options.ForecastIterations <= 0 {
		options.ForecastIterations = defaultForecastIterations
	}
	if options.ForecastConcurrency <= 0 {
		options.ForecastConcurrency = defaultForecastConcurrency
	}
	if options.ForecastTimeout <= 0 {
		options.ForecastTimeout = defaultForecastTimeout
	}
	if options.ExploreConcurrency <= 0 {
		options.ExploreConcurrency = defaultExploreConcurrency
	}
	if options.MaxInFlight <= 0 {
		options.MaxInFlight = defaultMaxInFlight
	}
	if options.RequestTimeout <= 0 {
		options.RequestTimeout = defaultRequestTimeout
	}
	if options.renderWait <= 0 {
		options.renderWait = defaultRenderWait
	}
	if options.Location == nil {
		options.Location = time.Local
	}
	return options
}

// rulesForSeason returns an isolated copy of the rules for an HTTP request.
// The configured catalog scope keeps its explicit Options value for
// compatibility. Uncataloged scopes deliberately have no presentation rules.
func (a *application) rulesForSeason(season string, stages ...string) (competition.Rules, bool) {
	stage := a.options.Stage
	if len(stages) != 0 {
		stage = stages[0]
	}
	entry, ok := competition.Lookup(season, stage)
	if !ok || entry.Rules == nil {
		return competition.Rules{}, false
	}
	if season == a.options.CurrentSeason && stage == a.options.Stage && hasRules(a.options.Rules) {
		return a.options.Rules.Copy(), true
	}
	return entry.Rules.Copy(), true
}

func hasRules(rules competition.Rules) bool {
	return rules.Season != "" || rules.Stage != "" || rules.Version != "" || rules.ExpectedTeams != 0 || rules.GamesPerTeam != 0 || len(rules.Achievements) != 0
}

type requestCompetition struct {
	Season    string
	Stage     string
	Entry     competition.Entry
	Cataloged bool
	Valid     bool
}

func (a *application) requestScope(r *http.Request) requestCompetition {
	season := r.PathValue("season")
	if season == "" {
		season = a.options.CurrentSeason
	}
	slug := r.PathValue("stage")
	if slug == "" {
		if entry, ok := competition.PrimaryEntry(season); ok {
			return requestCompetition{Season: season, Stage: entry.Stage, Entry: entry, Cataloged: true, Valid: true}
		}
		return requestCompetition{Season: season, Stage: defaultStage, Entry: competition.Entry{Season: season, Stage: defaultStage, Slug: "regular-season"}, Valid: true}
	}
	entry, cataloged := competition.LookupSlug(season, slug)
	if cataloged {
		return requestCompetition{Season: season, Stage: entry.Stage, Entry: entry, Cataloged: true, Valid: true}
	}
	if len(competition.PublicEntriesForSeason(season)) != 0 {
		return requestCompetition{Season: season, Valid: false}
	}
	if slug == "regular-season" {
		return requestCompetition{Season: season, Stage: defaultStage, Entry: competition.Entry{Season: season, Stage: defaultStage, Slug: "regular-season"}, Valid: true}
	}
	return requestCompetition{Season: season, Valid: false}
}

func (s requestCompetition) supports(capability competition.Capability) bool {
	return s.Cataloged && s.Entry.Supports(capability)
}

func (s requestCompetition) fixturesAvailable() bool {
	return !s.Cataloged || s.supports(competition.CapabilityFixtures)
}

func (s requestCompetition) xgAvailable() bool {
	return !s.Cataloged || s.supports(competition.CapabilityXG)
}

func (s requestCompetition) standingsAvailable() bool {
	return s.supports(competition.CapabilityStandings)
}

func (s requestCompetition) scheduleDifficultyAvailable() bool {
	return s.supports(competition.CapabilityScheduleDifficulty)
}

func (s requestCompetition) forecastCapabilityAvailable() bool {
	return s.supports(competition.CapabilityForecast)
}

func (s requestCompetition) qualificationAvailable() bool {
	return s.supports(competition.CapabilityQualification)
}

func (s requestCompetition) scenariosAvailable() bool {
	return s.supports(competition.CapabilityScenarios)
}

func (s requestCompetition) forecastAvailable(rules competition.Rules, verified bool) bool {
	return s.forecastCapabilityAvailable() && verified && hasPlayoffAchievement(rules)
}

// forecastServed reports whether a stage serves Forecast lab, by the same
// rule the forecast handlers apply: Playoffs inherit the Regular Season's
// gate. It reads no cache, so a Playoffs stage whose season hasn't finished
// still counts; the season picker only offers Playoffs once its seeds are
// certified.
func (a *application) forecastServed(entry competition.Entry) bool {
	regular := entry
	if entry.Stage == "Playoffs" {
		var ok bool
		if regular, ok = competition.Lookup(entry.Season, "Regular Season"); !ok {
			return false
		}
	}
	rules, verified := a.rulesForSeason(regular.Season, regular.Stage)
	return requestCompetition{Season: regular.Season, Stage: regular.Stage, Entry: regular, Cataloged: true}.forecastAvailable(rules, verified)
}

func (s requestCompetition) clinchingAvailable(rules competition.Rules, verified bool) bool {
	return s.qualificationAvailable() && s.scenariosAvailable() && verified && hasRules(rules)
}

func hasPlayoffAchievement(rules competition.Rules) bool {
	for _, achievement := range rules.Achievements {
		if achievement.ID == competition.AchievementPlayoffs {
			return true
		}
	}
	return false
}

func playoffPlaces(rules competition.Rules) int {
	for _, achievement := range rules.Achievements {
		if achievement.ID == competition.AchievementPlayoffs {
			return achievement.TopK
		}
	}
	panic("competition rules have no playoff achievement")
}

func freshnessValues(finishedAt time.Time, location *time.Location) (string, string) {
	return finishedAt.UTC().Format(time.RFC3339), finishedAt.In(location).Format("Jan 2, 2006 at 3:04 PM MST")
}

func (a *application) root(w http.ResponseWriter, r *http.Request) {
	if r.URL.Path != "/" {
		a.notFound(w, r)
		return
	}
	a.redirectToCurrentSeason(w, r)
}

// seasons keeps the retired season archive's URL working: like the root, it
// sends visitors to the current season.
func (a *application) seasons(w http.ResponseWriter, r *http.Request) {
	a.redirectToCurrentSeason(w, r)
}

// redirectToCurrentSeason sends a request for "/" or "/seasons" to the current
// season's primary stage, switching to Playoffs after safe regular-season
// completion. Both paths resolve the relative target from the site root. When
// the seeds can't be read it falls back to the regular season, marked
// degraded.
func (a *application) redirectToCurrentSeason(w http.ResponseWriter, r *http.Request) {
	entry, ok := competition.PrimaryEntry(a.options.CurrentSeason)
	if !ok {
		redirectRelative(w, "seasons/"+url.PathEscape(a.options.CurrentSeason)+"/regular-season", http.StatusSeeOther)
		return
	}
	if entry.Stage == "Regular Season" {
		if playoffs, exists := competition.Lookup(entry.Season, "Playoffs"); exists && playoffBracketEntry(playoffs) {
			seeds, err := a.finalPlayoffSeeds(r.Context(), entry.Season)
			switch {
			case err != nil:
				// loadSeasonData records the failure. The regular season
				// may be the wrong target right after the sync that
				// certifies the seeds, and that sync's purge has already
				// happened, so the edge keeps this answer only briefly.
				markDegraded(r.Context())
			case seeds.Certified:
				entry = playoffs
			}
		}
	}
	redirectRelative(w, "seasons/"+url.PathEscape(a.options.CurrentSeason)+"/"+entry.Slug, http.StatusSeeOther)
}

// competitionStageVisible keeps a future knockout stage out of the archive
// until the local cache contains an actual matchup. A bare fixture row whose
// participants are still TBD is not enough to publish a bracket. A nil
// readiness map is the compatibility fallback for Store implementations that
// do not expose persisted readiness.
func competitionStageVisible(entry competition.Entry, readinessByScope map[string]cache.SeasonReadinessSnapshot) bool {
	if entry.Kind != competition.StageKindKnockout || readinessByScope == nil {
		return true
	}
	readiness := readinessByScope[entry.Season+"\x00"+entry.Stage]
	return readiness.ObservedGames > 0 && readiness.ObservedTeams >= 2
}

// competitionSelectors builds the season and stage switchers. regular is the
// selected season's regular-season data when the caller has already loaded it;
// nil reads it from the cache only when a playoff handoff could apply.
func (a *application) competitionSelectors(ctx context.Context, from, season, selectedStage, selectedSeason, selectedSlug, suffix string, suffixServed func(competition.Entry) bool, regular *cache.SeasonData) ([]seasonSelectorItem, []seasonSelectorItem, error) {
	entries := competition.PublicEntriesForSeason(season)
	store, ok := a.store.(interface {
		SeasonReadinesses(context.Context) ([]cache.SeasonReadinessSnapshot, error)
	})
	if !ok {
		return seasonStageSelectorWhen(from, selectedSeason, selectedSlug, suffix, func(competition.Entry) bool { return true }, suffixServed), stageSelectorForEntries(from, season, selectedStage, entries), nil
	}
	readinesses, err := store.SeasonReadinesses(ctx)
	if err != nil {
		return nil, nil, fmt.Errorf("load competition readiness: %w", err)
	}
	readinessByScope := make(map[string]cache.SeasonReadinessSnapshot, len(readinesses))
	for _, readiness := range readinesses {
		readinessByScope[readiness.Scope.Season+"\x00"+readiness.Scope.Stage] = readiness
	}
	seedsCertified := map[string]bool{}
	for _, entry := range competition.PublicEntries() {
		if !playoffBracketEntry(entry) || competitionStageVisible(entry, readinessByScope) {
			continue
		}
		readiness := readinessByScope[entry.Season+"\x00Regular Season"]
		if entry.Season != season && readiness.Completeness != cache.InventoryCompletenessComplete {
			continue
		}
		if entry.Season == season && regular != nil {
			seedsCertified[entry.Season] = playoffSeedsFrom(season, *regular).Certified
			continue
		}
		seeds, seedErr := a.finalPlayoffSeeds(ctx, entry.Season)
		if seedErr != nil {
			return nil, nil, seedErr
		}
		seedsCertified[entry.Season] = seeds.Certified
	}
	stageVisible := func(entry competition.Entry) bool {
		return competitionStageVisible(entry, readinessByScope) || (playoffBracketEntry(entry) && seedsCertified[entry.Season])
	}
	visible := make([]competition.Entry, 0, len(entries))
	for _, entry := range entries {
		if stageVisible(entry) {
			visible = append(visible, entry)
		}
	}
	return seasonStageSelectorWhen(from, selectedSeason, selectedSlug, suffix, stageVisible, suffixServed), stageSelectorForEntries(from, season, selectedStage, visible), nil
}

func (a *application) season(w http.ResponseWriter, r *http.Request) {
	scope := a.requestScope(r)
	if !scope.Valid {
		a.notFound(w, r)
		return
	}
	page, err := a.loadSeasonPage(r)
	if err != nil {
		a.renderError(w, r, err)
		return
	}
	if !page.MainPageMatches && scope.Entry.Supports(competition.CapabilityBracket) && scope.Entry.BracketFormat != nil {
		data, dataErr := a.loadSeasonData(r.Context(), scope.Season, scope.Stage)
		if dataErr != nil {
			a.renderError(w, r, dataErr)
			return
		}
		regular, _ := competition.Lookup(scope.Season, "Regular Season")
		// Retain populated historical brackets, including observed reseeding
		// and playoff evidence for tied historical ranks.
		if scope.Stage == "Playoffs" && (seedsDrivePlayoffBracket(regular) || !knockoutMatchupAvailable(data.Games)) {
			seeds, seedErr := a.finalPlayoffSeeds(r.Context(), scope.Season)
			if seedErr != nil {
				a.renderError(w, r, seedErr)
				return
			}
			if seeds.Certified {
				page.FormatNotice = ""
				result := seededBracketPageFor(page, *scope.Entry.BracketFormat, data, seeds, relativeURL(r.URL.Path, stageURL(scope.Season, regular.Slug)))
				result.PublicationNotice = playoffWaitingNotice(data, result.State == bracket.StateReady)
				result.RefreshFailed, err = a.playoffRefreshWarning(r.Context(), scope.Season)
				if err != nil {
					a.renderError(w, r, err)
					return
				}
				result.applyOutlooks(a.playoffOutlooks(r.Context(), scope.Season, data))
				result.applyMatchPaths()
				result.Title, result.Description = bracketMeta(scope)
				a.render(w, r, "bracket", &result)
				return
			}
		}
		if knockoutMatchupAvailable(data.Games) {
			result := bracketPageFor(page, *scope.Entry.BracketFormat, data)
			if scope.Stage == "Playoffs" {
				seeds, seedErr := a.finalPlayoffSeeds(r.Context(), scope.Season)
				if seedErr != nil {
					a.renderError(w, r, seedErr)
					return
				}
				result.applySeeds(seeds.Seeds)
				result.applyOutlooks(a.playoffOutlooks(r.Context(), scope.Season, data))
			}
			result.applyMatchPaths()
			result.Title, result.Description = bracketMeta(scope)
			a.render(w, r, "bracket", &result)
			return
		}
	}
	if scope.Entry.Kind != competition.StageKindLeagueTable {
		page.Title, page.Description = fixturesMeta(scope, page)
		a.render(w, r, "fixtures", &page)
		return
	}
	page.Title, page.Description = standingsMeta(scope, page)
	a.render(w, r, "season", &page)
}

func (a *application) fixtures(w http.ResponseWriter, r *http.Request) {
	scope := a.requestScope(r)
	if !scope.Valid {
		a.notFound(w, r)
		return
	}
	if !scope.fixturesAvailable() {
		a.renderUnavailableFeature(w, r, scope, "Matches")
		return
	}
	var outlooks func(cache.SeasonData) map[string]fixtureOutlookView
	if scope.forecastCapabilityAvailable() {
		outlooks = fixtureOutlooks
	} else if scope.Stage == "Playoffs" {
		outlooks = func(data cache.SeasonData) map[string]fixtureOutlookView {
			return a.playoffOutlooks(r.Context(), scope.Season, data)
		}
	}
	page, err := a.loadSeasonPageFor(r, outlooks)
	if err != nil {
		a.renderError(w, r, err)
		return
	}
	if page.MainPageMatches {
		redirectRelative(w, relativeURL(r.URL.Path, stageURL(scope.Season, scope.Entry.Slug)), http.StatusSeeOther)
		return
	}
	page.Title, page.Description = fixturesMeta(scope, page)
	a.render(w, r, "fixtures", &page)
}

func (a *application) scheduleDifficulty(w http.ResponseWriter, r *http.Request) {
	scope := a.requestScope(r)
	if !scope.Valid {
		a.notFound(w, r)
		return
	}
	if a.redirectDecidedStage(w, r, scope, toolScheduleDifficulty) {
		return
	}
	if !scope.scheduleDifficultyAvailable() {
		a.renderUnavailableFeature(w, r, scope, "Schedule difficulty")
		return
	}
	page, err := a.loadSeasonPage(r)
	if err != nil {
		a.renderError(w, r, err)
		return
	}
	if page.Phase == seasonPhaseComplete {
		a.renderUnavailableFeatureWithNavigation(w, r, scope, "Schedule difficulty", page.Navigation)
		return
	}
	page.Title, page.Description = scheduleDifficultyMeta(scope)
	a.render(w, r, "schedule-difficulty", &page)
}

// modelEvaluation is the model evaluation page. Its evidence is checked in and
// covers past seasons, so it belongs to no season and changes only with a
// deploy. Every page's footer links to it.
func (a *application) modelEvaluation(w http.ResponseWriter, r *http.Request) {
	view, err := modelEvaluationBase()
	if err != nil {
		a.renderError(w, r, err)
		return
	}
	a.cachePolicy().setHeaders(w.Header(), pageDeployment)
	view.seasonPage = seasonPage{
		HomePath:       relativeURL(r.URL.Path, "/"),
		StylesheetPath: staticURL(r.URL.Path, "site.css"),
		ScriptPath:     staticURL(r.URL.Path, "standings.js"),
		CatalogPage:    true,
		Navigation: []navigationItem{
			{Label: "Standings", Path: relativeURL(r.URL.Path, "/")},
			{Label: "Explore", Path: relativeURL(r.URL.Path, "/explore")},
		},
	}
	view.Title, view.Description = modelEvaluationMeta()
	view.ChartLibraryPath = staticURL(r.URL.Path, "vendor/chart.js-4.5.1/chart.umd.min.js")
	view.EvaluationScriptPath = staticURL(r.URL.Path, "model-evaluation.js")
	a.render(w, r, "model-evaluation", &view)
}

// stageModelEvaluation redirects a stage's former model evaluation URL to the
// one page, for any stage that has a page.
func (a *application) stageModelEvaluation(w http.ResponseWriter, r *http.Request) {
	if scope := a.requestScope(r); !scope.Valid || !scope.Cataloged {
		a.notFound(w, r)
		return
	}
	redirectRelative(w, relativeURL(r.URL.Path, modelEvaluationPath), http.StatusPermanentRedirect)
}

// modelEvaluationBase is the page built from the checked-in evaluation report,
// which only a new build changes, so it is parsed and turned into chart data
// once. Each request gets its own copy of the page to fill in; the slices and
// chart payload it holds are never written to.
var modelEvaluationBase = sync.OnceValues(func() (modelEvaluationPage, error) {
	var report backtest.Report
	if err := json.Unmarshal(evaluationdata.ModelEvaluationV1, &report); err != nil {
		return modelEvaluationPage{}, fmt.Errorf("read model evaluation evidence: %w", err)
	}
	return evaluationView(report)
})

// errUncatalogedSeasonNotFound marks a request for a season outside the
// catalog with no cached games: nothing exists to show, so the page is a 404
// rather than a server error.
var errUncatalogedSeasonNotFound = errors.New("season not found")

func (a *application) loadSeasonPage(r *http.Request) (seasonPage, error) {
	return a.loadSeasonPageFor(r, nil)
}

// mainPageRendersMatches mirrors the main-page dispatch, including brackets
// available from certified seeds before ASA publishes any concrete matchup.
func mainPageRendersMatches(scope requestCompetition, games []cache.Game, certifiedSeeds bool) bool {
	if scope.Entry.Kind == competition.StageKindLeagueTable {
		return false
	}
	if scope.supports(competition.CapabilityBracket) && scope.Entry.BracketFormat != nil {
		if knockoutMatchupAvailable(games) || (scope.Stage == "Playoffs" && certifiedSeeds) {
			return false
		}
	}
	return true
}

// stagePresentation is how a stage's pages present it, which decides the
// pages its navigation links to. It also returns the season's regular-season
// data, which the playoffs read for seeds; for other stages that is data.
func (a *application) stagePresentation(ctx context.Context, scope requestCompetition, data cache.SeasonData) (seasonPresentation, cache.SeasonData, error) {
	certified := false
	if scope.Stage == "Playoffs" && !knockoutMatchupAvailable(data.Games) {
		seeds, err := a.finalPlayoffSeeds(ctx, scope.Season)
		if err != nil {
			return seasonPresentation{}, cache.SeasonData{}, err
		}
		certified = seeds.Certified
	}
	presentation := competitionPresentation(scope, data)
	presentation.Historical = historicalCatalogScope(scope)
	presentation.MainPageMatches = mainPageRendersMatches(scope, data.Games, certified)
	regularData := data
	if scope.Stage == "Playoffs" {
		var err error
		regularData, err = a.loadSeasonData(ctx, scope.Season, "Regular Season")
		if err != nil {
			return seasonPresentation{}, cache.SeasonData{}, err
		}
	}
	if scope.Stage == "Regular Season" || scope.Stage == "Playoffs" {
		regularRules, verified := a.rulesForSeason(scope.Season, "Regular Season")
		presentation.PlayoffsForecast = playoffsForecastAvailable(scope.Season, regularData, regularRules, verified)
	}
	return presentation, regularData, nil
}

func (a *application) loadSeasonPageFor(r *http.Request, outlooksFor func(cache.SeasonData) map[string]fixtureOutlookView) (page seasonPage, err error) {
	if a.store == nil {
		return seasonPage{}, fmt.Errorf("season cache unavailable")
	}
	scope := a.requestScope(r)
	season := scope.Season
	if !scope.Valid {
		return seasonPage{}, fmt.Errorf("unknown competition stage")
	}
	rules, rulesVerified := a.rulesForSeason(season, scope.Stage)
	data, err := a.loadSeasonData(r.Context(), season, scope.Stage)
	if err != nil {
		return seasonPage{}, fmt.Errorf("load %s season: %w", season, err)
	}
	defer func() {
		if err != nil {
			return
		}
		var presentation seasonPresentation
		var regularData cache.SeasonData
		presentation, regularData, err = a.stagePresentation(r.Context(), scope, data)
		if err != nil {
			return
		}
		if scope.Stage == "Playoffs" {
			page.applySeeds(playoffSeedsFrom(scope.Season, regularData).Seeds)
		}
		if scope.Stage == "Regular Season" && presentation.PlayoffsForecast {
			page.HasForecast = false
		}
		page.MainPageMatches = presentation.MainPageMatches
		page.ResultsDueSince = resultsDueSince(data.Games, time.Now())
		page.Navigation = seasonNavigationForPresentation(r.URL.Path, scope, r.URL.Path, rules, rulesVerified, presentation)
	}()
	if len(data.Games) == 0 || (scope.Entry.Kind == competition.StageKindKnockout && !knockoutMatchupAvailable(data.Games)) {
		if historicalCatalogScope(scope) {
			return a.historicalLoadPage(r, scope)
		}
		if scope.Cataloged && scope.Entry.Kind != competition.StageKindLeagueTable {
			return a.factualLoadPage(r, scope)
		}
		if !scope.Cataloged {
			return seasonPage{}, fmt.Errorf("no cached games found for %s %s: %w", season, scope.Stage, errUncatalogedSeasonNotFound)
		}
		return seasonPage{}, telemetry.ClassifyError(fmt.Errorf("no cached games found for %s %s", season, scope.Stage), telemetry.ErrorTypeInvalidData)
	}
	presentation := competitionPresentation(scope, data)
	presentation.Historical = historicalCatalogScope(scope)

	var standingsView []tableRowView
	var totalTable []standings.TableRow
	var scheduleView strengthView
	completedMatches, xgAvailable := 0, 0
	domainGames := standingsGames(data.Games)
	showScheduleDifficulty := scope.scheduleDifficultyAvailable() && phaseSupportsRemainingFeatures(presentation.Phase)
	if showScheduleDifficulty {
		venue := forecastVenueSample(data)
		scheduleStrength, scheduleErr := strength.CalculateWithVenueSampleAndScheduleLoad(data.Teams, domainGames, strength.VenueSample{Matches: venue.Matches, HomePoints: venue.HomePoints, AwayPoints: venue.AwayPoints})
		if scheduleErr != nil {
			return seasonPage{}, fmt.Errorf("calculate schedule difficulty: %w", scheduleErr)
		}
		scheduleView = strengthViewFrom(scheduleStrength)
	}
	featureSuffix, _ := seasonFeatureSuffix(r.URL.Path, scope.Entry.Slug)
	showStandings := scope.standingsAvailable() && presentation.Phase != seasonPhaseUpcoming
	adjustmentsUnavailable := false
	if showStandings {
		// Fixtures display cached match facts. Their xG completeness warning
		// needs raw team records, but not validated official standings.
		// Partial cached data can fail official reconciliation; the page then
		// shows the raw table with a note instead of failing to render.
		calculateTable := func(order standings.Order) []standings.TableRow {
			raw := func() []standings.TableRow {
				return standings.Calculate(data.Teams, domainGames, standings.RulesForSeason(season, order))
			}
			if featureSuffix == "/fixtures" {
				return raw()
			}
			table, err := competition.OfficialStandings(season, data.Teams, domainGames, order)
			if err != nil {
				adjustmentsUnavailable = true
				return raw()
			}
			return table
		}
		actualTable := calculateTable(standings.OrderOfficialPerGame)
		totalTable = calculateTable(standings.OrderOfficialTotal)
		playoffLine := scope.Entry.PlayoffPlaces
		standingsView = tableViews(actualTable, playoffLine)
		if showScheduleDifficulty {
			standingsView = addScheduleIndicators(standingsView, scheduleView)
		}
		if scope.xgAvailable() {
			standingsView, xgAvailable, completedMatches = addXGValues(standingsView, data)
		}
	}
	var outlooks map[string]fixtureOutlookView
	if outlooksFor != nil && phaseSupportsRemainingFeatures(presentation.Phase) {
		outlooks = outlooksFor(data)
	}
	resultFixtureGroups, upcomingFixtureGroups := fixtureGroupsByStatusWithOutlooksFor(data, a.options.Location, outlooks, scope.xgAvailable())
	matchPrefix := matchPathPrefix(r.URL.Path, scope)
	for _, groups := range [][]fixtureGroupView{resultFixtureGroups, upcomingFixtureGroups} {
		for gi := range groups {
			for i := range groups[gi].Games {
				groups[gi].Games[i].MatchPath = matchPath(matchPrefix, groups[gi].Games[i].ID)
			}
		}
	}
	hasResults := len(resultFixtureGroups) > 0
	hasUpcoming := len(upcomingFixtureGroups) > 0
	presentation.HasUpcoming = hasUpcoming
	retrospective := presentation.Phase == seasonPhaseComplete || (presentation.Historical && !hasUpcoming)
	if retrospective && showStandings && rulesVerified {
		standingsView = addResultBadges(standingsView, totalTable, rules)
	}
	// Captions name the season and how current the table is, so a cropped
	// screenshot keeps its context. The template adds the per-game or totals
	// mode, which the page script updates when the reader switches it.
	seasonLabel := scope.Entry.Label
	if seasonLabel == "" {
		seasonLabel = strings.TrimSpace(season + " " + scope.Stage)
	}
	standingsCaption := seasonLabel
	standingsXGCaption := seasonLabel + " xG, ordered by xPoints"
	standingsCaptionSuffix := ""
	standingsMode := "per-game"
	if presentation.Phase == seasonPhaseComplete {
		standingsMode = "total"
		if presentation.FinalStandingsSafe {
			standingsCaption = seasonLabel + " final standings"
			standingsXGCaption = seasonLabel + " final xG standings, ordered by xPoints"
		} else {
			standingsCaption = seasonLabel + " standings"
			standingsXGCaption = seasonLabel + " xG standings, ordered by xPoints"
		}
	} else if presentation.Historical && !hasUpcoming {
		standingsMode = "total"
		standingsCaption = seasonLabel + " standings"
		standingsXGCaption = seasonLabel + " xG standings, ordered by xPoints"
	} else if through, ok := latestCompletedMatchDate(data.Games, a.options.Location); ok {
		standingsCaptionSuffix = "through\u00a0" + through
	}
	if standingsMode == "total" {
		positions := map[string]int{}
		for i, row := range totalTable {
			positions[row.Team.ID] = i
		}
		sort.SliceStable(standingsView, func(i, j int) bool { return positions[standingsView[i].TeamID] < positions[standingsView[j].TeamID] })
	}
	fixturesHeading := "Matches"
	if presentation.Phase == seasonPhaseUpcoming {
		fixturesHeading = "Schedule"
	} else if presentation.Phase == seasonPhaseComplete || (presentation.Historical && !hasUpcoming) {
		fixturesHeading = "Results"
	}
	var loadedRegular *cache.SeasonData
	if scope.Stage == "Regular Season" {
		loadedRegular = &data
	}
	seasonChoices, stageChoices, err := a.competitionSelectors(r.Context(), r.URL.Path, season, scope.Stage, season, scope.Entry.Slug, featureSuffix, nil, loadedRegular)
	if err != nil {
		return seasonPage{}, err
	}
	page = seasonPage{
		Title:                  stagePageTitle(scope),
		Season:                 season,
		Stage:                  scope.Stage,
		HomePath:               relativeURL(r.URL.Path, "/"),
		StylesheetPath:         staticURL(r.URL.Path, "site.css"),
		ScriptPath:             staticURL(r.URL.Path, "standings.js"),
		HasStandings:           showStandings,
		HasFixtures:            scope.fixturesAvailable(),
		HasXG:                  scope.xgAvailable(),
		HasScheduleDifficulty:  showScheduleDifficulty,
		HasForecast:            scope.forecastAvailable(rules, rulesVerified) && phaseSupportsRemainingFeatures(presentation.Phase),
		HasResults:             hasResults,
		HasUpcomingFixtures:    hasUpcoming,
		ShowFixtureViewToggle:  hasResults && hasUpcoming,
		ShowUpcomingSeason:     presentation.Phase == seasonPhaseUpcoming,
		FixturesHeading:        fixturesHeading,
		StandingsCaption:       standingsCaption,
		StandingsXGCaption:     standingsXGCaption,
		StandingsCaptionSuffix: standingsCaptionSuffix,
		StandingsMode:          standingsMode,
		StandingsNote:          officialStandingsNote(season, adjustmentsUnavailable),
		StandingsSeeding:       retrospective,
		Phase:                  presentation.Phase,
		Standings:              addTotalPositions(standingsView, totalTable, scope.Entry.PlayoffPlaces),
		Strength:               scheduleView,
		ResultFixtureGroups:    resultFixtureGroups,
		UpcomingFixtureGroups:  upcomingFixtureGroups,
		FixtureTeams:           fixtureTeams(data.Teams),
		ForecastPath:           relativeURL(r.URL.Path, stageURL(season, scope.Entry.Slug)+"/forecast"),
		ClinchingPath:          relativeURL(r.URL.Path, stageURL(season, scope.Entry.Slug)+"/clinching"),
		CurrentPath:            relativeURL(r.URL.Path, stageURL(season, scope.Entry.Slug)),
		SeasonSelector:         seasonChoices,
		StageSelector:          stageChoices,
		SeasonPath:             relativeURL(r.URL.Path, stageURL(season, scope.Entry.Slug)),
		FixturesPath:           relativeURL(r.URL.Path, stageURL(season, scope.Entry.Slug)+"/fixtures"),
		ScheduleDifficultyPath: relativeURL(r.URL.Path, stageURL(season, scope.Entry.Slug)+"/schedule-difficulty"),
		HasFixtureOutlooks:     !retrospective && len(outlooks) > 0,
		MatchPathPrefix:        matchPrefix,
	}
	if scope.Stage == "Regular Season" && finalStandingsSafe(presentation) {
		if playoffs, ok := competition.Lookup(season, "Playoffs"); ok && playoffs.Public && playoffBracketEntry(playoffs) {
			page.PlayoffsPath = relativeURL(r.URL.Path, stageURL(season, playoffs.Slug))
		}
	}
	if scope.xgAvailable() && completedMatches > 0 && xgAvailable < completedMatches {
		page.XGWarning = fmt.Sprintf("xG is unavailable for %d of %d completed matches, so the xG columns are incomplete.", completedMatches-xgAvailable, completedMatches)
	}
	page.Navigation = seasonNavigationForPresentation(r.URL.Path, scope, r.URL.Path, rules, rulesVerified, presentation)
	for _, game := range data.Games {
		if game.Status == remainingStatus {
			page.Remaining++
		}
	}
	if data.LastSuccess != nil {
		page.Freshness, page.FreshnessFallback = freshnessValues(data.LastSuccess.FinishedAt, a.options.Location)
	}
	if showScheduleDifficulty {
		page.ScheduleNote = scheduleDifficultyNote(data, scope.Entry.Inventory)
	}
	if !scope.Cataloged {
		page.FormatNotice = unknownFormatNotice
	}
	if qualificationStore, ok := a.store.(interface {
		QualificationForSnapshot(context.Context, string, string) (cache.QualificationSnapshot, bool, error)
	}); ok && !retrospective && scope.qualificationAvailable() && rulesVerified && presentation.Phase != seasonPhaseUpcoming && data.FixtureSnapshotID != "" && rules.Version != "" {
		// A finished table shows result badges instead of clinch badges.
		if snapshot, found, lookupErr := qualificationStore.QualificationForSnapshot(r.Context(), data.FixtureSnapshotID, rules.Version); lookupErr == nil && found && snapshot.Run.Outcome == "complete" {
			page.Standings = qualificationViews(page.Standings, snapshot.Statuses, rules)
		}
	}
	if eliminationStore, ok := a.store.(eliminatedTeamsStore); ok && scope.qualificationAvailable() && rulesVerified && presentation.Phase != seasonPhaseUpcoming && data.FixtureSnapshotID != "" && rules.Version != "" {
		if eliminated, found, lookupErr := eliminationStore.EliminatedTeamsForSnapshot(r.Context(), data.FixtureSnapshotID, rules.Version, scenarios.DefinitionVersion); lookupErr == nil && found {
			page.Standings = eliminationViews(page.Standings, eliminated)
			page.HasEliminatedTeams = len(eliminated) > 0
		}
	}

	return page, nil
}

// knockoutMatchupAvailable reports whether an upcoming knockout stage has at
// least one concrete pairing. ASA can publish placeholder game rows before it
// names either participant; those must not turn into an all-TBD bracket.
func knockoutMatchupAvailable(games []cache.Game) bool {
	for _, game := range games {
		if game.HomeTeamID != "" && game.AwayTeamID != "" {
			return true
		}
	}
	return false
}

const unknownFormatNotice = "The competition format is not verified, so standings, forecasts, and clinching calculations are unavailable."

// historicalCatalogScope reports a finished cataloged league table: one the
// catalog serves without Forecast Lab. Finished seasons may carry verified
// rules, which describe a decided result.
func historicalCatalogScope(scope requestCompetition) bool {
	return scope.Cataloged && scope.Entry.Public && scope.Entry.Kind == competition.StageKindLeagueTable && scope.Entry.Historical()
}

func seasonFeatureSuffix(requestPath, stageSlug string) (string, bool) {
	if strings.HasSuffix(requestPath, "/"+stageSlug+"/fixtures") {
		return "/fixtures", true
	}
	if strings.HasSuffix(requestPath, "/"+stageSlug) {
		return "", true
	}
	return "", false
}

func (a *application) factualLoadPage(r *http.Request, scope requestCompetition) (seasonPage, error) {
	notice := scope.Entry.ShortLabel + " matches have not been loaded yet."
	refreshFailed := false
	if scope.Stage == "Playoffs" {
		notice += " " + playoffPublicationNotice
		var err error
		if refreshFailed, err = a.playoffRefreshWarning(r.Context(), scope.Season); err != nil {
			return seasonPage{}, err
		}
	}
	if store, ok := a.store.(interface {
		SeasonReadiness(context.Context, string, string) (cache.SeasonReadinessSnapshot, bool, error)
	}); ok {
		readiness, found, err := store.SeasonReadiness(r.Context(), scope.Season, scope.Stage)
		if err != nil {
			return seasonPage{}, fmt.Errorf("load playoff readiness: %w", err)
		}
		if found && readiness.Readiness == cache.SourceReadinessNotPublished && scope.Stage != "Playoffs" {
			notice = "ASA has not published " + strings.ToLower(scope.Entry.ShortLabel) + " data yet."
		}
	}
	seasonChoices, stageChoices, err := a.competitionSelectors(r.Context(), r.URL.Path, scope.Season, scope.Stage, scope.Season, scope.Entry.Slug, "", nil, nil)
	if err != nil {
		return seasonPage{}, err
	}
	return seasonPage{Title: stagePageTitle(scope), Season: scope.Season, Stage: scope.Stage, HomePath: relativeURL(r.URL.Path, "/"), StylesheetPath: staticURL(r.URL.Path, "site.css"), ScriptPath: staticURL(r.URL.Path, "standings.js"), SeasonPath: relativeURL(r.URL.Path, stageURL(scope.Season, scope.Entry.Slug)), FixturesPath: relativeURL(r.URL.Path, stageURL(scope.Season, scope.Entry.Slug)+"/fixtures"), CurrentPath: relativeURL(r.URL.Path, stageURL(scope.Season, scope.Entry.Slug)), SeasonSelector: seasonChoices, StageSelector: stageChoices, FixturesHeading: "Matches", StandingsMode: "per-game", FormatNotice: notice, RefreshFailed: refreshFailed}, nil
}

// stagePageTitle names a season or stage page for its <title>. The site name
// that follows already says NWSL, so the page part leaves it out.
func stagePageTitle(scope requestCompetition) string {
	if scope.Stage == "Regular Season" {
		return scope.Season + " season"
	}
	return scope.Season + " " + scope.Entry.ShortLabel
}

func (a *application) historicalLoadPage(r *http.Request, scope requestCompetition) (seasonPage, error) {
	notice := "This historical season isn't available in the explorer yet."
	if store, ok := a.store.(interface {
		SeasonReadiness(context.Context, string, string) (cache.SeasonReadinessSnapshot, bool, error)
	}); ok {
		readiness, found, err := store.SeasonReadiness(r.Context(), scope.Season, scope.Stage)
		if err != nil {
			return seasonPage{}, fmt.Errorf("load historical readiness: %w", err)
		}
		if found && readiness.Readiness == cache.SourceReadinessNotPublished {
			notice = "ASA has not published historical data for this season."
		}
	}
	featureSuffix, _ := seasonFeatureSuffix(r.URL.Path, scope.Entry.Slug)
	seasonChoices, stageChoices, err := a.competitionSelectors(r.Context(), r.URL.Path, scope.Season, scope.Stage, scope.Season, scope.Entry.Slug, featureSuffix, nil, nil)
	if err != nil {
		return seasonPage{}, err
	}
	return seasonPage{
		Title:           stagePageTitle(scope),
		Season:          scope.Season,
		Stage:           scope.Stage,
		HomePath:        relativeURL(r.URL.Path, "/"),
		StylesheetPath:  staticURL(r.URL.Path, "site.css"),
		ScriptPath:      staticURL(r.URL.Path, "standings.js"),
		SeasonPath:      relativeURL(r.URL.Path, stageURL(scope.Season, scope.Entry.Slug)),
		FixturesPath:    relativeURL(r.URL.Path, stageURL(scope.Season, scope.Entry.Slug)+"/fixtures"),
		CurrentPath:     relativeURL(r.URL.Path, stageURL(scope.Season, scope.Entry.Slug)),
		SeasonSelector:  seasonChoices,
		StageSelector:   stageChoices,
		FormatNotice:    notice,
		FixturesHeading: "Results",
		StandingsMode:   "total",
	}, nil
}

// loadSeasonData makes local-cache latency visible as a distinct operation and
// adds the version and completeness of the data to the enclosing request span.
func (a *application) loadSeasonData(parent context.Context, season string, stages ...string) (data cache.SeasonData, err error) {
	stage := a.options.Stage
	if len(stages) != 0 {
		stage = stages[0]
	}
	// Read the revision before the data: data read after a write is at least as
	// new as the revision it is filed under, so a stale entry can't be kept.
	revision, memoable := "", false
	if revisions, ok, revisionErr := a.revisions(parent); ok && revisionErr == nil {
		revision, memoable = revisions.Page, true
		if memoized, attributes, hit := a.seasonMemo.get(season, stage, revision); hit {
			trace.SpanFromContext(parent).SetAttributes(attributes...)
			return memoized, nil
		}
	}
	ctx, span := telemetry.Tracer().Start(parent, nwslconv.SpanCacheSeasonLoad, trace.WithSpanKind(trace.SpanKindInternal),
		trace.WithAttributes(nwslconv.CacheName("season"), nwslconv.SeasonName(season), nwslconv.Stage(stage)),
	)
	defer func() {
		if err != nil {
			err = telemetry.RecordWarningWithType(ctx, span, err, nwslconv.ErrorCodeCacheSeasonLoad, telemetry.ErrorTypeStorageFailure)
		}
		span.End()
	}()
	data, err = a.store.Season(ctx, season, stage)
	if err != nil {
		return cache.SeasonData{}, err
	}
	attributes := seasonDataAttributes(data, season, stage)
	span.SetAttributes(attributes...)
	trace.SpanFromContext(parent).SetAttributes(attributes...)
	if memoable {
		a.seasonMemo.put(season, stage, revision, data, attributes)
	}
	return data, nil
}

func seasonDataAttributes(data cache.SeasonData, season, stage string) []attribute.KeyValue {
	completed := 0
	remaining := 0
	for _, game := range data.Games {
		switch game.Status {
		case fixtures.CompletedStatus:
			completed++
		case remainingStatus:
			remaining++
		}
	}
	xgAvailable := 0
	xgUnavailable := 0
	for _, value := range data.XGoals {
		switch value.Availability {
		case cache.XGAvailable:
			xgAvailable++
		case cache.XGUnavailable:
			xgUnavailable++
		}
	}
	attributes := []attribute.KeyValue{nwslconv.SeasonName(season), nwslconv.Stage(stage), nwslconv.CacheFixtureSnapshotID(data.FixtureSnapshotID), nwslconv.SeasonTeamCount(len(data.Teams)), nwslconv.SeasonFixtureCount(len(data.Games)), nwslconv.SeasonCompletedFixtureCount(completed), nwslconv.SeasonRemainingFixtureCount(remaining), nwslconv.SeasonXGAvailableCount(xgAvailable), nwslconv.SeasonXGUnavailableCount(xgUnavailable)}
	if data.LastSuccess != nil {
		attributes = append(attributes, nwslconv.CacheLastSuccessAgeSeconds(time.Since(data.LastSuccess.FinishedAt).Seconds()))
	}
	return attributes
}

func scheduleDifficultyNote(data cache.SeasonData, inventory *competition.InventoryExpectation) string {
	notes := make([]string, 0, 4)
	if !historicalVenueReady(data, false) {
		notes = append(notes, "Two-season home/away history is still syncing; the venue adjustment temporarily uses this season only.")
	}
	if inventory != nil && inventory.Teams > 0 && len(data.Teams) != inventory.Teams {
		notes = append(notes, fmt.Sprintf("Cache has %d of %d expected teams.", len(data.Teams), inventory.Teams))
	}
	if inventory != nil && inventory.Games > 0 && len(data.Games) != inventory.Games {
		notes = append(notes, fmt.Sprintf("Cache has %d of %d expected regular-season matches.", len(data.Games), inventory.Games))
	}

	appearances := make(map[string]int, len(data.Teams))
	unsupported := 0
	for _, game := range data.Games {
		appearances[game.HomeTeamID]++
		appearances[game.AwayTeamID]++
		if game.Status != standings.CompletedStatus && game.Status != remainingStatus {
			unsupported++
		}
	}
	if unsupported > 0 {
		notes = append(notes, fmt.Sprintf("%d match(es) have a status excluded from schedule difficulty.", unsupported))
	}
	uneven := 0
	if inventory != nil && inventory.GamesPerTeam > 0 {
		for _, team := range data.Teams {
			if appearances[team.ID] != inventory.GamesPerTeam {
				uneven++
			}
		}
		if uneven > 0 {
			notes = append(notes, fmt.Sprintf("%d team(s) do not have the expected %d matches.", uneven, inventory.GamesPerTeam))
		}
	}
	return strings.Join(notes, " ")
}

// latestCompletedMatchDate returns the local date of the most recent
// completed match, which tells a reader how current a table is. A no-break
// space joins month and day, so a caption that wraps never leaves the day
// alone on the next line.
func latestCompletedMatchDate(games []cache.Game, location *time.Location) (string, bool) {
	var latest time.Time
	for _, game := range games {
		if game.Status != standings.CompletedStatus {
			continue
		}
		kickoff, err := fixtures.ParseKickoff(game.KickoffUTC)
		if err != nil {
			continue
		}
		if kickoff.After(latest) {
			latest = kickoff
		}
	}
	if latest.IsZero() {
		return "", false
	}
	return latest.In(location).Format("Jan\u00a02"), true
}

func qualificationViews(rows []tableRowView, values []cache.QualificationStatus, rules competition.Rules) []tableRowView {
	byTeam := map[string][]cache.QualificationStatus{}
	for _, v := range values {
		if v.Status == clinching.Clinched {
			byTeam[v.TeamID] = append(byTeam[v.TeamID], v)
		}
	}
	for i := range rows {
		values := byTeam[rows[i].TeamID]
		if len(values) == 0 {
			continue
		}
		sort.Slice(values, func(a, b int) bool { return values[a].TopK < values[b].TopK })
		rows[i].QualificationBadge = achievementLabel(rules, values[0].Achievement)
		labels := make([]string, 0, len(values))
		for _, v := range values {
			labels = append(labels, achievementLabel(rules, v.Achievement))
		}
		rows[i].QualificationTitle = "Guaranteed achievements: " + strings.Join(labels, ", ")
	}
	return rows
}

// eliminatedTeamsStore reads which teams the current scenario batch proves out
// of playoff contention, without loading the batch's clauses.
type eliminatedTeamsStore interface {
	EliminatedTeamsForSnapshot(ctx context.Context, snapshotID, rulesVersion, definitionVersion string) ([]string, bool, error)
}

// eliminationViews annotates only the separately proved, points-only playoff
// eliminations. A team that has merely not clinched is not necessarily out.
func eliminationViews(rows []tableRowView, eliminated []string) []tableRowView {
	for i := range rows {
		if slices.Contains(eliminated, rows[i].TeamID) {
			rows[i].EliminationBadge = "Eliminated"
			rows[i].EliminationTitle = "Eliminated from playoff contention."
		}
	}
	return rows
}

// achievementLabel is the label the season's rules store for an outcome.
func achievementLabel(rules competition.Rules, id competition.AchievementID) string {
	if achievement, found := rules.Achievement(id); found {
		return achievement.Label
	}
	return string(id)
}

// repeatsUnconditionalWin reports whether a group already says the team clinches
// by winning gameID, whatever else happens.
func repeatsUnconditionalWin(groups []clinchingGroupView, team, gameID string, games map[string]cache.Game) bool {
	game := games[gameID]
	win := uint8(1) // home win; scenarioOutcomes order is home win, draw, away win
	if game.AwayTeamID == team {
		win = 4
	} else if game.HomeTeamID != team {
		return false
	}
	for _, g := range groups {
		if len(g.Own) == 1 && len(g.AlternativeOwn) == 0 && g.Own[0].GameID == gameID && g.Own[0].SecondGameID == "" && g.Own[0].Mask == win &&
			len(g.Summary.Conditions)+len(g.Summary.Alternatives)+len(g.Help.Conditions)+len(g.Help.Alternatives)+len(g.Rivals) == 0 && g.GroupedSummary == nil && !g.SummaryOverflow {
			return true
		}
	}
	return false
}

func eliminationAchievementPhrase(a competition.AchievementID) string {
	if a == competition.AchievementPlayoffs {
		return "the playoffs"
	}
	return a.Phrase()
}

func standingsGames(games []cache.Game) []standings.Game {
	values := make([]standings.Game, 0, len(games))
	for _, game := range games {
		value := standings.Game{
			ID:         game.ASAID,
			Status:     game.Status,
			HomeTeamID: game.HomeTeamID,
			AwayTeamID: game.AwayTeamID,
		}
		if kickoff, err := fixtures.ParseKickoff(game.KickoffUTC); err == nil {
			value.Kickoff = kickoff
		}
		if game.HomeScore.Valid {
			score := int(game.HomeScore.Int64)
			value.HomeScore = &score
		}
		if game.AwayScore.Valid {
			score := int(game.AwayScore.Int64)
			value.AwayScore = &score
		}
		values = append(values, value)
	}
	return values
}

// render writes page p with the request-derived <head> values filled in.
func (a *application) render(w http.ResponseWriter, r *http.Request, name string, p page) {
	p.head().CanonicalURL = canonicalURL(a.options.PublicURL, r.URL.Path)
	if scenarioAPIRequest(r) {
		// The endpoint answers with only the page's scenario root.
		name += "Root"
	}
	a.execute(w, r, name, p)
}

// renderErrorPage writes an error page, which names no canonical link.
func (a *application) renderErrorPage(w http.ResponseWriter, r *http.Request, data errorPage) {
	a.execute(w, r, "error", data)
}

func (a *application) execute(w http.ResponseWriter, r *http.Request, name string, data any) {
	var body bytes.Buffer
	if err := a.pages.ExecuteTemplate(&body, name, data); err != nil {
		recordPageRenderError(r, fmt.Errorf("execute %s template: %w", name, err))
		http.Error(w, "render page", http.StatusInternalServerError)
		return
	}
	w.Header().Set("Content-Type", "text/html; charset=utf-8")
	_, _ = w.Write(body.Bytes())
}

// serverErrorMessage is what visitors see when a page fails. The cause, which
// can name files, tables or queries, goes only to telemetry.
const serverErrorMessage = "This page couldn't be loaded; please try again shortly."

func (a *application) renderError(w http.ResponseWriter, r *http.Request, err error) {
	status, message := http.StatusInternalServerError, serverErrorMessage
	if errors.Is(err, errUncatalogedSeasonNotFound) {
		status, message = http.StatusNotFound, "No season data is available for this page."
	} else {
		recordPageLoadError(r, err, telemetry.ErrorTypeOther)
	}
	w.Header().Set("Content-Type", "text/html; charset=utf-8")
	w.WriteHeader(status)
	a.renderErrorPage(w, r, errorPage{
		Title: "Season unavailable", Message: message,
		HomePath: relativeURL(r.URL.Path, "/"), StylesheetPath: staticURL(r.URL.Path, "site.css"), ScriptPath: staticURL(r.URL.Path, "standings.js"),
		SeasonSelector: seasonSelector(r.URL.Path, a.requestScope(r).Season),
		StageSelector:  stageSelector(r.URL.Path, a.requestScope(r).Season, a.requestScope(r).Stage),
	})
}

// notFound answers a page path that names no page with the site's error
// page. A scenario endpoint request keeps the plain-text answer, which its
// page's script shows beside the baseline.
func (a *application) notFound(w http.ResponseWriter, r *http.Request) {
	if scenarioAPIRequest(r) {
		http.NotFound(w, r)
		return
	}
	w.Header().Set("Content-Type", "text/html; charset=utf-8")
	w.WriteHeader(http.StatusNotFound)
	a.renderErrorPage(w, r, errorPage{
		Title: "Page not found", Message: "There's no page at this address.",
		HomePath: relativeURL(r.URL.Path, "/"), StylesheetPath: staticURL(r.URL.Path, "site.css"), ScriptPath: staticURL(r.URL.Path, "standings.js"),
		// Like Community, it belongs to no season: no data fetch time, and the
		// header links to the current standings and Explore.
		CatalogPage: true,
		Navigation: []navigationItem{
			{Label: "Standings", Path: relativeURL(r.URL.Path, "/")},
			{Label: "Explore", Path: relativeURL(r.URL.Path, "/explore")},
		},
	})
}

func (a *application) renderUnavailableFeature(w http.ResponseWriter, r *http.Request, scope requestCompetition, feature string) {
	rules, verified := a.rulesForSeason(scope.Season, scope.Stage)
	a.renderUnavailableFeatureWithNavigation(w, r, scope, feature, seasonNavigation(r.URL.Path, scope, "", rules, verified))
}

func (a *application) renderUnavailableFeatureWithNavigation(w http.ResponseWriter, r *http.Request, scope requestCompetition, feature string, navigation []navigationItem) {
	w.Header().Set("Content-Type", "text/html; charset=utf-8")
	w.WriteHeader(http.StatusNotFound)
	a.renderErrorPage(w, r, errorPage{
		Title: feature + " unavailable", Message: fmt.Sprintf("%s is unavailable for %s %s.", feature, scope.Season, scope.Stage),
		HomePath: relativeURL(r.URL.Path, stageURL(scope.Season, scope.Entry.Slug)), StylesheetPath: staticURL(r.URL.Path, "site.css"), ScriptPath: staticURL(r.URL.Path, "standings.js"),
		Navigation:     navigation,
		SeasonSelector: seasonSelector(r.URL.Path, scope.Season),
		StageSelector:  stageSelector(r.URL.Path, scope.Season, scope.Stage),
	})
}

// withBasePath lets a reverse proxy forward its mount path unchanged. The
// application routes remain rooted internally, while links and redirects are
// relative so the browser retains that mount path. Only the configured mount
// path (Options.PublicURL's path) is accepted: any other prefix names no
// page, so a crawler can't multiply pages by inventing prefixes.
func withBasePath(mount string, next http.Handler) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		internalPath, ok := trimMountPath(mount, r.URL.Path)
		if !ok {
			http.NotFound(w, r)
			return
		}
		if canonicalPath, ok := trimRouteTrailingSlash(internalPath); ok {
			redirectRelative(w, "../"+path.Base(canonicalPath), http.StatusSeeOther)
			return
		}
		if internalPath == r.URL.Path {
			next.ServeHTTP(w, r)
			return
		}

		request := r.Clone(r.Context())
		request.URL.Path = internalPath
		request.URL.RawPath = ""
		request.RequestURI = request.URL.RequestURI()
		serveCopy(next, w, r, request)
	})
}

// mountPath returns the path of the public URL, without a trailing slash: the
// prefix a reverse proxy forwards unchanged. It is "" for a site at the root.
func mountPath(publicURL string) string {
	parsed, err := url.Parse(publicURL)
	if err != nil {
		return ""
	}
	return strings.TrimRight(parsed.Path, "/")
}

// trimMountPath returns the rooted route under mount, or false when
// requestPath is not under it.
func trimMountPath(mount, requestPath string) (string, bool) {
	if mount == "" {
		return requestPath, true
	}
	rest, ok := strings.CutPrefix(requestPath, mount)
	if !ok || !strings.HasPrefix(rest, "/") {
		return requestPath, false
	}
	return rest, true
}

func trimRouteTrailingSlash(requestPath string) (string, bool) {
	if requestPath == "/" || !strings.HasSuffix(requestPath, "/") {
		return requestPath, false
	}
	parts := strings.Split(strings.Trim(strings.TrimSuffix(requestPath, "/"), "/"), "/")
	if len(parts) == 2 && parts[0] == "seasons" && parts[1] != "" {
		return "/" + strings.Join(parts, "/"), true
	}
	if len(parts) == 3 && parts[0] == "seasons" && parts[1] != "" && (parts[2] == "fixtures" || parts[2] == "schedule-difficulty" || parts[2] == "forecast" || parts[2] == "clinching") {
		return "/" + strings.Join(parts, "/"), true
	}
	if len(parts) == 1 && parts[0] == "explore" {
		return "/explore", true
	}
	if len(parts) >= 2 && parts[0] == "explore" && exploreViewPathParts(parts[1:]) {
		return "/" + strings.Join(parts, "/"), true
	}
	return requestPath, false
}

// exploreViewPathParts reports whether parts, after /explore/, could name a
// view's page: its slug, at most as many teams as the view takes, and a
// season on a view with a season segment (parseExplorePath). Team slugs and
// seasons are checked against the archive only when the page is served.
func exploreViewPathParts(parts []string) bool {
	_, ok := parseExplorePath(parts)
	return ok
}

func relativeURL(fromPath, targetPath string) string {
	fromParts := urlPathParts(path.Dir(fromPath))
	targetParts := urlPathParts(targetPath)
	common := 0
	for common < len(fromParts) && common < len(targetParts) && fromParts[common] == targetParts[common] {
		common++
	}
	// Canonical routes have no trailing slash. When the target is an ancestor
	// of the page's directory, "." or ".." would resolve to that directory with
	// a trailing slash, which matches no route, so step up one more level and
	// name the target's last segment.
	if targetPath != "/" && len(targetParts) > 0 && common == len(targetParts) {
		common--
	}
	parts := make([]string, 0, len(fromParts)-common+len(targetParts)-common)
	for range fromParts[common:] {
		parts = append(parts, "..")
	}
	parts = append(parts, targetParts[common:]...)
	if len(parts) == 0 {
		return "."
	}
	return strings.Join(parts, "/")
}

func redirectRelative(w http.ResponseWriter, location string, status int) {
	w.Header().Set("Location", location)
	w.WriteHeader(status)
}

func urlPathParts(value string) []string {
	value = path.Clean(value)
	if value == "." || value == "/" {
		return nil
	}
	return strings.Split(strings.Trim(value, "/"), "/")
}

func health(w http.ResponseWriter, _ *http.Request) {
	w.Header().Set("Content-Type", "text/plain; charset=utf-8")
	w.WriteHeader(http.StatusOK)
	_, _ = fmt.Fprintln(w, "ok")
}

// robotsBody keeps crawlers off the scenario endpoint. Nothing else needs a
// rule: the server answers only paths from a fixed list and Cloudflare drops
// every query string but the endpoint's, so a crawler can't make new pages.
// In production Cloudflare prepends its managed rules to this file, including
// a "User-agent: *" group with "Allow: /". Some crawlers read only the most
// specific group that names them, so the crawlers that followed Explore's
// query strings in November 2026 get groups of their own.
//
// /api/ is the scenario endpoint, which pages call themselves; its answers
// are fragments, never pages to index.
const robotsBody = `User-agent: *
Disallow: /api/

User-agent: Amzn-SearchBot
Disallow: /api/

User-agent: KeenableBot
Disallow: /api/

User-agent: meta-webindexer
Disallow: /api/
`

// robotsTxt serves robotsBody and, when a public URL makes the sitemap
// available, a Sitemap line naming it. That line belongs to no user-agent
// group, so every crawler reads it. It changes only with a deploy.
func robotsTxt(publicURL string, policy cachePolicy) http.HandlerFunc {
	body := robotsBody
	if publicURL != "" {
		body += "\nSitemap: " + strings.TrimRight(publicURL, "/") + sitemapPath + "\n"
	}
	return func(w http.ResponseWriter, _ *http.Request) {
		w.Header().Set("Content-Type", "text/plain; charset=utf-8")
		policy.setHeaders(w.Header(), pageDeployment)
		w.WriteHeader(http.StatusOK)
		_, _ = fmt.Fprint(w, body)
	}
}

func cacheStatus(reader Store, season, stage, rulesVersion string) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json; charset=utf-8")
		if reader == nil {
			recordPageLoadError(r, errors.New("cache status unavailable"), telemetry.ErrorTypeInvalidArgument)
			w.WriteHeader(http.StatusServiceUnavailable)
			_ = json.NewEncoder(w).Encode(cacheStatusResponse{OK: false, Error: "cache status unavailable"})
			return
		}
		status, err := reader.Status(r.Context(), season, stage)
		if err != nil {
			recordPageLoadError(r, err, telemetry.ErrorTypeStorageFailure)
			w.WriteHeader(http.StatusInternalServerError)
			_ = json.NewEncoder(w).Encode(cacheStatusResponse{OK: false, Error: "cache status unavailable"})
			return
		}
		response := cacheStatusResponse{OK: true}
		if status.LastAttempt != nil {
			response.LastAttempt = syncRunResponseFrom(status.LastAttempt)
		}
		if status.LastSuccess != nil {
			response.LastSuccess = syncRunResponseFrom(status.LastSuccess)
		}
		if qualificationStore, ok := reader.(interface {
			QualificationForSnapshot(context.Context, string, string) (cache.QualificationSnapshot, bool, error)
		}); ok && status.LastSuccess != nil && status.LastSuccess.FixtureSnapshotID != "" && rulesVersion != "" {
			qualification, found, err := qualificationStore.QualificationForSnapshot(r.Context(), status.LastSuccess.FixtureSnapshotID, rulesVersion)
			if err != nil {
				recordPageLoadError(r, err, telemetry.ErrorTypeStorageFailure)
				w.WriteHeader(http.StatusInternalServerError)
				_ = json.NewEncoder(w).Encode(cacheStatusResponse{OK: false, Error: "cache status unavailable"})
				return
			}
			response.Qualification = &qualificationStatusResponse{FixtureSnapshotID: status.LastSuccess.FixtureSnapshotID, RulesVersion: rulesVersion, MatchesCurrent: found}
			if found {
				response.Qualification.Outcome = qualification.Run.Outcome
				response.Qualification.FinishedAt = qualification.Run.FinishedAt
				response.Qualification.WrittenStatuses = qualification.Run.WrittenStatuses
			}
		}
		if xgReader, ok := reader.(interface {
			XGStatus(context.Context, string, string) (cache.XGStatus, error)
		}); ok {
			xg, err := xgReader.XGStatus(r.Context(), season, stage)
			if err != nil {
				recordPageLoadError(r, err, telemetry.ErrorTypeStorageFailure)
				w.WriteHeader(http.StatusInternalServerError)
				_ = json.NewEncoder(w).Encode(cacheStatusResponse{OK: false, Error: "cache status unavailable"})
				return
			}
			response.XG = &xgStatusResponse{}
			if xg.LastAttempt != nil {
				response.XG.LastAttempt = xgRunResponseFrom(xg.LastAttempt)
			}
			if xg.LastSuccess != nil {
				response.XG.LastSuccess = xgRunResponseFrom(xg.LastSuccess)
			}
		}
		_ = json.NewEncoder(w).Encode(response)
	}
}

type cacheStatusResponse struct {
	OK            bool                         `json:"ok"`
	Error         string                       `json:"error,omitempty"`
	LastAttempt   *syncRunResponse             `json:"last_attempt,omitempty"`
	LastSuccess   *syncRunResponse             `json:"last_success,omitempty"`
	XG            *xgStatusResponse            `json:"xg,omitempty"`
	Qualification *qualificationStatusResponse `json:"qualification,omitempty"`
}
type qualificationStatusResponse struct {
	FixtureSnapshotID string    `json:"fixture_snapshot_id"`
	RulesVersion      string    `json:"rules_version"`
	Outcome           string    `json:"outcome,omitempty"`
	FinishedAt        time.Time `json:"finished_at"`
	WrittenStatuses   int       `json:"written_statuses,omitempty"`
	MatchesCurrent    bool      `json:"matches_current"`
}
type xgStatusResponse struct {
	LastAttempt *xgRunResponse `json:"last_attempt,omitempty"`
	LastSuccess *xgRunResponse `json:"last_success,omitempty"`
}
type xgRunResponse struct {
	ID               int64     `json:"id"`
	FinishedAt       time.Time `json:"finished_at"`
	Outcome          string    `json:"outcome"`
	ErrorSummary     string    `json:"error_summary"`
	RowsSeen         int64     `json:"rows_seen"`
	AvailableGames   int64     `json:"available_games"`
	UnavailableGames int64     `json:"unavailable_games"`
	RowsInserted     int64     `json:"rows_inserted"`
	RowsUpdated      int64     `json:"rows_updated"`
	RowsUnchanged    int64     `json:"rows_unchanged"`
}

func xgRunResponseFrom(run *cache.XGSyncRun) *xgRunResponse {
	return &xgRunResponse{ID: run.ID, FinishedAt: run.FinishedAt, Outcome: run.Outcome, ErrorSummary: run.ErrorSummary, RowsSeen: run.RowsSeen, AvailableGames: run.AvailableGames, UnavailableGames: run.UnavailableGames, RowsInserted: run.RowsInserted, RowsUpdated: run.RowsUpdated, RowsUnchanged: run.RowsUnchanged}
}

type syncRunResponse struct {
	ID             int64  `json:"id"`
	StartedAt      string `json:"started_at"`
	FinishedAt     string `json:"finished_at"`
	Season         string `json:"season"`
	Stage          string `json:"stage"`
	Outcome        string `json:"outcome"`
	ErrorSummary   string `json:"error_summary,omitempty"`
	TeamsUpserted  int    `json:"teams_upserted"`
	GamesUpserted  int    `json:"games_upserted"`
	GamesDeleted   int    `json:"games_deleted"`
	GamesSeen      int    `json:"games_seen"`
	DurationMS     int64  `json:"duration_ms"`
	TeamsInserted  int    `json:"teams_inserted"`
	TeamsUpdated   int    `json:"teams_updated"`
	TeamsUnchanged int    `json:"teams_unchanged"`
	GamesInserted  int    `json:"games_inserted"`
	GamesUpdated   int    `json:"games_updated"`
	GamesUnchanged int    `json:"games_unchanged"`
}

func syncRunResponseFrom(run *cache.SyncRun) *syncRunResponse {
	return &syncRunResponse{
		ID: run.ID, StartedAt: run.StartedAt.UTC().Format(time.RFC3339), FinishedAt: run.FinishedAt.UTC().Format(time.RFC3339),
		Season: run.Season, Stage: run.Stage, Outcome: run.Outcome, ErrorSummary: run.ErrorSummary,
		TeamsUpserted: run.TeamsUpserted, GamesUpserted: run.GamesUpserted, GamesDeleted: run.GamesDeleted, GamesSeen: run.GamesSeen,
		DurationMS:    run.FinishedAt.Sub(run.StartedAt).Milliseconds(),
		TeamsInserted: run.TeamsInserted, TeamsUpdated: run.TeamsUpdated, TeamsUnchanged: run.TeamsUnchanged,
		GamesInserted: run.GamesInserted, GamesUpdated: run.GamesUpdated, GamesUnchanged: run.GamesUnchanged,
	}
}
