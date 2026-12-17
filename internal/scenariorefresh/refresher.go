// Package scenariorefresh persists one all-or-nothing scenario batch after the
// matching qualification batch has completed.
package scenariorefresh

import (
	"context"
	"errors"
	"fmt"
	"sort"
	"time"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/clinching"
	"github.com/jrduncans/nwsl-season/internal/competition"
	"github.com/jrduncans/nwsl-season/internal/engine"
	"github.com/jrduncans/nwsl-season/internal/fixtures"
	"github.com/jrduncans/nwsl-season/internal/qualification"
	"github.com/jrduncans/nwsl-season/internal/scenarios"
	"github.com/jrduncans/nwsl-season/internal/telemetry"
	"github.com/jrduncans/nwsl-season/internal/telemetry/nwslconv"
	"go.opentelemetry.io/otel/attribute"
	"go.opentelemetry.io/otel/trace"
)

type Store interface {
	ScenarioForSnapshot(context.Context, string, string, string) (cache.ScenarioSnapshot, bool, error)
	QualificationForSnapshot(context.Context, string, string) (cache.QualificationSnapshot, bool, error)
	ReplaceScenario(context.Context, cache.ScenarioRun, []cache.ScenarioResult) (cache.ScenarioSnapshot, error)
	RecordScenarioFailure(context.Context, cache.ScenarioRun, error) error
}
type Refresher struct {
	Store    Store
	Rules    competition.Rules
	Progress func(Progress)
}

// Progress reports one team/achievement scenario calculation boundary.
type Progress struct {
	Phase        string
	TeamID       string
	Achievement  competition.Achievement
	Completed    int
	Total        int
	Elapsed      time.Duration
	BatchElapsed time.Duration
	State        scenarios.OpportunityState
}

// Refresh stores the next slate's batch, unless it is already current.
func (r Refresher) Refresh(ctx context.Context, sync cache.SyncRun, teams []cache.Team, games []cache.Game, force bool) (result cache.DerivedRefreshResult, err error) {
	parentSpan := trace.SpanFromContext(ctx)
	recordDecisionException := func(cause error, errorType string) error {
		return telemetry.RecordWarningWithType(ctx, parentSpan, cause, nwslconv.ErrorCodeScenarioRefresh, errorType)
	}
	if r.Store == nil {
		return result, recordDecisionException(fmt.Errorf("scenario store is required"), telemetry.ErrorTypeInvalidArgument)
	}
	if err := r.Rules.Validate(); err != nil {
		return result, recordDecisionException(err, telemetry.ErrorTypeInvalidArgument)
	}
	if sync.FixtureSnapshotID == "" {
		return result, recordDecisionException(fmt.Errorf("fixture snapshot ID is required"), telemetry.ErrorTypeInvalidArgument)
	}
	_, ok, err := r.Store.ScenarioForSnapshot(ctx, sync.FixtureSnapshotID, r.Rules.Version, scenarios.DefinitionVersion)
	if err != nil {
		return result, recordDecisionException(err, telemetry.ErrorTypeStorageFailure)
	}
	result.SnapshotChecked = true
	result.SnapshotFound = ok
	result.RulesVersion = r.Rules.Version
	result.DefinitionVersion = scenarios.DefinitionVersion
	refreshReason := "snapshot_missing"
	if force {
		refreshReason = "forced"
	} else if ok {
		result.Reason = "snapshot_current"
		return result, nil
	}
	result.Recalculated = true
	result.Required = true
	result.Reason = refreshReason
	ctx, span := telemetry.Tracer().Start(ctx, nwslconv.SpanScenarioRefresh, trace.WithSpanKind(trace.SpanKindInternal),
		trace.WithAttributes(nwslconv.SeasonName(sync.Season), nwslconv.Stage(sync.Stage), nwslconv.CacheFixtureSnapshotID(sync.FixtureSnapshotID), nwslconv.ScenarioTeamCount(len(teams)), nwslconv.ScenarioFixtureCount(len(games)), nwslconv.ScenarioForced(force), nwslconv.ScenarioRefreshReason(refreshReason)),
	)
	recordRefreshException := func(cause error, errorType string) error {
		return telemetry.RecordWarningWithType(ctx, span, cause, nwslconv.ErrorCodeScenarioRefresh, errorType)
	}
	defer func() {
		span.SetAttributes(nwslconv.ScenarioRecalculated(result.Recalculated), nwslconv.ScenarioOutcome(scenarioCalculationOutcome(result.Recalculated, err)))
		if err != nil {
			err = telemetry.MarkWarning(span, err)
		}
		span.End()
	}()
	q, ok, err := r.Store.QualificationForSnapshot(ctx, sync.FixtureSnapshotID, r.Rules.Version)
	if err != nil {
		return result, recordRefreshException(err, telemetry.ErrorTypeStorageFailure)
	}
	if !ok {
		return result, recordRefreshException(fmt.Errorf("matching qualification batch is required"), telemetry.ErrorTypeInvalidData)
	}
	run := cache.ScenarioRun{FixtureSnapshotID: sync.FixtureSnapshotID, QualificationRunID: q.Run.ID, SourceSyncRunID: sync.ID, Season: sync.Season, Stage: sync.Stage, RulesVersion: r.Rules.Version, DefinitionVersion: scenarios.DefinitionVersion, StartedAt: time.Now().UTC(), ExpectedResults: r.Rules.ExpectedTeams * len(r.Rules.Achievements), WrittenResults: r.Rules.ExpectedTeams * len(r.Rules.Achievements)}
	values, err := r.calculate(ctx, teams, games, q)
	// A shutdown is not a failure of this snapshot's calculation.
	if cancelErr := ctx.Err(); errors.Is(cancelErr, context.Canceled) {
		return result, cancelErr
	}
	if err != nil {
		_ = r.Store.RecordScenarioFailure(context.Background(), run, err)
		return result, err
	}
	run.Slate = values.slate
	_, err = r.Store.ReplaceScenario(context.Background(), run, values.rows)
	if err != nil {
		err = recordRefreshException(err, telemetry.ErrorTypeStorageFailure)
		_ = r.Store.RecordScenarioFailure(context.Background(), run, err)
	}
	return result, err
}

