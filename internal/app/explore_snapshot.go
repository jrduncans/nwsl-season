package app

import (
	"context"
	"errors"
	"fmt"
	"net/http"
	"sync"
	"time"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/history"
	"github.com/jrduncans/nwsl-season/internal/lifetime"
	"github.com/jrduncans/nwsl-season/internal/telemetry"
	"github.com/jrduncans/nwsl-season/internal/telemetry/nwslconv"
	"go.opentelemetry.io/otel/trace"
)

// exploreSnapshotMaxAge is how old a snapshot built without an archive
// revision gets before the next request starts a background rebuild; that
// request and any during the rebuild still get the old one. The scheduler
// refreshes the snapshot whenever a sync changes stored rows
// (rebuildArchiveCaches), and a request that finds rows another process
// changed (archiveRevision) starts a rebuild at once. A snapshot with a
// revision therefore never expires. One without, from a store that records
// none or before any change is recorded, can't be compared, so it expires.
const exploreSnapshotMaxAge = 15 * time.Minute

// exploreSnapshot is everything Explore derives from the archive alone,
// built once per archive change and shared by every Explore request. Requests
// must treat it as read-only: copy a slice before sorting, appending to or
// assigning into it (TestExploreRequestsLeaveSnapshotUnchanged).
type exploreSnapshot struct {
	archive   []cache.HistoricalSeason
	summaries byBasis[[]history.SeasonScoring]
	home      byBasis[[]history.SeasonHomeAdvantage]
	// teams are each basis's team seasons before forecast benchmarks, with
	// MatchRefs linked into h2h.
	teams byBasis[exploreTeamSeasonList]
	// teamSeasons are Team-seasons' records on each basis; points always
	// keep all-shots eligibility.
	teamSeasons byBasis[[]history.TeamSeason]
	parity      []history.SeasonParity
	thresholds  []history.SeasonThresholds
	// playoffLines are the recorded playoff lines every teams view draws.
	playoffLines map[string]explorePlayoffLineTeams
	// h2h is Head to head's match list, with opponent factors from both
	// bases' team seasons.
	h2h       exploreHeadToHeadPayload
	teamPaths exploreTeamPaths
	builtAt   time.Time
	// revision is the store's archive revision, read before the archive.
	revision int64

	// parts caches encoded payloads. See exploreSnapshot.part.
	partsMu sync.Mutex
	parts   map[exploreDataPartKey]*exploreSnapshotPart
}

// byBasis holds one value for each scoring basis.
type byBasis[T any] struct {
	all, nonPenalty T
}

// on is the value for basis.
func (b byBasis[T]) on(basis history.ScoringBasis) T {
	if basis.ExcludesPenalties() {
		return b.nonPenalty
	}
	return b.all
}

func (b *byBasis[T]) set(basis history.ScoringBasis, value T) {
	if basis.ExcludesPenalties() {
		b.nonPenalty = value
	} else {
		b.all = value
	}
}

// exploreBases are the scoring bases Explore builds, all shots first.
var exploreBases = []history.ScoringBasis{history.AllShots, history.NonPenalty}

// exploreDataPartKey names an encoded payload: its part and, for a basis
// part, its forecast variant (exploreForecastVariant).
type exploreDataPartKey struct {
	part, variant string
}

// maxExploreSnapshotParts bounds the encodings one snapshot keeps; past it,
// payloads are encoded on every request.
const maxExploreSnapshotParts = 32

var (
	errNoHistoricalStore  = errors.New("store does not provide historical regular seasons")
	errExploreArchiveLoad = errors.New("load historical regular seasons")
)

// exploreSnapshotFailure is the response to a failed exploreSnapshot: its
// status, the message a visitor sees and the classified cause.
func exploreSnapshotFailure(err error) (status int, message string, cause error) {
	switch {
	case errors.Is(err, errNoHistoricalStore):
		return http.StatusServiceUnavailable, "The local archive cannot provide historical scoring data.", telemetry.ClassifyError(err, telemetry.ErrorTypeInvalidArgument)
	case errors.Is(err, errExploreArchiveLoad):
		return http.StatusInternalServerError, "Historical scoring data could not be loaded.", telemetry.ClassifyError(err, telemetry.ErrorTypeStorageFailure)
	case errors.Is(err, context.Canceled), errors.Is(err, context.DeadlineExceeded):
		return http.StatusServiceUnavailable, "Historical scoring data could not be loaded.", telemetry.ClassifyError(err, telemetry.ErrorTypeTimeout)
	default:
		return http.StatusInternalServerError, "Historical scoring data could not be summarized.", telemetry.ClassifyError(err, telemetry.ErrorTypeCalculationFailure)
	}
}

