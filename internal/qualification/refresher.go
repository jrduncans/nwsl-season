// Package qualification calculates and persists one complete qualification
// batch after a fixture cache refresh.
package qualification

import (
	"context"
	"errors"
	"fmt"
	"slices"
	"sort"
	"strings"
	"time"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/clinching"
	"github.com/jrduncans/nwsl-season/internal/competition"
	"github.com/jrduncans/nwsl-season/internal/engine"
	"github.com/jrduncans/nwsl-season/internal/fixtures"
	"github.com/jrduncans/nwsl-season/internal/standings"
	"github.com/jrduncans/nwsl-season/internal/telemetry"
	"github.com/jrduncans/nwsl-season/internal/telemetry/nwslconv"
	"go.opentelemetry.io/otel/attribute"
	"go.opentelemetry.io/otel/trace"
)

type Store interface {
	QualificationForSnapshot(context.Context, string, string) (cache.QualificationSnapshot, bool, error)
	ReplaceQualification(context.Context, cache.QualificationRun, []cache.QualificationStatus) (cache.QualificationSnapshot, error)
	RecordQualificationFailure(context.Context, cache.QualificationRun, error) error
}
type Refresher struct {
	Store    Store
	Rules    competition.Rules
	Progress func(Progress)
}

// Progress reports one season outcome's status. Callers can use it for
// operational telemetry without coupling this package to a logger.
type Progress struct {
	Phase        string
	TeamID       string
	Achievement  competition.Achievement
	Completed    int
	Total        int
	Elapsed      time.Duration
	BatchElapsed time.Duration
	Status       clinching.Status
	Method       clinching.ProofMethod
	NoHelpState  clinching.NoHelpState
}

// calculationTelemetry keeps loop-level work on qualification.refresh. A team's
// own span is kept only when it is slow enough to matter in the waterfall or
// fails.
type calculationTelemetry struct {
	statusChecks, slow    int
	duration, maxDuration time.Duration
	slowestTeamID         string
	steps, maxSteps       uint64
	maxStepsTeamID        string
	questions, remembered uint64
}

func (t *calculationTelemetry) record(duration time.Duration, teamID string, outcomes int, work engine.Work) {
	t.statusChecks += outcomes
	t.duration += duration
	if duration >= telemetry.SlowOperationThreshold {
		t.slow++
	}
	if duration > t.maxDuration {
		t.maxDuration, t.slowestTeamID = duration, teamID
	}
	if work.Steps > t.maxSteps {
		t.maxSteps, t.maxStepsTeamID = work.Steps, teamID
	}
	t.steps += work.Steps
	t.questions += work.Questions
	t.remembered += work.Remembered
}

