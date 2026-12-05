package scheduler

import (
	"context"
	"time"

	"github.com/jrduncans/nwsl-season/internal/edgecache"
	"github.com/jrduncans/nwsl-season/internal/telemetry"
	"github.com/jrduncans/nwsl-season/internal/telemetry/nwslconv"
	"go.opentelemetry.io/otel/attribute"
	"go.opentelemetry.io/otel/trace"
)

const (
	// edgeCachePurgeSpacing keeps purges well inside Cloudflare's Free plan
	// limit for tag purges (5 a minute per account, shared with deploy
	// purges). Startup catalog batches run every few seconds; a purge they
	// need waits for a later tick instead. Every tag a purge needs goes in
	// one request.
	edgeCachePurgeSpacing = time.Minute
	// exploreEdgeCachePurgeSpacing is the least time between purges of
	// Explore's pages, which may lag live data by up to 15 minutes. Each one
	// re-renders every Explore page crawlers request, hundreds of paths, so
	// a matchday's result and xG changes are gathered into one purge.
	exploreEdgeCachePurgeSpacing = 10 * time.Minute
	// edgeCachePurgeTimeout bounds one purge request. The purge outlives a
	// stopping scheduler so that data committed just before shutdown still
	// reaches visitors.
	edgeCachePurgeTimeout = 10 * time.Second
)

// purgeScope is which cached pages outside Explore changed data affects.
// Larger values cover smaller ones.
type purgeScope int

const (
	purgeNone purgeScope = iota
	// purgeLive covers pages that current-season data can change.
	purgeLive
	// purgeAll covers every cached page outside Explore. Pages can read
	// other seasons' data (forecasts read earlier regular seasons), so a
	// change outside the current season purges all of them.
	purgeAll
)

// edgeCachePurge is what a tick's changes, or earlier ticks' pending ones,
// owe the edge cache. The zero value owes nothing.
type edgeCachePurge struct {
	scope purgeScope
	// explore reports that stored rows changed, which can change any
	// Explore page, since the archive spans every season.
	explore bool
}

func (p edgeCachePurge) empty() bool {
	return p.scope == purgeNone && !p.explore
}

// merge returns a purge that covers both p and other.
func (p edgeCachePurge) merge(other edgeCachePurge) edgeCachePurge {
	return edgeCachePurge{scope: max(p.scope, other.scope), explore: p.explore || other.explore}
}

func (p edgeCachePurge) tags() []string {
	var tags []string
	switch p.scope {
	case purgeLive:
		tags = append(tags, edgecache.TagLive)
	case purgeAll:
		tags = append(tags, edgecache.TagPage)
	}
	if p.explore {
		tags = append(tags, edgecache.TagExplore)
	}
	return tags
}

func (p edgeCachePurge) attributes() []attribute.KeyValue {
	scope := nwslconv.SchedulerEdgeCachePurgeScopeLive
	switch p.scope {
	case purgeAll:
		scope = nwslconv.SchedulerEdgeCachePurgeScopeAll
	case purgeNone:
		scope = nwslconv.SchedulerEdgeCachePurgeScopeExplore
	}
	return []attribute.KeyValue{nwslconv.SchedulerEdgeCachePurgeScope(scope), nwslconv.SchedulerEdgeCachePurgeExplore(p.explore)}
}

// storedRowsPurge is what stored rows changed in season owe.
func (s *Scheduler) storedRowsPurge(season string) edgeCachePurge {
	return edgeCachePurge{scope: s.purgeScopeFor(season), explore: true}
}

// purgeScopeFor is the scope a data change in season needs outside Explore.
func (s *Scheduler) purgeScopeFor(season string) purgeScope {
	if season == s.config.Season {
		return purgeLive
	}
	return purgeAll
}

// derivedDataChanged reports whether a clinching recalculation outcome may
// have written new derived data. A partial failure still wrote the component
// that succeeded.
func derivedDataChanged(outcome string) bool {
	return outcome == nwslconv.SchedulerClinchingPreflightOutcomeComplete || outcome == nwslconv.SchedulerClinchingPreflightOutcomePartialFailure
}

