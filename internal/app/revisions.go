package app

import (
	"context"
	"errors"
	"fmt"
	"sync"
	"time"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/telemetry"
	"github.com/jrduncans/nwsl-season/internal/telemetry/nwslconv"
	"go.opentelemetry.io/otel/trace"
)

// revisionStore reports the cache's revisions: the newest change any process
// has made to the rows the archive is read from, and to anything a page shows.
// *cache.DB implements it.
type revisionStore interface {
	Revisions(context.Context) (cache.Revisions, error)
}

// revisionMemoTTL is how long requests share one revision read. Under a flood
// every page request needs the revisions, so this bounds their reads to one a
// second. A change another process makes is noticed up to a second late;
// one this process makes expires the read (Application.NoteCacheWrite).
const revisionMemoTTL = cache.RevisionShareWindow

// revisionMemo is the last revision read. The zero value is ready to use.
type revisionMemo struct {
	mu     sync.Mutex
	readAt time.Time
	value  cache.Revisions
	err    error
}

// NoteCacheWrite tells the server that this process may have written the
// cache, so the next request reads the revisions afresh rather than share an
// earlier read. The scheduler's runner calls it after every operation, before
// anything purges the edge.
func (a *Application) NoteCacheWrite() {
	a.app.revisionMemo.expire()
	a.app.statusMemo.expire()
}

// expire makes the next request read the revisions again.
func (m *revisionMemo) expire() {
	m.mu.Lock()
	m.readAt = time.Time{}
	m.mu.Unlock()
}

// revisions returns the store's revisions, read at most once per
// revisionMemoTTL; requests arriving during a read wait for it. A store
// without revisions reports false. A failed read is logged at WARN on its own
// span, since pages still render, as degraded and uncached ones; requests
// within the TTL get the same error without logging it again.
func (a *application) revisions(ctx context.Context) (cache.Revisions, bool, error) {
	store, ok := a.store.(revisionStore)
	if !ok {
		return cache.Revisions{}, false, nil
	}
	m := &a.revisionMemo
	m.mu.Lock()
	defer m.mu.Unlock()
	if m.readAt.IsZero() || time.Since(m.readAt) >= revisionMemoTTL {
		value, err := readRevisions(ctx, store)
		if err != nil && ctx.Err() != nil {
			// The caller gave up; that says nothing about the store.
			return cache.Revisions{}, true, err
		}
		m.value, m.err, m.readAt = value, err, time.Now()
	}
	if m.err == nil {
		trace.SpanFromContext(ctx).SetAttributes(nwslconv.CacheArchiveRevision(int(m.value.Archive)))
	}
	return m.value, true, m.err
}

// freshRevisions reads the store's revisions now, for a build that must know
// what it read, and shares the result with requests.
func (a *application) freshRevisions(ctx context.Context) (cache.Revisions, error) {
	store, ok := a.store.(revisionStore)
	if !ok {
		return cache.Revisions{}, nil
	}
	value, err := readRevisions(ctx, store)
	if err != nil {
		return cache.Revisions{}, err
	}
	m := &a.revisionMemo
	m.mu.Lock()
	m.value, m.err, m.readAt = value, nil, time.Now()
	m.mu.Unlock()
	trace.SpanFromContext(ctx).SetAttributes(nwslconv.CacheArchiveRevision(int(value.Archive)))
	return value, nil
}

func readRevisions(ctx context.Context, store revisionStore) (cache.Revisions, error) {
	value, err := store.Revisions(ctx)
	if err == nil {
		return value, nil
	}
	if errors.Is(err, context.Canceled) || errors.Is(err, context.DeadlineExceeded) {
		return cache.Revisions{}, err
	}
	ctx, span := telemetry.Tracer().Start(ctx, nwslconv.SpanCacheArchiveRevisionLoad, trace.WithSpanKind(trace.SpanKindInternal))
	defer span.End()
	return cache.Revisions{}, telemetry.RecordWarningWithType(ctx, span, fmt.Errorf("load cache revisions: %w", err), nwslconv.ErrorCodeCacheArchiveRevisionLoad, telemetry.ErrorTypeStorageFailure)
}

// archiveRevision is the archive revision data derived from the archive is
// compared with: a cmd/sync run changes rows without the scheduler, and so
// this process, hearing of it. A store without one reports zero, leaving
// exploreSnapshotMaxAge to notice such changes.
func (a *application) archiveRevision(ctx context.Context) (int64, error) {
	value, _, err := a.revisions(ctx)
	return value.Archive, err
}