func (t calculationTelemetry) attributes(statuses []cache.QualificationStatus) []attribute.KeyValue {
	attributes := []attribute.KeyValue{
		nwslconv.QualificationStatusCheckCount(t.statusChecks),
		nwslconv.QualificationStatusProofDurationTotalMs(float64(t.duration) / float64(time.Millisecond)),
		nwslconv.QualificationStatusProofDurationMaxMs(float64(t.maxDuration) / float64(time.Millisecond)),
		nwslconv.QualificationStatusProofSlowCount(t.slow),
		nwslconv.QualificationEngineStepCountTotal(count(t.steps)),
		nwslconv.QualificationEngineStepCountMax(count(t.maxSteps)),
		nwslconv.QualificationOracleCallCountTotal(count(t.questions)),
		nwslconv.QualificationOracleCacheHitCountTotal(count(t.remembered)),
	}
	if t.maxDuration > 0 {
		attributes = append(attributes, nwslconv.QualificationStatusProofSlowestTeamID(t.slowestTeamID))
	}
	if t.maxSteps > 0 {
		attributes = append(attributes, nwslconv.QualificationEngineStepCountMaxTeamID(t.maxStepsTeamID))
	}

	statusCounts := map[clinching.Status]int{}
	methodCounts := map[clinching.ProofMethod]int{}
	noHelpCounts := map[clinching.NoHelpState]int{}
	for _, status := range statuses {
		statusCounts[status.Status]++
		methodCounts[status.Method]++
		noHelpCounts[status.NoHelp.State]++
	}
	for _, status := range []clinching.Status{clinching.Clinched, clinching.NotClinched, clinching.Unresolved} {
		attributes = append(attributes, qualificationStatusCount(status, statusCounts[status]))
	}
	for _, method := range []clinching.ProofMethod{
		clinching.ProofCheapBound,
		clinching.ProofPointsOptimization,
		clinching.ProofAccessibleTiebreak,
		clinching.ProofMissingDisciplinary,
		clinching.ProofUnprovedScoreTiebreak,
		clinching.ProofIncompleteSchedule,
	} {
		attributes = append(attributes, qualificationMethodCount(method, methodCounts[method]))
	}
	for _, state := range []clinching.NoHelpState{
		clinching.NoHelpNotApplicable,
		clinching.NoHelpGuaranteed,
		clinching.NoHelpImpossible,
		clinching.NoHelpUnresolved,
	} {
		attributes = append(attributes, qualificationNoHelpCount(state, noHelpCounts[state]))
	}
	return attributes
}

// count converts an engine count for telemetry. The engine's step limit keeps
// every count far below the largest int.
func count(value uint64) int { return int(value) } // #nosec G115

func qualificationStatusCount(status clinching.Status, count int) attribute.KeyValue {
	switch status {
	case clinching.Clinched:
		return nwslconv.QualificationResultStatusClinchedCount(count)
	case clinching.NotClinched:
		return nwslconv.QualificationResultStatusNotClinchedCount(count)
	case clinching.Unresolved:
		return nwslconv.QualificationResultStatusUnresolvedCount(count)
	default:
		panic("unsupported qualification status " + status)
	}
}

func qualificationMethodCount(method clinching.ProofMethod, count int) attribute.KeyValue {
	switch method {
	case clinching.ProofCheapBound:
		return nwslconv.QualificationResultMethodCheapBoundCount(count)
	case clinching.ProofPointsOptimization:
		return nwslconv.QualificationResultMethodPointsOptimizationCount(count)
	case clinching.ProofAccessibleTiebreak:
		return nwslconv.QualificationResultMethodAccessibleTiebreakCount(count)
	case clinching.ProofMissingDisciplinary:
		return nwslconv.QualificationResultMethodMissingDisciplinaryRuleCount(count)
	case clinching.ProofUnprovedScoreTiebreak:
		return nwslconv.QualificationResultMethodUnprovedScoreTiebreakCount(count)
	case clinching.ProofIncompleteSchedule:
		return nwslconv.QualificationResultMethodIncompleteScheduleCount(count)
	default:
		panic("unsupported qualification proof method " + method)
	}
}

func qualificationNoHelpCount(state clinching.NoHelpState, count int) attribute.KeyValue {
	switch state {
	case clinching.NoHelpNotApplicable:
		return nwslconv.QualificationResultNoHelpNotApplicableCount(count)
	case clinching.NoHelpGuaranteed:
		return nwslconv.QualificationResultNoHelpGuaranteedCount(count)
	case clinching.NoHelpImpossible:
		return nwslconv.QualificationResultNoHelpImpossibleCount(count)
	case clinching.NoHelpUnresolved:
		return nwslconv.QualificationResultNoHelpUnresolvedCount(count)
	default:
		panic("unsupported qualification no-help state " + state)
	}
}