// purgeEdgeCache purges the pages that a tick's changed data affects, plus
// any purge an earlier tick left pending, in one request, and records the
// result on the tick span. A purge that fails, or that would come too soon
// after the previous one, stays pending for the next tick; edge expiry bounds
// staleness if it never succeeds. Explore's tag waits until
// exploreEdgeCachePurgeSpacing after its last purge, while the rest of the
// purge goes ahead. A tick runs its source jobs, and with them Explore
// snapshot rebuilds, before it purges, so Explore's pages are purged only
// once the snapshot holds the change. Scheduled ticks and CheckNow may
// overlap, so the pending state is guarded.
func (s *Scheduler) purgeEdgeCache(ctx context.Context, tickSpan trace.Span, changed edgeCachePurge) {
	s.purgeMu.Lock()
	defer s.purgeMu.Unlock()
	owed := s.pendingPurge.merge(changed)
	if owed.empty() {
		tickSpan.SetAttributes(nwslconv.SchedulerEdgeCachePurgeOutcome(nwslconv.SchedulerEdgeCachePurgeOutcomeNotNeeded))
		return
	}
	if s.config.EdgeCache == nil {
		tickSpan.SetAttributes(nwslconv.SchedulerEdgeCachePurgeOutcome(nwslconv.SchedulerEdgeCachePurgeOutcomeNotConfigured))
		return
	}
	now := s.now()
	due := owed
	if due.explore && !s.lastExplorePurgeAt.IsZero() && now.Sub(s.lastExplorePurgeAt) < exploreEdgeCachePurgeSpacing {
		due.explore = false
	}
	if due.empty() || (!s.lastPurgeAt.IsZero() && now.Sub(s.lastPurgeAt) < edgeCachePurgeSpacing) {
		s.pendingPurge = owed
		tickSpan.SetAttributes(append(owed.attributes(), nwslconv.SchedulerEdgeCachePurgeOutcome(nwslconv.SchedulerEdgeCachePurgeOutcomeDeferred))...)
		return
	}
	// A failed request still counts against Cloudflare's rate limit, but it
	// re-renders nothing, so only a confirmed one restarts Explore's spacing.
	s.lastPurgeAt = now

	purgeCtx, cancel := context.WithTimeout(context.WithoutCancel(ctx), edgeCachePurgeTimeout)
	defer cancel()
	purgeCtx, span := telemetry.Tracer().Start(purgeCtx, nwslconv.SpanSchedulerEdgeCachePurge, trace.WithSpanKind(trace.SpanKindInternal), trace.WithAttributes(due.attributes()...))
	defer span.End()
	outcome := nwslconv.SchedulerEdgeCachePurgeOutcomeComplete
	// Whatever wasn't due stays pending.
	s.pendingPurge = edgeCachePurge{explore: owed.explore && !due.explore}
	if err := s.config.EdgeCache.PurgeTags(purgeCtx, due.tags()); err != nil {
		outcome = nwslconv.SchedulerEdgeCachePurgeOutcomeFailed
		s.pendingPurge = owed
		_ = telemetry.RecordWarningWithType(purgeCtx, span, err, nwslconv.ErrorCodeSchedulerEdgeCachePurge, telemetry.ErrorTypeUpstreamFailure)
		s.logger.Warn("purge edge cache after changed data; will retry next tick", "tags", due.tags(), "error", err)
	} else {
		if due.explore {
			s.lastExplorePurgeAt = now
		}
		s.logger.Info("purged edge cache after changed data", "tags", due.tags())
	}
	span.SetAttributes(nwslconv.SchedulerEdgeCachePurgeOutcome(outcome))
	tickSpan.SetAttributes(append(due.attributes(), nwslconv.SchedulerEdgeCachePurgeOutcome(outcome))...)
}