type calculated struct {
	slate scenarios.Slate
	rows  []cache.ScenarioResult
}

// calculationTelemetry summarizes the repeated per-team searches on the
// scenario.refresh span. Individual searches retain a child span only when
// their timing is useful in the waterfall or they fail.
type calculationTelemetry struct {
	teamSearches, slowTeamSearches int
	teamSearchDuration             time.Duration
	slowestTeamSearch              teamSearchTelemetry
	total                          scenarioSearchDiagnostics
	maxSearchNodes                 int
	maxSearchNodesTeamID           string
	maxSteps                       int
	maxStepsTeamID                 string
}

type teamSearchTelemetry struct {
	duration time.Duration
	teamID   string
}

type scenarioSearchDiagnostics struct {
	assignments, certifiedAssignments, unresolvedAssignments   int
	searchNodes, oracleCalls, oracleCacheHits, visitedComplete int
	steps                                                      int
}

func (t *calculationTelemetry) recordTeamSearch(duration time.Duration, teamID string, values map[competition.AchievementID]scenarios.Result, work engine.Work) {
	diagnostics := scenarioSearchDiagnosticsFor(values, work)
	t.teamSearches++
	t.teamSearchDuration += duration
	if duration >= telemetry.SlowOperationThreshold {
		t.slowTeamSearches++
	}
	if duration > t.slowestTeamSearch.duration {
		t.slowestTeamSearch = teamSearchTelemetry{duration: duration, teamID: teamID}
	}
	if diagnostics.searchNodes > t.maxSearchNodes {
		t.maxSearchNodes = diagnostics.searchNodes
		t.maxSearchNodesTeamID = teamID
	}
	if diagnostics.steps > t.maxSteps {
		t.maxSteps, t.maxStepsTeamID = diagnostics.steps, teamID
	}
	t.total.steps += diagnostics.steps
	t.total.assignments += diagnostics.assignments
	t.total.certifiedAssignments += diagnostics.certifiedAssignments
	t.total.unresolvedAssignments += diagnostics.unresolvedAssignments
	t.total.searchNodes += diagnostics.searchNodes
	t.total.oracleCalls += diagnostics.oracleCalls
	t.total.oracleCacheHits += diagnostics.oracleCacheHits
	t.total.visitedComplete += diagnostics.visitedComplete
}