func (r Refresher) Refresh(ctx context.Context, syncRun cache.SyncRun, teams []cache.Team, games []cache.Game, force bool) (result cache.DerivedRefreshResult, err error) {
	parentSpan := trace.SpanFromContext(ctx)
	recordDecisionException := func(cause error, errorType string) error {
		return telemetry.RecordWarningWithType(ctx, parentSpan, cause, nwslconv.ErrorCodeQualificationRefresh, errorType)
	}
	if r.Store == nil {
		return result, recordDecisionException(fmt.Errorf("qualification store is required"), telemetry.ErrorTypeInvalidArgument)
	}
	if err := r.Rules.Validate(); err != nil {
		return result, recordDecisionException(err, telemetry.ErrorTypeInvalidArgument)
	}
	if syncRun.FixtureSnapshotID == "" {
		return result, recordDecisionException(fmt.Errorf("fixture snapshot ID is required"), telemetry.ErrorTypeInvalidArgument)
	}
	snapshot, ok, err := r.Store.QualificationForSnapshot(ctx, syncRun.FixtureSnapshotID, r.Rules.Version)
	if err != nil {
		return result, recordDecisionException(err, telemetry.ErrorTypeStorageFailure)
	}
	result.SnapshotChecked = true
	result.SnapshotFound = ok
	result.RulesVersion = r.Rules.Version
	refreshReason := "snapshot_missing"
	if force {
		refreshReason = "forced"
	} else if ok {
		retryKickoffOrder := shouldRetryKickoffOrder(snapshot, games)
		retryComputeBudget := shouldRetryComputeBudget(snapshot)
		switch {
		case retryKickoffOrder && retryComputeBudget:
			refreshReason = "kickoff_order_and_compute_budget_retry"
		case retryKickoffOrder:
			refreshReason = "kickoff_order_retry"
		case retryComputeBudget:
			refreshReason = "compute_budget_retry"
		default:
			result.Reason = "snapshot_current"
			return result, nil
		}
	}
	result.Recalculated = true
	result.Required = true
	result.Reason = refreshReason
	ctx, span := telemetry.Tracer().Start(ctx, nwslconv.SpanQualificationRefresh, trace.WithSpanKind(trace.SpanKindInternal),
		trace.WithAttributes(nwslconv.SeasonName(syncRun.Season), nwslconv.Stage(syncRun.Stage), nwslconv.CacheFixtureSnapshotID(syncRun.FixtureSnapshotID), nwslconv.QualificationTeamCount(len(teams)), nwslconv.QualificationFixtureCount(len(games)), nwslconv.QualificationForced(force), nwslconv.QualificationRefreshReason(refreshReason)),
	)
	recordRefreshException := func(cause error, errorType string) error {
		return telemetry.RecordWarningWithType(ctx, span, cause, nwslconv.ErrorCodeQualificationRefresh, errorType)
	}
	defer func() {
		span.SetAttributes(nwslconv.QualificationRecalculated(result.Recalculated), nwslconv.QualificationOutcome(calculationOutcome(result.Recalculated, err)))
		if err != nil {
			err = telemetry.MarkWarning(span, err)
		}
		span.End()
	}()
	run := cache.QualificationRun{FixtureSnapshotID: syncRun.FixtureSnapshotID, SourceSyncRunID: syncRun.ID, Season: syncRun.Season, Stage: syncRun.Stage, RulesVersion: r.Rules.Version, StartedAt: time.Now().UTC(), ExpectedStatuses: r.Rules.ExpectedTeams * len(r.Rules.Achievements), WrittenStatuses: r.Rules.ExpectedTeams * len(r.Rules.Achievements)}
	values, err := r.calculate(ctx, teams, games)
	// A shutdown is not a failure of this snapshot's calculation.
	if cancelErr := ctx.Err(); errors.Is(cancelErr, context.Canceled) {
		return result, cancelErr
	}
	if err != nil {
		_ = r.Store.RecordQualificationFailure(context.Background(), run, err)
		return result, err
	}
	_, err = r.Store.ReplaceQualification(context.Background(), run, values)
	if err != nil {
		err = recordRefreshException(err, telemetry.ErrorTypeStorageFailure)
		_ = r.Store.RecordQualificationFailure(context.Background(), run, err)
		return result, err
	}
	return result, nil
}

