package app

import (
	"context"
	"errors"
	"sort"
	"sync"
	"time"

	"github.com/jrduncans/nwsl-season/internal/simulation"
	"github.com/jrduncans/nwsl-season/internal/standings"
	"github.com/jrduncans/nwsl-season/internal/telemetry"
	"github.com/jrduncans/nwsl-season/internal/telemetry/nwslconv"
	"go.opentelemetry.io/otel/attribute"
	"go.opentelemetry.io/otel/trace"
)

var errForecastOverloaded = errors.New("forecast capacity is currently unavailable")

const forecastResultCacheCapacity = 128

type forecastTriggerContextKey struct{}

func withForecastTrigger(ctx context.Context, trigger string) context.Context {
	if trigger == "" {
		trigger = "unspecified"
	}
	return context.WithValue(ctx, forecastTriggerContextKey{}, trigger)
}

func forecastTrigger(ctx context.Context) string {
	trigger, _ := ctx.Value(forecastTriggerContextKey{}).(string)
	if trigger == "" {
		return "unspecified"
	}
	return trigger
}

// forecastExecutor bounds expensive season simulations for the entire process.
// It intentionally does not queue requests: waiting requests would still allow
// an unbounded request flood to retain goroutines and memory. Only warming
// waits for a slot (waitForResults), from a fixed number of workers.
//
// Identical concurrent misses run once: the first caller computes the result
// and the others wait for it without taking a slot.
type forecastExecutor struct {
	slots   chan struct{}
	timeout time.Duration
	run     func(context.Context, simulation.Request) (simulation.Result, error)

	mu      sync.Mutex
	cache   *forecastResultCache
	flights map[string]*forecastFlight
}

// forecastFlight is one in-progress calculation other callers can wait for.
type forecastFlight struct {
	done   chan struct{}
	result simulation.Result
	err    error
}

type forecastTask struct {
	key     string
	request simulation.Request
}

func newForecastExecutor(concurrency int, timeout time.Duration) *forecastExecutor {
	return &forecastExecutor{
		slots: make(chan struct{}, concurrency), timeout: timeout, run: simulation.Run,
		cache:   newForecastResultCache(forecastResultCacheCapacity),
		flights: make(map[string]*forecastFlight),
	}
}

// pinBaselines keeps the results for these keys until the next call replaces
// them, however much scenario traffic follows. Warming calls it with the
// current baselines before calculating them.
func (e *forecastExecutor) pinBaselines(keys []string) {
	e.mu.Lock()
	defer e.mu.Unlock()
	e.cache.pin(keys)
}

// results returns cached results or computes the missing ones, failing with
// errForecastOverloaded when every slot is busy.
func (e *forecastExecutor) results(ctx context.Context, tasks []forecastTask) ([]simulation.Result, error) {
	return e.compute(ctx, tasks, false)
}

// waitForResults is results for warming: it waits for a free slot instead of
// failing, so live requests holding slots don't leave models unwarmed.
func (e *forecastExecutor) waitForResults(ctx context.Context, tasks []forecastTask) ([]simulation.Result, error) {
	return e.compute(ctx, tasks, true)
}

type forecastLead struct {
	index  int
	flight *forecastFlight
}

type forecastFollow struct {
	index  int
	flight *forecastFlight
}

func (e *forecastExecutor) compute(ctx context.Context, tasks []forecastTask, wait bool) (results []simulation.Result, err error) {
	trigger := forecastTrigger(ctx)
	spanAttributes := forecastRunAttributes(tasks)
	spanAttributes = append(spanAttributes, nwslconv.ForecastTrigger(trigger))
	ctx, span := telemetry.Tracer().Start(ctx, nwslconv.SpanForecastRun, trace.WithSpanKind(trace.SpanKindInternal),
		trace.WithAttributes(spanAttributes...),
	)
	cacheHits := 0
	outcome := nwslconv.ForecastOutcomeComputed
	defer func() {
		span.SetAttributes(nwslconv.ForecastCacheHits(cacheHits), nwslconv.ForecastCalculationCount(len(tasks)-cacheHits), nwslconv.ForecastOutcome(outcome))
		if err != nil {
			if errors.Is(err, errForecastOverloaded) {
				span.SetAttributes(nwslconv.ErrorExpected(true))
			} else if trigger != "http" {
				err = telemetry.RecordWarningWithType(ctx, span, err, nwslconv.ErrorCodeForecastRun, telemetry.ErrorTypeCalculationFailure)
			} else {
				err = telemetry.RecordErrorWithType(ctx, span, err, nwslconv.ErrorCodeForecastRun, telemetry.ErrorTypeCalculationFailure)
			}
		}
		span.End()
	}()
	fail := func(cause error) ([]simulation.Result, error) {
		switch {
		case errors.Is(cause, errForecastOverloaded):
			outcome = nwslconv.ForecastOutcomeOverloaded
		case errors.Is(cause, context.DeadlineExceeded):
			outcome = nwslconv.ForecastOutcomeTimedOut
		case !errors.Is(cause, context.Canceled):
			outcome = nwslconv.ForecastOutcomeFailure
		}
		return nil, cause
	}

	results = make([]simulation.Result, len(tasks))
	// A task whose key an earlier task in this call already has takes that
	// task's result instead of waiting on its own flight.
	pending := make([]int, 0, len(tasks))
	firstByKey := make(map[string]int, len(tasks))
	duplicates := make(map[int]int)
	for index, task := range tasks {
		if first, ok := firstByKey[task.key]; ok {
			duplicates[index] = first
			continue
		}
		firstByKey[task.key] = index
		pending = append(pending, index)
	}
	defer func() {
		if err == nil {
			for index, first := range duplicates {
				results[index] = results[first]
				cacheHits++
			}
		}
	}()

	ranOrWaited := false
	for len(pending) > 0 {
		var leads []forecastLead
		var follows []forecastFollow
		e.mu.Lock()
		for _, index := range pending {
			key := tasks[index].key
			if result, ok := e.cache.get(key); ok {
				results[index] = result
				cacheHits++
				continue
			}
			if flight, ok := e.flights[key]; ok {
				follows = append(follows, forecastFollow{index: index, flight: flight})
				continue
			}
			flight := &forecastFlight{done: make(chan struct{})}
			e.flights[key] = flight
			leads = append(leads, forecastLead{index: index, flight: flight})
		}
		e.mu.Unlock()
		if len(leads) == 0 && len(follows) == 0 {
			if !ranOrWaited {
				outcome = nwslconv.ForecastOutcomeCacheHit
			}
			return results, nil
		}
		ranOrWaited = true
		pending = pending[:0]

		if len(leads) > 0 {
			if leadErr := e.lead(ctx, tasks, leads, results, wait); leadErr != nil {
				return fail(leadErr)
			}
		}
		followCtx := ctx
		if !wait && len(follows) > 0 {
			// A leader that is itself waiting for a slot (warming) must not
			// hold a request longer than a calculation may take.
			var cancel context.CancelFunc
			followCtx, cancel = context.WithTimeout(ctx, e.timeout)
			defer cancel()
		}
		for _, follow := range follows {
			select {
			case <-follow.flight.done:
			case <-followCtx.Done():
				return fail(followCtx.Err())
			}
			switch {
			case follow.flight.err == nil:
				results[follow.index] = follow.flight.result
				cacheHits++
			case errors.Is(follow.flight.err, context.Canceled) && ctx.Err() == nil:
				// The leader's caller went away; calculate it ourselves.
				pending = append(pending, follow.index)
			default:
				return fail(follow.flight.err)
			}
		}
	}
	return results, nil
}