// newExploreSnapshot derives the snapshot from one archive read.
func newExploreSnapshot(archive []cache.HistoricalSeason, now time.Time) (*exploreSnapshot, error) {
	s := &exploreSnapshot{archive: archive, teamPaths: newExploreTeamPaths(archive), builtAt: now, parts: map[exploreDataPartKey]*exploreSnapshotPart{}}
	all, err := history.SummarizeScoringBasis(archive, history.AllShots)
	if err != nil {
		return nil, fmt.Errorf("summarize historical scoring: %w", err)
	}
	// Parity, thresholds and playoff lines come from official results.
	s.parity = history.Parity(all)
	s.thresholds = history.Thresholds(all, archive)
	s.playoffLines = explorePlayoffLines(exploreThresholdRecords(s.thresholds))
	for _, basis := range exploreBases {
		summaries := all
		if basis.ExcludesPenalties() {
			if summaries, err = history.SummarizeScoringBasis(archive, basis); err != nil {
				return nil, fmt.Errorf("summarize historical scoring: %w", err)
			}
		}
		s.summaries.set(basis, summaries)
		s.home.set(basis, history.HomeAdvantage(summaries))
		s.teamSeasons.set(basis, history.TeamSeasons(all, summaries, archive))
		s.teams.set(basis, exploreTeamSeasonsFor(basis, summaries, archive, s.playoffLines))
	}
	// Head to head's opponent factors need both bases, so team matches link
	// into it once both are built.
	s.h2h = headToHeadPayload(s.summaries.all, s.summaries.nonPenalty, archive, exploreHistoryTeamOptions(s.teams.all.seasons))
	for _, list := range []exploreTeamSeasonList{s.teams.all, s.teams.nonPenalty} {
		if err := linkExploreTeamMatches(list.seasons, &s.h2h); err != nil {
			return nil, err
		}
	}
	return s, nil
}

// part returns the encoded payload for key, encoding it with build only the
// first time. Encodes for different keys run in parallel; requests for a key
// being encoded wait for that encode. A failed encode is dropped, so the next
// request tries again.
func (s *exploreSnapshot) part(key exploreDataPartKey, build func() (exploreDataPart, error)) (exploreDataPart, error) {
	s.partsMu.Lock()
	entry, ok := s.parts[key]
	if !ok {
		if len(s.parts) >= maxExploreSnapshotParts {
			s.partsMu.Unlock()
			return build()
		}
		entry = &exploreSnapshotPart{}
		s.parts[key] = entry
	}
	s.partsMu.Unlock()
	entry.once.Do(func() {
		// Left in place if build panics, so waiters don't get an empty part,
		// and the entry is dropped even then.
		entry.err = errExplorePartIncomplete
		defer func() {
			if entry.err != nil {
				s.dropPart(key, entry)
			}
		}()
		entry.part, entry.err = build()
	})
	if entry.err != nil {
		s.dropPart(key, entry)
	}
	return entry.part, entry.err
}

// dropPart removes a failed encoding, unless a newer one replaced it.
func (s *exploreSnapshot) dropPart(key exploreDataPartKey, entry *exploreSnapshotPart) {
	s.partsMu.Lock()
	if s.parts[key] == entry {
		delete(s.parts, key)
	}
	s.partsMu.Unlock()
}

// exploreSnapshotPart is one cached encoding, filled once.
type exploreSnapshotPart struct {
	once sync.Once
	part exploreDataPart
	err  error
}

var errExplorePartIncomplete = errors.New("encode explore data: encoding did not finish")

// exploreSnapshotBuildTimeout bounds one build, so a stuck archive read
// cannot hold the build slot, and with it every later rebuild, forever.
const exploreSnapshotBuildTimeout = 2 * time.Minute

// exploreSnapshotRetryDelay is how long after a failed build requests wait
// before starting another, so a lasting store failure under steady traffic
// costs one build (about 100 MB and a WARN) a minute, not one per request.
// A refresh never waits for it.
const exploreSnapshotRetryDelay = time.Minute

// exploreSnapshotBuilder reads the archive and derives a snapshot from it.
type exploreSnapshotBuilder func(context.Context) (*exploreSnapshot, error)