// Older batches could be marked complete after the refresher rejected ASA's
// legacy "YYYY-MM-DD HH:MM:SS UTC" timestamp form. Once the parser accepts the
// current schedule, retry that narrowly identified batch instead of treating
// its unresolved rows as a valid prerequisite forever.
func shouldRetryKickoffOrder(snapshot cache.QualificationSnapshot, games []cache.Game) bool {
	if len(snapshot.Statuses) == 0 {
		return false
	}
	for _, status := range snapshot.Statuses {
		if status.Method != clinching.ProofIncompleteSchedule || status.Reason != "fixture kickoff order is invalid" {
			return false
		}
	}
	_, err := fixtureOrder(games)
	return err == nil
}

// Batches stored before the season engine could run out of time and leave rows
// unresolved. The engine settles them, so calculate such a batch again.
func shouldRetryComputeBudget(snapshot cache.QualificationSnapshot) bool {
	for _, status := range snapshot.Statuses {
		if status.Method == clinching.ProofComputeBudget ||
			(status.NoHelp.State == clinching.NoHelpUnresolved && status.NoHelp.Reason == "calculation budget exhausted") {
			return true
		}
	}
	return false
}
func (r Refresher) calculate(ctx context.Context, teams []cache.Team, games []cache.Game) (statuses []cache.QualificationStatus, err error) {
	batchStarted := time.Now()
	calculation := calculationTelemetry{}
	span := trace.SpanFromContext(ctx)
	recordCalculationException := func(cause error, errorType string) error {
		return telemetry.RecordWarningWithType(ctx, span, cause, nwslconv.ErrorCodeQualificationRefresh, errorType)
	}
	span.SetAttributes(nwslconv.QualificationInputTeamCount(len(teams)), nwslconv.QualificationInputFixtureCount(len(games)), nwslconv.QualificationCompletedFixtureCount(completedFixtures(games)), nwslconv.QualificationRemainingFixtureCount(remainingFixtures(games)), nwslconv.QualificationAchievementIds(achievementIDs(r.Rules.Achievements)))
	defer func() {
		span.SetAttributes(calculation.attributes(statuses)...)
	}()
	domainTeams, domainGames, err := participants(teams, games)
	if err != nil {
		return nil, recordCalculationException(err, telemetry.ErrorTypeInvalidData)
	}
	if !completeInventory(r.Rules, domainTeams, domainGames) || !safeFixtureStates(games) {
		return unresolvedRows(domainTeams, r.Rules, clinching.ProofIncompleteSchedule, "fixture inventory is incomplete"), nil
	}
	if _, err := fixtureOrder(games); err != nil {
		return unresolvedRows(domainTeams, r.Rules, clinching.ProofIncompleteSchedule, "fixture kickoff order is invalid"), nil
	}
	season, err := Season(teams, games)
	if err != nil {
		return nil, recordCalculationException(err, telemetry.ErrorTypeInvalidData)
	}
	total := len(domainTeams) * len(r.Rules.Achievements)
	for _, team := range domainTeams {
		started := time.Now()
		values, work, statusErr := season.Statuses(ctx, team.ID, r.Rules.Achievements)
		finished := time.Now()
		duration := finished.Sub(started)
		calculation.record(duration, team.ID, len(r.Rules.Achievements), work)
		if statusErr != nil {
			statusErr = telemetry.ClassifyError(statusErr, telemetry.ErrorTypeCalculationFailure)
			telemetry.RecordCompletedWarningSpan(ctx, nwslconv.SpanQualificationStatusProof, started, finished, qualificationStatusProofAttributes(team.ID, r.Rules.Achievements, games), statusErr, nwslconv.ErrorCodeQualificationStatusProof)
			return nil, statusErr
		}
		if duration >= telemetry.SlowOperationThreshold {
			attributes := append(qualificationStatusProofAttributes(team.ID, r.Rules.Achievements, games), nwslconv.QualificationEngineStepCount(count(work.Steps)), nwslconv.QualificationOracleCallCount(count(work.Questions)), nwslconv.QualificationOracleCacheHitCount(count(work.Remembered)))
			telemetry.RecordCompletedSpan(ctx, nwslconv.SpanQualificationStatusProof, started, finished, attributes, nil, "")
		}
		for i, value := range values {
			statuses = append(statuses, toCache(value))
			r.report(Progress{Phase: "finished", TeamID: team.ID, Achievement: r.Rules.Achievements[i], Completed: len(statuses), Total: total, Elapsed: duration, BatchElapsed: time.Since(batchStarted), Status: value.Status, Method: value.Method, NoHelpState: value.NoHelp.State})
		}
	}
	return statuses, nil
}

