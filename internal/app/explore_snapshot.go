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
	"github.com/jrduncans/nwsl-season/internal/telemetry"
)

// exploreSnapshotMaxAge bounds how long a snapshot serves without a refresh.
// The scheduler refreshes it whenever a sync changes stored rows
// (refreshArchive); this catches changes it cannot see, such as a cmd/sync
// run in another process.
const exploreSnapshotMaxAge = 15 * time.Minute

// exploreSnapshot is everything Explore derives from the archive alone,
// built once per archive change and shared by every Explore request. Requests
// must treat it as read-only: copy a slice before sorting, appending to or
// assigning into it (TestExploreRequestsLeaveSnapshotUnchanged).
type exploreSnapshot struct {
	archive []cache.HistoricalSeason
	// summaries, home and teams are indexed by basisIndex.
	summaries [2][]history.SeasonScoring
	home      [2][]history.SeasonHomeAdvantage
	// teams are each basis's team seasons before forecast benchmarks, with
	// MatchRefs linked into h2h.
	teams exploreTeamSeasonsBase
	// teamSeasons are Team-seasons' records on each basis; points always
	// keep all-shots eligibility.
	teamSeasons [2][]history.TeamSeason
	parity      []history.SeasonParity
	thresholds  []history.SeasonThresholds
	// playoffLines are the recorded playoff lines every teams view draws.
	playoffLines map[string]explorePlayoffLineTeams
	// h2h is Head to head's match list, with opponent factors from both
	// bases' team seasons.
	h2h       exploreHeadToHeadPayload
	teamPaths exploreTeamPaths
	builtAt   time.Time

	// parts caches encoded payloads. See exploreSnapshot.part.
	partsMu sync.Mutex
	parts   map[exploreDataPartKey]exploreDataPart
}

// exploreTeamSeasonsBase is each basis's archive-only team seasons, indexed
// by basisIndex.
type exploreTeamSeasonsBase [2]exploreTeamSeasonList

// exploreDataPartKey names an encoded payload: its part and, for a basis
// part, its forecast variant (exploreForecastVariant).
type exploreDataPartKey struct {
	part, variant string
}

// maxExploreSnapshotParts bounds the encodings one snapshot keeps; past it,
// payloads are encoded on every request.
const maxExploreSnapshotParts = 32

func basisIndex(basis history.ScoringBasis) int {
	if basis.ExcludesPenalties() {
		return 1
	}
	return 0
}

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
	s := &exploreSnapshot{archive: archive, teamPaths: newExploreTeamPaths(archive), builtAt: now, parts: map[exploreDataPartKey]exploreDataPart{}}
	for _, basis := range []history.ScoringBasis{history.AllShots, history.NonPenalty} {
		summaries, err := history.SummarizeScoringBasis(archive, basis)
		if err != nil {
			return nil, fmt.Errorf("summarize historical scoring: %w", err)
		}
		s.summaries[basisIndex(basis)] = summaries
		s.home[basisIndex(basis)] = history.HomeAdvantage(summaries)
	}
	all, np := s.summaries[0], s.summaries[1]
	s.teamSeasons = [2][]history.TeamSeason{history.TeamSeasons(all, all, archive), history.TeamSeasons(all, np, archive)}
	s.parity = history.Parity(all)
	s.thresholds = history.Thresholds(all, archive)
	s.playoffLines = explorePlayoffLines(exploreThresholdRecords(s.thresholds))
	for _, basis := range []history.ScoringBasis{history.AllShots, history.NonPenalty} {
		s.teams[basisIndex(basis)] = exploreTeamSeasonsFor(basis, s.summaries[basisIndex(basis)], archive, s.playoffLines)
	}
	s.h2h = headToHeadPayload(all, np, archive, exploreHistoryTeamOptions(s.teams[0].seasons))
	for _, list := range s.teams {
		if err := linkExploreTeamMatches(list.seasons, &s.h2h); err != nil {
			return nil, err
		}
	}
	return s, nil
}

// part returns the encoded payload for key, encoding it with build only the
// first time.
func (s *exploreSnapshot) part(key exploreDataPartKey, build func() (exploreDataPart, error)) (exploreDataPart, error) {
	s.partsMu.Lock()
	defer s.partsMu.Unlock()
	if part, ok := s.parts[key]; ok {
		return part, nil
	}
	part, err := build()
	if err == nil && len(s.parts) < maxExploreSnapshotParts {
		s.parts[key] = part
	}
	return part, err
}

// exploreSnapshotCache holds the current snapshot. The zero value is ready
// to use.
type exploreSnapshotCache struct {
	mu       sync.Mutex
	snapshot *exploreSnapshot
	// building is closed when the build in progress finishes; nil when none
	// is running.
	building chan struct{}
	// generation counts installed snapshots, so a slow build never replaces
	// a newer one.
	generation uint64
}

func (c *exploreSnapshotCache) set(s *exploreSnapshot) {
	c.mu.Lock()
	c.snapshot = s
	c.generation++
	c.mu.Unlock()
}

// get returns the current snapshot, building one with build when there is
// none or it is older than exploreSnapshotMaxAge. One request builds at a
// time: while a stale snapshot exists the others keep using it, and while
// there is none they wait for the build.
func (c *exploreSnapshotCache) get(ctx context.Context, now time.Time, build func(context.Context) (*exploreSnapshot, error)) (*exploreSnapshot, error) {
	for {
		c.mu.Lock()
		current, building := c.snapshot, c.building
		fresh := current != nil && now.Sub(current.builtAt) < exploreSnapshotMaxAge
		if fresh || (current != nil && building != nil) {
			c.mu.Unlock()
			return current, nil
		}
		if building == nil {
			done := make(chan struct{})
			c.building = done
			generation := c.generation
			c.mu.Unlock()
			snapshot, err := build(ctx)
			c.mu.Lock()
			c.building = nil
			close(done)
			if err == nil && c.generation == generation {
				c.snapshot = snapshot
				c.generation++
			} else if err == nil {
				snapshot = c.snapshot
			}
			c.mu.Unlock()
			if err != nil && current != nil {
				// Keep serving the stale snapshot; the next request retries.
				return current, nil
			}
			return snapshot, err
		}
		c.mu.Unlock()
		select {
		case <-building:
		case <-ctx.Done():
			return nil, ctx.Err()
		}
	}
}

// exploreSnapshot returns the current Explore snapshot, reading the archive
// only when there is none or it has expired.
func (a *application) exploreSnapshot(ctx context.Context) (*exploreSnapshot, error) {
	store, ok := a.store.(historicalStore)
	if !ok {
		return nil, errNoHistoricalStore
	}
	return a.exploreCache.get(ctx, time.Now(), func(ctx context.Context) (*exploreSnapshot, error) {
		archive, err := store.HistoricalRegularSeasons(ctx)
		if err != nil {
			return nil, fmt.Errorf("%w: %w", errExploreArchiveLoad, err)
		}
		return newExploreSnapshot(archive, time.Now())
	})
}