func (t calculationTelemetry) attributes(rows []cache.ScenarioResult) []attribute.KeyValue {
	attributes := []attribute.KeyValue{nwslconv.ScenarioTeamSearchCount(t.teamSearches), nwslconv.ScenarioTeamSearchDurationTotalMs(float64(t.teamSearchDuration) / float64(time.Millisecond)), nwslconv.ScenarioTeamSearchDurationMaxMs(float64(t.slowestTeamSearch.duration) / float64(time.Millisecond)), nwslconv.ScenarioTeamSearchSlowCount(t.slowTeamSearches), nwslconv.ScenarioAssignmentCountTotal(t.total.assignments), nwslconv.ScenarioCertifiedAssignmentCountTotal(t.total.certifiedAssignments), nwslconv.ScenarioUnresolvedAssignmentCountTotal(t.total.unresolvedAssignments), nwslconv.ScenarioSearchNodeCountTotal(t.total.searchNodes), nwslconv.ScenarioSearchNodeCountMax(t.maxSearchNodes), nwslconv.ScenarioOracleCallCountTotal(t.total.oracleCalls), nwslconv.ScenarioOracleCacheHitCountTotal(t.total.oracleCacheHits), nwslconv.ScenarioVisitedCompleteCountTotal(t.total.visitedComplete), nwslconv.ScenarioEngineStepCountTotal(t.total.steps), nwslconv.ScenarioEngineStepCountMax(t.maxSteps)}
	if t.slowestTeamSearch.duration > 0 {
		attributes = append(attributes, nwslconv.ScenarioTeamSearchSlowestTeamID(t.slowestTeamSearch.teamID))
	}
	if t.maxSearchNodesTeamID != "" {
		attributes = append(attributes, nwslconv.ScenarioSearchNodeCountMaxTeamID(t.maxSearchNodesTeamID))
	}
	if t.maxStepsTeamID != "" {
		attributes = append(attributes, nwslconv.ScenarioEngineStepCountMaxTeamID(t.maxStepsTeamID))
	}

	stateCounts := map[scenarios.OpportunityState]int{}
	incomplete := 0
	for _, row := range rows {
		stateCounts[row.State]++
		if row.Incomplete() {
			incomplete++
		}
	}
	for _, state := range []scenarios.OpportunityState{
		scenarios.OpportunityAlreadyClinched,
		scenarios.OpportunityCanClinch,
		scenarios.OpportunityCannotClinch,
		scenarios.OpportunityTiebreakDependent,
		scenarios.OpportunityUnresolved,
	} {
		attributes = append(attributes, scenarioStateCount(state, stateCounts[state]))
	}
	return append(attributes, nwslconv.ScenarioResultIncompleteCount(incomplete))
}

func scenarioStateCount(state scenarios.OpportunityState, count int) attribute.KeyValue {
	switch state {
	case scenarios.OpportunityAlreadyClinched:
		return nwslconv.ScenarioResultStateAlreadyClinchedCount(count)
	case scenarios.OpportunityCanClinch:
		return nwslconv.ScenarioResultStateCanClinchCount(count)
	case scenarios.OpportunityCannotClinch:
		return nwslconv.ScenarioResultStateCannotClinchCount(count)
	case scenarios.OpportunityTiebreakDependent:
		return nwslconv.ScenarioResultStateTiebreakDependentCount(count)
	case scenarios.OpportunityUnresolved:
		return nwslconv.ScenarioResultStateUnresolvedCount(count)
	default:
		panic("unsupported scenario opportunity state " + state)
	}
}

func scenarioSearchDiagnosticsFor(values map[competition.AchievementID]scenarios.Result, work engine.Work) scenarioSearchDiagnostics {
	// The engine's step limit keeps every count far below the largest int.
	result := scenarioSearchDiagnostics{
		searchNodes: int(work.Visited), oracleCalls: int(work.Questions), oracleCacheHits: int(work.Remembered), // #nosec G115
		visitedComplete: int(work.VisitedComplete), steps: int(work.Steps), // #nosec G115
	}
	for _, value := range values {
		if value.TotalAssignments > result.assignments {
			result.assignments = value.TotalAssignments
		}
		result.certifiedAssignments += value.CertifiedAssignments
		result.unresolvedAssignments += value.UnresolvedAssignments
	}
	return result
}