// Season is a cached season as the engine takes it. Its teams are the ones
// with matches, since the cache's team table spans seasons and has former clubs.
func Season(teams []cache.Team, games []cache.Game) (*clinching.Season, error) {
	domainTeams, domainGames, err := participants(teams, games)
	if err != nil {
		return nil, err
	}
	order, err := fixtureOrder(games)
	if err != nil {
		return nil, err
	}
	return clinching.NewSeason(domainTeams, domainGames, order)
}

// participants returns the teams with matches, sorted by ID, and the matches.
func participants(teams []cache.Team, games []cache.Game) ([]standings.Team, []standings.Game, error) {
	byID := map[string]cache.Team{}
	for _, t := range teams {
		byID[t.ASAID] = t
	}
	domainTeams := []standings.Team{}
	domainGames := make([]standings.Game, 0, len(games))
	seen := map[string]bool{}
	for _, g := range games {
		for _, id := range []string{g.HomeTeamID, g.AwayTeamID} {
			if seen[id] {
				continue
			}
			seen[id] = true
			t, ok := byID[id]
			if !ok {
				return nil, nil, fmt.Errorf("fixture references missing team %q", id)
			}
			domainTeams = append(domainTeams, standings.Team{ID: t.ASAID, Name: t.Name, ShortName: t.ShortName, Abbreviation: t.Abbreviation})
		}
		d := standings.Game{ID: g.ASAID, Status: g.Status, HomeTeamID: g.HomeTeamID, AwayTeamID: g.AwayTeamID}
		if g.HomeScore.Valid {
			d.HomeScore = new(int(g.HomeScore.Int64))
		}
		if g.AwayScore.Valid {
			d.AwayScore = new(int(g.AwayScore.Int64))
		}
		domainGames = append(domainGames, d)
	}
	slices.SortFunc(domainTeams, func(a, b standings.Team) int { return strings.Compare(a.ID, b.ID) })
	return domainTeams, domainGames, nil
}

func qualificationStatusProofAttributes(teamID string, achievements []competition.Achievement, games []cache.Game) []attribute.KeyValue {
	return []attribute.KeyValue{nwslconv.QualificationTeamID(teamID), nwslconv.QualificationAchievementIds(achievementIDs(achievements)), nwslconv.QualificationAchievementCount(len(achievements)), nwslconv.QualificationCompletedFixtureCount(completedFixtures(games)), nwslconv.QualificationRemainingFixtureCount(remainingFixtures(games))}
}

func calculationOutcome(recalculated bool, err error) string {
	if err != nil {
		return nwslconv.QualificationOutcomeFailure
	}
	if recalculated {
		return nwslconv.QualificationOutcomeRecalculated
	}
	return nwslconv.QualificationOutcomeCurrent
}

func completedFixtures(games []cache.Game) int {
	count := 0
	for _, game := range games {
		if game.Status == fixtures.CompletedStatus {
			count++
		}
	}
	return count
}

func remainingFixtures(games []cache.Game) int {
	count := 0
	for _, game := range games {
		if game.Status == fixtures.PreMatchStatus {
			count++
		}
	}
	return count
}

