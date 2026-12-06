package app

import (
	"context"
	"errors"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/fixtures"
	"github.com/jrduncans/nwsl-season/internal/scenarios"
	"github.com/jrduncans/nwsl-season/internal/simulation"
)

// degradedPageCache is the edge policy a page that absorbed a failure must
// send: the edge may keep it only long enough to shield the server from a
// burst.
const degradedPageCache = "public, max-age=60, stale-if-error=604800"

var errTransientLoad = errors.New("cache read failed")

type failingQualificationStore struct{ fullFakeStore }

func (failingQualificationStore) QualificationForSnapshot(context.Context, string, string) (cache.QualificationSnapshot, bool, error) {
	return cache.QualificationSnapshot{}, false, errTransientLoad
}

type failingScenarioStore struct{ fullFakeStore }

func (failingScenarioStore) ScenarioForSnapshot(context.Context, string, string, string) (cache.ScenarioSnapshot, bool, error) {
	return cache.ScenarioSnapshot{}, false, errTransientLoad
}

func (failingScenarioStore) EliminatedTeamsForSnapshot(context.Context, string, string, string) ([]string, bool, error) {
	return nil, false, errTransientLoad
}

// archiveScenarioStore adds the historical archive, which can fail, to a
// scenario store.
type archiveScenarioStore struct {
	fullFakeStore
	fail bool
}

func (s archiveScenarioStore) HistoricalRegularSeasons(context.Context) ([]cache.HistoricalSeason, error) {
	if s.fail {
		return nil, errTransientLoad
	}
	return nil, nil
}

type failingUpdateTimesStore struct{ updateTimesStore }

func (*failingUpdateTimesStore) LastSuccess(context.Context, string, string) (*cache.SyncRun, error) {
	return nil, errTransientLoad
}

// failOnceRegularStore fails its first regular-season read.
type failOnceRegularStore struct {
	handoffStore
	failed *bool
}

func (s failOnceRegularStore) Season(ctx context.Context, season, stage string) (cache.SeasonData, error) {
	if season == "2026" && stage == "Regular Season" && !*s.failed {
		*s.failed = true
		return cache.SeasonData{}, errTransientLoad
	}
	return s.handoffStore.Season(ctx, season, stage)
}

func activeExploreArchive(t *testing.T) []cache.HistoricalSeason {
	t.Helper()
	archive := exploreBenchmarkArchive(t, "2026", true)
	archive[0].Data.Games = append(archive[0].Data.Games, cache.Game{ASAID: "future", Season: "2026", Stage: "Regular Season", Status: fixtures.PreMatchStatus, HomeTeamID: "team-0", AwayTeamID: "team-1"})
	// The default model needs a kickoff for every match.
	for index := range archive[0].Data.Games {
		archive[0].Data.Games[index].KickoffUTC = time.Date(2026, time.March, 1, 0, 0, 0, 0, time.UTC).Add(time.Duration(index) * 24 * time.Hour).Format(time.RFC3339)
	}
	return archive
}

func seedingLikelihoodStore() fullFakeStore {
	snapshot := seasonResult()
	clause := snapshot.Results[0].Clauses[0]
	snapshot.Results[0].Seeding = &scenarios.SeedingResult{Seeds: []scenarios.SeedFinish{
		{Seed: 1, OpponentSeed: 2, Clauses: []scenarios.Clause{clause}, Opponents: []scenarios.SeedOpponent{{TeamID: "bravo", PossibleResults: []scenarios.Clause{seedingTestClause(clause.Conditions...)}}}},
	}}
	return seasonScenarioStore(seedingTestData(), []string{"future-4"}, []string{"future-4", "future-5"}, snapshot)
}

