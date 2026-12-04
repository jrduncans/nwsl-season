package app

import (
	"context"
	"fmt"
	"slices"
	"time"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/fixtures"
	"github.com/jrduncans/nwsl-season/internal/forecast"
	"github.com/jrduncans/nwsl-season/internal/forecaststate"
	"github.com/jrduncans/nwsl-season/internal/simulation"
	"github.com/jrduncans/nwsl-season/internal/telemetry"
	"github.com/jrduncans/nwsl-season/internal/telemetry/nwslconv"
	"go.opentelemetry.io/otel/trace"
)

// Forecasts use the archive's existing cache snapshot, including venue history,
// and share Forecast Lab's bounded executor, model, cache key and assumptions.
// The notes' update times are read per request (exploreUpdateTimes).
func (a *application) populateExploreForecastBenchmarks(ctx context.Context, teams *exploreTeamsView, archive []cache.HistoricalSeason, updates *exploreUpdateTimes) {
	for index := range teams.TeamSeasons {
		season := &teams.TeamSeasons[index]
		if !season.Active || len(season.Teams) == 0 {
			continue
		}
		for _, input := range archive {
			if input.Entry.Season != season.Season {
				continue
			}
			rules, verified := a.rulesForSeason(season.Season, input.Entry.Stage)
			scope := requestCompetition{Season: season.Season, Stage: input.Entry.Stage, Entry: input.Entry, Cataloged: true}
			if !scope.forecastAvailable(rules, verified) || !slices.ContainsFunc(input.Data.Games, func(game cache.Game) bool { return game.Status == fixtures.PreMatchStatus }) {
				break
			}
			entry := forecast.Default()
			state := forecaststate.State{Fixed: map[string]simulation.Outcome{}}
			places := playoffPlaces(rules)
			task := forecastTask{
				key:     forecastResultKey(input.Data, state, entry.Model.Info().ID, a.options.ForecastIterations, places, nil),
				request: simulation.Request{Teams: input.Data.Teams, Games: standingsGames(input.Data.Games), XGoals: forecastXGoals(input.Data), HistoricalVenue: forecastVenueSample(input.Data), Model: entry.Model, Fixed: state.Fixed, Iterations: a.options.ForecastIterations, PlayoffPlaces: places, PlayoffBracket: forecastPlayoffBracket(season.Season, places)},
			}
			// This failure is absorbed into an unavailable comparison; the
			// executor's non-HTTP trigger preserves warning severity.
			results, err := a.forecasts.results(withForecastTrigger(ctx, "unspecified"), []forecastTask{task})
			if err != nil {
				break
			}
			season.Benchmarks = exploreTrendBenchmarks(*season, input, &results[0])
			for benchmarkIndex := range season.Benchmarks {
				benchmark := &season.Benchmarks[benchmarkIndex]
				if benchmark.Key != "playoff" && benchmark.Key != "top-four" && benchmark.Key != "shield" {
					continue
				}
				available, completed := forecastXGCoverage(input.Data)
				benchmark.Note += fmt.Sprintf(" xG coverage: %d of %d completed matches.", available, completed)
				matchUpdated, xgUpdated := updates.times(input)
				if matchUpdated != nil {
					benchmark.Note += " Match data updated " + matchUpdated.UTC().Format("2006-01-02 15:04 UTC") + "."
				}
				if xgUpdated != nil {
					benchmark.Note += " xG data updated " + xgUpdated.UTC().Format("2006-01-02 15:04 UTC") + "."
				}
				if note := forecastScheduleNote(input.Data, input.Entry.Inventory, true, true); note != "" {
					benchmark.Note += " " + note
				}
			}
			break
		}
	}
}

// exploreUpdateTimesStore reads a scope's latest successful syncs. *cache.DB
// implements it.
type exploreUpdateTimesStore interface {
	LastSuccess(ctx context.Context, season, stage string) (*cache.SyncRun, error)
	XGStatus(ctx context.Context, season, stage string) (cache.XGStatus, error)
}

// exploreUpdateTimes reads the benchmark notes' "updated" times from the
// store, at most once per scope and request. A sync that changes no rows
// advances them without rebuilding the snapshot, so the snapshot's copies
// can lag by up to exploreSnapshotMaxAge. The current times are used only
// while the latest sync's fixture snapshot is the one the snapshot holds;
// after a sync the snapshot has not seen, such as a cmd/sync run, the notes
// keep the times of the data they describe. A store without the method, or a
// failed read, keeps the snapshot's times.
type exploreUpdateTimes struct {
	ctx    context.Context
	store  exploreUpdateTimesStore
	loaded map[[2]string]exploreScopeUpdates
}

type exploreScopeUpdates struct {
	match *cache.SyncRun
	xg    *cache.XGSyncRun
	ok    bool
}

func (a *application) exploreUpdateTimes(ctx context.Context) *exploreUpdateTimes {
	store, _ := a.store.(exploreUpdateTimesStore)
	return &exploreUpdateTimes{ctx: ctx, store: store, loaded: map[[2]string]exploreScopeUpdates{}}
}

// times returns when the scope's match and xG data were last updated.
func (u *exploreUpdateTimes) times(input cache.HistoricalSeason) (match, xg *time.Time) {
	if run := input.Data.LastSuccess; run != nil {
		match = &run.FinishedAt
	}
	if run := input.Data.XGStatus.LastSuccess; run != nil {
		xg = &run.FinishedAt
	}
	current := u.current(input.Entry.Season, input.Entry.Stage)
	if !current.ok || current.match == nil || current.match.FixtureSnapshotID != input.Data.FixtureSnapshotID {
		return match, xg
	}
	match = &current.match.FinishedAt
	if current.xg != nil {
		xg = &current.xg.FinishedAt
	}
	return match, xg
}

func (u *exploreUpdateTimes) current(season, stage string) exploreScopeUpdates {
	key := [2]string{season, stage}
	if updates, ok := u.loaded[key]; ok || u.store == nil {
		return updates
	}
	updates, err := u.read(season, stage)
	if err != nil {
		ctx := u.ctx
		_ = telemetry.RecordWarningWithType(ctx, trace.SpanFromContext(ctx), fmt.Errorf("read explore benchmark update times: %w", err), nwslconv.ErrorCodeCacheSeasonLoad, telemetry.ErrorTypeStorageFailure)
	}
	u.loaded[key] = updates
	return updates
}

func (u *exploreUpdateTimes) read(season, stage string) (exploreScopeUpdates, error) {
	match, err := u.store.LastSuccess(u.ctx, season, stage)
	if err != nil {
		return exploreScopeUpdates{}, err
	}
	xg, err := u.store.XGStatus(u.ctx, season, stage)
	if err != nil {
		return exploreScopeUpdates{}, err
	}
	return exploreScopeUpdates{match: match, xg: xg.LastSuccess, ok: true}, nil
}