func (r Refresher) calculate(ctx context.Context, teams []cache.Team, games []cache.Game, q cache.QualificationSnapshot) (result calculated, err error) {
	batchStarted := time.Now()
	calculation := calculationTelemetry{}
	span := trace.SpanFromContext(ctx)
	recordCalculationException := func(cause error, errorType string) error {
		return telemetry.RecordWarningWithType(ctx, span, cause, nwslconv.ErrorCodeScenarioRefresh, errorType)
	}
	span.SetAttributes(nwslconv.ScenarioInputTeamCount(len(teams)), nwslconv.ScenarioInputFixtureCount(len(games)), nwslconv.ScenarioCompletedFixtureCount(scenarioCompletedFixtures(games)), nwslconv.ScenarioRemainingFixtureCount(scenarioRemainingFixtures(games)), nwslconv.ScenarioAchievementIds(scenarioAchievementIDs(r.Rules.Achievements)))
	defer func() {
		span.SetAttributes(calculation.attributes(result.rows)...)
	}()
	season, err := qualification.Season(teams, games)
	if err != nil {
		return calculated{}, recordCalculationException(err, telemetry.ErrorTypeInvalidData)
	}
	scheduled, err := scheduledGames(games)
	if err != nil {
		return calculated{}, recordCalculationException(err, telemetry.ErrorTypeInvalidData)
	}
	slate, err := scenarios.DefineSlate(scheduled)
	if err != nil {
		return calculated{}, recordCalculationException(err, telemetry.ErrorTypeInvalidData)
	}
	span.SetAttributes(nwslconv.ScenarioSlateID(slate.ID), nwslconv.ScenarioSlateState(string(slate.State)), nwslconv.ScenarioSlateSource(string(slate.Source)), nwslconv.ScenarioSlateFixtureCount(len(slate.FixtureIDs)), nwslconv.ScenarioSlateReason(slate.Reason))
	baseline := map[string]cache.QualificationStatus{}
	for _, v := range q.Statuses {
		baseline[v.TeamID+"\x00"+string(v.Achievement)] = v
	}
	decisionDay := slate.DecisionDay(scheduled)
	rows := []cache.ScenarioResult{}
	completed := 0
	ach := r.Rules.Achievements
	teamIDs := season.TeamIDs()
	for _, teamID := range teamIDs {
		bases := make(map[competition.AchievementID]clinching.AchievementResult, len(ach))
		for _, a := range ach {
			b, ok := baseline[teamID+"\x00"+string(a.ID)]
			if !ok {
				return calculated{}, recordCalculationException(fmt.Errorf("qualification baseline missing for team %q achievement %q", teamID, a.ID), telemetry.ErrorTypeInvalidData)
			}
			bases[a.ID] = clinching.AchievementResult{TeamID: b.TeamID, Achievement: b.Achievement, TopK: b.TopK, Status: b.Status, Method: b.Method, Reason: b.Reason, NoHelp: b.NoHelp}
		}
		probeStarted := time.Now()
		searchAttributes := scenarioGenerateTeamAttributes(teamID, ach, games, slate)
		teamResults, work, generateErr := scenarios.Generate(ctx, scenarios.Request{Season: season, Slate: slate, TeamID: teamID, Achievements: ach, Baselines: bases, DecisionDay: decisionDay})
		finished := time.Now()
		duration := finished.Sub(probeStarted)
		calculation.recordTeamSearch(duration, teamID, teamResults, work)
		if generateErr != nil {
			generateErr = telemetry.ClassifyError(generateErr, telemetry.ErrorTypeCalculationFailure)
			telemetry.RecordCompletedWarningSpan(ctx, nwslconv.SpanScenarioGenerateTeam, probeStarted, finished, searchAttributes, generateErr, nwslconv.ErrorCodeScenarioGenerateTeam)
			return calculated{}, generateErr
		}
		if duration >= telemetry.SlowOperationThreshold {
			telemetry.RecordCompletedSpan(ctx, nwslconv.SpanScenarioGenerateTeam, probeStarted, finished, append(searchAttributes, scenarioResultAttributes(teamResults, work)...), nil, "")
		}
		for _, a := range ach {
			v := teamResults[a.ID]
			rows = append(rows, cache.ScenarioResult{Result: v})
			completed++
			r.report(Progress{Phase: "finished", TeamID: teamID, Achievement: a, Completed: completed, Total: len(teamIDs) * len(ach), Elapsed: duration, BatchElapsed: time.Since(batchStarted), State: v.State})
		}
	}

	sort.Slice(rows, func(i, j int) bool {
		if rows[i].TeamID == rows[j].TeamID {
			return rows[i].Achievement < rows[j].Achievement
		}
		return rows[i].TeamID < rows[j].TeamID
	})
	return calculated{slate: slate, rows: rows}, nil
}