// A page that gives up on a forecast or a load still renders, but a retry
// could fill it in, so the edge must not keep it like a complete page.
func TestDegradedRendersAreCachedBriefly(t *testing.T) {
	options := Options{CurrentSeason: "2026", Location: time.UTC, ForecastIterations: 200}
	// Forecast pages of the two-team test season need rules to match it.
	small := options
	small.Rules = testRules(30)
	// serve renders target, with every forecast slot taken when overloaded.
	serveWith := func(options Options, store Store, target string, overloaded bool) *httptest.ResponseRecorder {
		executor := newForecastExecutor(1, 5*time.Second)
		if overloaded {
			executor.slots <- struct{}{}
		}
		response := httptest.NewRecorder()
		newApplicationWithForecastExecutor(store, options, executor).ServeHTTP(response, httptest.NewRequest(http.MethodGet, target, nil))
		return response
	}
	serve := func(store Store, target string, overloaded bool) *httptest.ResponseRecorder {
		return serveWith(options, store, target, overloaded)
	}
	for _, tc := range []struct {
		name  string
		serve func(t *testing.T, degrade bool) *httptest.ResponseRecorder
	}{
		{"explore forecast benchmarks overloaded", func(t *testing.T, degrade bool) *httptest.ResponseRecorder {
			return serve(&archiveHTTPStore{archive: activeExploreArchive(t)}, "/explore/match-by-match/team-0", degrade)
		}},
		{"explore update times unreadable", func(t *testing.T, degrade bool) *httptest.ResponseRecorder {
			working := &updateTimesStore{archive: activeExploreArchive(t)}
			var store Store = working
			if degrade {
				store = &failingUpdateTimesStore{updateTimesStore: *working}
			}
			return serve(store, "/explore/match-by-match/team-0", false)
		}},
		{"clinching seeding likelihoods overloaded", func(_ *testing.T, degrade bool) *httptest.ResponseRecorder {
			// The two-team season can't be simulated for eight playoff places.
			executor := newForecastExecutor(1, 5*time.Second)
			executor.run = func(context.Context, simulation.Request) (simulation.Result, error) { return simulation.Result{}, nil }
			if degrade {
				executor.slots <- struct{}{}
			}
			response := httptest.NewRecorder()
			newApplicationWithForecastExecutor(seedingLikelihoodStore(), options, executor).ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/seasons/2026/regular-season/clinching/seeding/"+alphaSlug, nil))
			return response
		}},
		{"clinching score history unreadable", func(_ *testing.T, degrade bool) *httptest.ResponseRecorder {
			store := seasonScenarioStore(seasonEndData(2), []string{"future-4"}, []string{"future-4", "future-5"}, seasonResult())
			return serve(archiveScenarioStore{fullFakeStore: store, fail: degrade}, "/seasons/2026/regular-season/clinching/rest-of-season", false)
		}},
		{"forecast qualification proofs unreadable", func(_ *testing.T, degrade bool) *httptest.ResponseRecorder {
			working := fullFakeStore{season: seasonEndData(2), qualification: cache.QualificationSnapshot{Run: cache.QualificationRun{Outcome: "complete"}}}
			var store Store = working
			if degrade {
				store = failingQualificationStore{working}
			}
			return serveWith(small, store, "/seasons/2026/regular-season/forecast", false)
		}},
		{"forecast scenario eliminations unreadable", func(_ *testing.T, degrade bool) *httptest.ResponseRecorder {
			working := fullFakeStore{season: seasonEndData(2), qualification: cache.QualificationSnapshot{Run: cache.QualificationRun{Outcome: "complete"}}}
			var store Store = working
			if degrade {
				store = failingScenarioStore{working}
			}
			return serveWith(small, store, "/seasons/2026/regular-season/forecast", false)
		}},
		{"playoff matches without regular-season data", func(_ *testing.T, degrade bool) *httptest.ResponseRecorder {
			regular := resolvedHandoffSeason()
			game := forecastPlayoffGame(playoffSeedsFrom("2026", regular), "published", 1, 8, false)
			failed := !degrade
			store := failOnceRegularStore{regular: regular, playoffs: cache.SeasonData{Teams: regular.Teams, Games: []cache.Game{game}}, failed: &failed}
			return serve(store, "/seasons/2026/playoffs/fixtures", false)
		}},
		{"playoff forecast without conditional runs", func(_ *testing.T, degrade bool) *httptest.ResponseRecorder {
			executor := newForecastExecutor(1, 5*time.Second)
			executor.run = func(ctx context.Context, request simulation.Request) (simulation.Result, error) {
				if degrade && request.Postseason != nil && len(request.Postseason.Scenarios) > 0 {
					return simulation.Result{}, errors.New("conditional run failed")
				}
				return simulation.Run(ctx, request)
			}
			response := httptest.NewRecorder()
			newApplicationWithForecastExecutor(handoffStore{regular: resolvedHandoffSeason()}, options, executor).ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/seasons/2026/playoffs/forecast", nil))
			return response
		}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			full, tags := edgeCacheCurrentPage, "nwsl-page,nwsl-live"
			if strings.HasPrefix(tc.name, "explore") {
				full, tags = edgeCacheExplorePage, "nwsl-explore"
			}
			for _, degrade := range []bool{false, true} {
				want := full
				if degrade {
					want = degradedPageCache
				}
				response := tc.serve(t, degrade)
				if response.Code != http.StatusOK {
					t.Fatalf("degraded=%t: status = %d: %s", degrade, response.Code, response.Body.String())
				}
				if got := response.Header().Get(edgeCacheControlHeader); got != want {
					t.Errorf("degraded=%t: %s = %q, want %q", degrade, edgeCacheControlHeader, got, want)
				}
				if got := response.Header().Get("Cache-Tag"); got != tags {
					t.Errorf("degraded=%t: Cache-Tag = %q, want %q", degrade, got, tags)
				}
			}
		})
	}
}