// exploreSnapshotCache holds the current snapshot and runs the builds that
// replace it, one at a time, so at most one build's working memory (about
// 100 MB) is live outside the Explore render slots. The zero value is ready
// to use.
type exploreSnapshotCache struct {
	mu       sync.Mutex
	snapshot *exploreSnapshot
	// building is the build in progress; nil when none is running.
	building *exploreSnapshotBuild
	// sequence numbers each build as it starts, before it reads the
	// archive, and installed is the number of the build that made snapshot.
	// A build installs its snapshot only when it started later, so an older
	// read never replaces a newer one.
	sequence, installed uint64
	// failure is the last build's error, and retryAt when a request may
	// start another build after it; both are cleared by a successful build.
	failure error
	retryAt time.Time
}

// exploreSnapshotBuild is one build. err is set before done closes.
type exploreSnapshotBuild struct {
	done      chan struct{}
	sequence  uint64
	startedAt time.Time
	// fallback is whether a snapshot was already serving when it started.
	fallback bool
	// waiters counts the requests waiting for it, which fail with it.
	waiters int
	err     error
}

// get returns the current snapshot. A request never builds one itself:
//   - When the snapshot has expired, it is served while a build replaces it
//     in the background.
//   - When there is none, the request waits for the build, but that build is
//     detached from the request, so a client that goes away stops waiting
//     without canceling it.
//
// For exploreSnapshotRetryDelay after a failed build, requests start no new
// one: they get the expired snapshot, or with none the build's error.
func (c *exploreSnapshotCache) get(ctx context.Context, now time.Time, build exploreSnapshotBuilder) (*exploreSnapshot, error) {
	c.mu.Lock()
	retrying := c.failure != nil && now.Before(c.retryAt)
	if current := c.snapshot; current != nil {
		if current.revision == 0 && now.Sub(current.builtAt) >= exploreSnapshotMaxAge && c.building == nil && !retrying {
			c.startDetachedLocked(ctx, now, build)
		}
		c.mu.Unlock()
		return current, nil
	}
	b := c.building
	if b == nil {
		if retrying {
			err := c.failure
			c.mu.Unlock()
			return nil, err
		}
		b = c.startDetachedLocked(ctx, now, build)
	}
	b.waiters++
	c.mu.Unlock()
	select {
	case <-b.done:
	case <-ctx.Done():
		c.mu.Lock()
		b.waiters--
		c.mu.Unlock()
		return nil, ctx.Err()
	}
	c.mu.Lock()
	current := c.snapshot
	c.mu.Unlock()
	switch {
	case current != nil:
		return current, nil
	case b.err != nil:
		return nil, b.err
	default:
		return nil, errors.New("build explore snapshot: no snapshot was installed")
	}
}

// rebuild starts a background build for a request that found cached data
// behind the store, unless one is running or the last one just failed. A
// running build may have read the archive before the change; a later request
// then starts another.
func (c *exploreSnapshotCache) rebuild(ctx context.Context, now time.Time, build exploreSnapshotBuilder) {
	c.mu.Lock()
	defer c.mu.Unlock()
	if c.building == nil && (c.failure == nil || !now.Before(c.retryAt)) {
		c.startDetachedLocked(ctx, now, build)
	}
}

// refresh builds a snapshot from a fresh archive read and installs it. It
// waits for a build already running, which may have read the archive before
// the change that prompted the refresh, and then starts its own.
func (c *exploreSnapshotCache) refresh(ctx context.Context, build exploreSnapshotBuilder) error {
	for {
		c.mu.Lock()
		running := c.building
		if running == nil {
			b := c.startLocked(time.Now())
			c.mu.Unlock()
			c.run(ctx, b, nwslconv.CacheExploreSnapshotTriggerRefresh, build)
			return b.err
		}
		c.mu.Unlock()
		select {
		case <-running.done:
		case <-ctx.Done():
			return ctx.Err()
		}
	}
}

func (c *exploreSnapshotCache) startLocked(now time.Time) *exploreSnapshotBuild {
	c.sequence++
	b := &exploreSnapshotBuild{done: make(chan struct{}), sequence: c.sequence, startedAt: now, fallback: c.snapshot != nil}
	c.building = b
	return b
}

// startDetachedLocked starts a request-triggered build that keeps the
// request's values, including its trace, but not its cancellation.
func (c *exploreSnapshotCache) startDetachedLocked(ctx context.Context, now time.Time, build exploreSnapshotBuilder) *exploreSnapshotBuild {
	b := c.startLocked(now)
	buildCtx, cancel := lifetime.Detach(ctx)
	go func() {
		defer cancel()
		c.run(buildCtx, b, nwslconv.CacheExploreSnapshotTriggerRequest, build)
	}()
	return b
}