// scheduledGames converts cached games, with their kickoffs and matchdays,
// for slate definition.
func scheduledGames(games []cache.Game) ([]scenarios.ScheduledGame, error) {
	scheduled := make([]scenarios.ScheduledGame, 0, len(games))
	for _, g := range games {
		kickoff, err := fixtures.ParseKickoff(g.KickoffUTC)
		if err != nil {
			return nil, err
		}
		game := scenarios.ScheduledGame{ID: g.ASAID, Status: g.Status, HomeTeamID: g.HomeTeamID, AwayTeamID: g.AwayTeamID, KickoffUTC: kickoff}
		if g.HomeScore.Valid {
			score := int(g.HomeScore.Int64)
			game.HomeScore = &score
		}
		if g.AwayScore.Valid {
			score := int(g.AwayScore.Int64)
			game.AwayScore = &score
		}
		if g.Matchday.Valid {
			matchday := int(g.Matchday.Int64)
			game.Matchday = &matchday
		}
		scheduled = append(scheduled, game)
	}
	return scheduled, nil
}

func scenarioGenerateTeamAttributes(teamID string, achievements []competition.Achievement, games []cache.Game, slate scenarios.Slate) []attribute.KeyValue {
	return []attribute.KeyValue{nwslconv.ScenarioTeamID(teamID), nwslconv.ScenarioAchievementIds(scenarioAchievementIDs(achievements)), nwslconv.ScenarioAchievementCount(len(achievements)), nwslconv.ScenarioCompletedFixtureCount(scenarioCompletedFixtures(games)), nwslconv.ScenarioRemainingFixtureCount(scenarioRemainingFixtures(games)), nwslconv.ScenarioSlateState(string(slate.State)), nwslconv.ScenarioSlateSource(string(slate.Source)), nwslconv.ScenarioSlateFixtureCount(len(slate.FixtureIDs))}
}

func scenarioCalculationOutcome(recalculated bool, err error) string {
	if err != nil {
		return nwslconv.ScenarioOutcomeFailure
	}
	if recalculated {
		return nwslconv.ScenarioOutcomeRecalculated
	}
	return nwslconv.ScenarioOutcomeCurrent
}

func scenarioCompletedFixtures(games []cache.Game) int {
	count := 0
	for _, game := range games {
		if game.Status == fixtures.CompletedStatus {
			count++
		}
	}
	return count
}

func scenarioRemainingFixtures(games []cache.Game) int {
	count := 0
	for _, game := range games {
		if game.Status == fixtures.PreMatchStatus {
			count++
		}
	}
	return count
}

func scenarioAchievementIDs(values []competition.Achievement) []string {
	ids := make([]string, 0, len(values))
	for _, value := range values {
		ids = append(ids, string(value.ID))
	}
	return ids
}

func scenarioResultAttributes(values map[competition.AchievementID]scenarios.Result, work engine.Work) []attribute.KeyValue {
	diagnostics := scenarioSearchDiagnosticsFor(values, work)
	return []attribute.KeyValue{nwslconv.ScenarioAssignmentCount(diagnostics.assignments), nwslconv.ScenarioCertifiedAssignmentCount(diagnostics.certifiedAssignments), nwslconv.ScenarioUnresolvedAssignmentCount(diagnostics.unresolvedAssignments), nwslconv.ScenarioSearchNodeCount(diagnostics.searchNodes), nwslconv.ScenarioOracleCallCount(diagnostics.oracleCalls), nwslconv.ScenarioOracleCacheHitCount(diagnostics.oracleCacheHits), nwslconv.ScenarioVisitedCompleteCount(diagnostics.visitedComplete), nwslconv.ScenarioEngineStepCount(diagnostics.steps)}
}

func (r Refresher) report(value Progress) {
	if r.Progress != nil {
		r.Progress(value)
	}
}