// lead calculates the tasks this call registered flights for, finishing every
// flight whether or not it succeeds so no follower waits forever.
func (e *forecastExecutor) lead(ctx context.Context, tasks []forecastTask, leads []forecastLead, results []simulation.Result, wait bool) (err error) {
	next := 0
	defer func() {
		cause := err
		if cause == nil {
			// Only a panic leaves a flight unfinished without an error.
			cause = errors.New("forecast calculation did not finish")
		}
		for _, lead := range leads[next:] {
			e.finish(tasks[lead.index].key, lead.flight, simulation.Result{}, cause)
		}
	}()
	if err := ctx.Err(); err != nil {
		return err
	}
	// Scenario endpoint requests also need one of the few scenario slots
	// (withScenarioGate); cached results need none.
	if gate := scenarioGate(ctx); gate != nil && !wait {
		select {
		case gate <- struct{}{}:
			defer func() { <-gate }()
		default:
			return errForecastOverloaded
		}
	}
	select {
	case e.slots <- struct{}{}:
	default:
		if !wait {
			return errForecastOverloaded
		}
		select {
		case e.slots <- struct{}{}:
		case <-ctx.Done():
			return ctx.Err()
		}
	}
	defer func() { <-e.slots }()

	workCtx, cancel := context.WithTimeout(ctx, e.timeout)
	defer cancel()
	for next < len(leads) {
		lead := leads[next]
		result, runErr := e.run(workCtx, tasks[lead.index].request)
		if runErr != nil {
			return runErr
		}
		results[lead.index] = result
		e.finish(tasks[lead.index].key, lead.flight, result, nil)
		next++
	}
	return nil
}

// finish publishes a flight's outcome to its followers and, on success, stores
// the result.
func (e *forecastExecutor) finish(key string, flight *forecastFlight, result simulation.Result, err error) {
	e.mu.Lock()
	defer e.mu.Unlock()
	flight.result, flight.err = result, err
	if err == nil {
		e.cache.put(key, result)
	}
	delete(e.flights, key)
	close(flight.done)
}

func forecastRunAttributes(tasks []forecastTask) []attribute.KeyValue {
	attributes := []attribute.KeyValue{nwslconv.ForecastTaskCount(len(tasks)), nwslconv.ForecastModelIds(forecastModelIDs(tasks))}
	if len(tasks) > 0 {
		attributes = append(attributes, forecastSharedInputAttributes(tasks[0].request)...)
	}
	return attributes
}

func forecastModelIDs(tasks []forecastTask) []string {
	ids := make([]string, 0, len(tasks))
	seen := make(map[string]struct{}, len(tasks))
	for _, task := range tasks {
		if task.request.Model == nil {
			continue
		}
		id := task.request.Model.Info().ID
		if id == "" {
			continue
		}
		if _, found := seen[id]; found {
			continue
		}
		seen[id] = struct{}{}
		ids = append(ids, id)
	}
	sort.Strings(ids)
	return ids
}

func forecastSharedInputAttributes(request simulation.Request) []attribute.KeyValue {
	remaining := 0
	completed := 0
	for _, game := range request.Games {
		switch game.Status {
		case simulation.RemainingStatus:
			remaining++
		case standings.CompletedStatus:
			completed++
		}
	}
	return []attribute.KeyValue{nwslconv.ForecastIterationCount(request.Iterations), nwslconv.ForecastTeamCount(len(request.Teams)), nwslconv.ForecastFixtureCount(len(request.Games)), nwslconv.ForecastCompletedFixtureCount(completed), nwslconv.ForecastRemainingFixtureCount(remaining), nwslconv.ForecastFixedAssumptionCount(len(request.Fixed)), nwslconv.ForecastXGObservationCount(len(request.XGoals)), nwslconv.ForecastPlayoffPlaceCount(request.PlayoffPlaces)}
}