func achievementIDs(values []competition.Achievement) []string {
	ids := make([]string, 0, len(values))
	for _, value := range values {
		ids = append(ids, string(value.ID))
	}
	return ids
}

func (r Refresher) report(value Progress) {
	if r.Progress != nil {
		r.Progress(value)
	}
}
func safeFixtureStates(games []cache.Game) bool {
	for _, g := range games {
		switch g.Status {
		case fixtures.CompletedStatus:
			if !g.HomeScore.Valid || !g.AwayScore.Valid {
				return false
			}
		case fixtures.PreMatchStatus:
			if g.HomeScore.Valid || g.AwayScore.Valid {
				return false
			}
		default:
			return false
		}
	}
	return true
}
func completeInventory(r competition.Rules, teams []standings.Team, games []standings.Game) bool {
	if len(teams) != r.ExpectedTeams || len(games) != r.ExpectedTeams*r.GamesPerTeam/2 {
		return false
	}
	n := map[string]int{}
	directed := map[[2]string]int{}
	for _, g := range games {
		n[g.HomeTeamID]++
		n[g.AwayTeamID]++
		directed[[2]string{g.HomeTeamID, g.AwayTeamID}]++
	}
	for _, t := range teams {
		if n[t.ID] != r.GamesPerTeam {
			return false
		}
	}
	// A 2*(N-1)-game format is a double round robin: every pair must appear
	// once in each direction. Per-team degree alone cannot detect a duplicated
	// matchup that replaces two other scheduled fixtures.
	if r.GamesPerTeam == 2*(r.ExpectedTeams-1) {
		for _, home := range teams {
			for _, away := range teams {
				if home.ID != away.ID && directed[[2]string{home.ID, away.ID}] != 1 {
					return false
				}
			}
		}
	}
	return true
}
func fixtureOrder(games []cache.Game) ([]string, error) {
	pending := []cache.Game{}
	for _, g := range games {
		if g.Status == fixtures.PreMatchStatus {
			if _, err := fixtures.ParseKickoff(g.KickoffUTC); err != nil {
				return nil, err
			}
			pending = append(pending, g)
		}
	}
	sort.Slice(pending, func(i, j int) bool {
		a, _ := fixtures.ParseKickoff(pending[i].KickoffUTC)
		b, _ := fixtures.ParseKickoff(pending[j].KickoffUTC)
		if a.Equal(b) {
			return pending[i].ASAID < pending[j].ASAID
		}
		return a.Before(b)
	})
	out := make([]string, len(pending))
	for i, g := range pending {
		out[i] = g.ASAID
	}
	return out, nil
}

func unresolvedRows(teams []standings.Team, r competition.Rules, m clinching.ProofMethod, reason string) []cache.QualificationStatus {
	out := []cache.QualificationStatus{}
	for _, t := range teams {
		for _, a := range r.Achievements {
			out = append(out, unresolved(t.ID, a, m, reason))
		}
	}
	return out
}
func unresolved(team string, a competition.Achievement, m clinching.ProofMethod, reason string) cache.QualificationStatus {
	return cache.QualificationStatus{TeamID: team, Achievement: a.ID, TopK: a.TopK, Status: clinching.Unresolved, Method: m, Reason: reason, StrictlyAhead: clinching.CountEvidence{Value: 0, Kind: "lower_bound"}, AtLeastLevel: clinching.CountEvidence{Value: 0, Kind: "lower_bound"}, NoHelp: clinching.NoHelpPath{State: clinching.NoHelpUnresolved, FixtureIDs: []string{}, Reason: reason}}
}
func toCache(v clinching.AchievementResult) cache.QualificationStatus {
	return cache.QualificationStatus{TeamID: v.TeamID, Achievement: v.Achievement, TopK: v.TopK, Status: v.Status, Method: v.Method, Reason: v.Reason, StrictlyAhead: v.StrictlyAhead, AtLeastLevel: v.AtLeastLevel, NoHelp: v.NoHelp}
}