// run runs build and installs its snapshot. It always finishes b, even when
// build panics, so no build can leave the cache waiting forever.
func (c *exploreSnapshotCache) run(parent context.Context, b *exploreSnapshotBuild, trigger string, build exploreSnapshotBuilder) {
	ctx, cancel := context.WithTimeout(parent, exploreSnapshotBuildTimeout)
	defer cancel()
	ctx, span := telemetry.Tracer().Start(ctx, nwslconv.SpanCacheExploreSnapshotBuild, trace.WithSpanKind(trace.SpanKindInternal),
		trace.WithAttributes(nwslconv.CacheExploreSnapshotTrigger(trigger)))
	var snapshot *exploreSnapshot
	var err error
	defer func() {
		if recovered := recover(); recovered != nil {
			snapshot, err = nil, fmt.Errorf("build explore snapshot: panic: %v", recovered)
		}
		if err != nil {
			c.mu.Lock()
			absorbed := b.fallback || b.waiters == 0
			c.mu.Unlock()
			err = recordExploreSnapshotBuildFailure(ctx, span, err, absorbed)
		}
		span.End()
		c.finish(b, snapshot, err)
	}()
	snapshot, err = build(ctx)
}

// recordExploreSnapshotBuildFailure logs a failed build at WARN when it is
// absorbed, because a previous snapshot keeps serving or no request is
// waiting for it, and at ERROR when the requests waiting for it fail. Those
// requests, and any that get the error during exploreSnapshotRetryDelay,
// mark their spans failed without logging it again.
func recordExploreSnapshotBuildFailure(ctx context.Context, span trace.Span, err error, absorbed bool) error {
	_, _, cause := exploreSnapshotFailure(err)
	if absorbed {
		return telemetry.RecordWarningWithType(ctx, span, cause, nwslconv.ErrorCodeCacheExploreSnapshotBuild, telemetry.ErrorTypeOther)
	}
	return telemetry.RecordErrorWithType(ctx, span, cause, nwslconv.ErrorCodeCacheExploreSnapshotBuild, telemetry.ErrorTypeOther)
}

func (c *exploreSnapshotCache) finish(b *exploreSnapshotBuild, snapshot *exploreSnapshot, err error) {
	c.mu.Lock()
	if err == nil && snapshot != nil && b.sequence > c.installed {
		c.snapshot, c.installed = snapshot, b.sequence
	}
	if err != nil {
		c.failure, c.retryAt = err, b.startedAt.Add(exploreSnapshotRetryDelay)
	} else {
		c.failure, c.retryAt = nil, time.Time{}
	}
	b.err = err
	if c.building == b {
		c.building = nil
	}
	c.mu.Unlock()
	close(b.done)
}

// exploreSnapshot returns the current Explore snapshot, reading the archive
// only when there is none, it has expired or the store has changed since it was
// built. A request that gets an outdated one, or can't tell, is degraded.
func (a *application) exploreSnapshot(ctx context.Context) (*exploreSnapshot, error) {
	store, ok := a.store.(historicalStore)
	if !ok {
		return nil, errNoHistoricalStore
	}
	// Read before the snapshot, so a build that finishes meanwhile is current.
	revision, revisionErr := a.archiveRevision(ctx)
	build := a.exploreSnapshotBuilder(store)
	snapshot, err := a.exploreCache.get(ctx, time.Now(), build)
	if err != nil {
		return nil, err
	}
	if snapshot.revision < revision {
		a.exploreCache.rebuild(ctx, time.Now(), build)
		markDegraded(ctx)
	}
	if revisionErr != nil {
		markDegraded(ctx)
	}
	return snapshot, nil
}

// exploreSnapshotBuilder reads the archive once and rebuilds both caches
// derived from it: the clinching pages' score history and Explore's
// snapshot, which it returns for exploreCache to install.
func (a *application) exploreSnapshotBuilder(store historicalStore) exploreSnapshotBuilder {
	return func(ctx context.Context) (*exploreSnapshot, error) {
		// Read first: a change made during the archive read then costs one
		// more build rather than going unnoticed.
		revisions, err := a.freshRevisions(ctx)
		if err != nil {
			return nil, fmt.Errorf("%w: %w", errExploreArchiveLoad, err)
		}
		revision := revisions.Archive
		archive, err := store.HistoricalRegularSeasons(ctx)
		if err != nil {
			return nil, fmt.Errorf("%w: %w", errExploreArchiveLoad, err)
		}
		a.historyCache.set(marginSeasons(archive), revision)
		snapshot, err := newExploreSnapshot(archive, time.Now())
		if err != nil {
			return nil, err
		}
		snapshot.revision = revision
		return snapshot, nil
	}
}
