package app

import (
	"context"
	"fmt"

	"github.com/jrduncans/nwsl-season/internal/telemetry"
	"github.com/jrduncans/nwsl-season/internal/telemetry/nwslconv"
	"go.opentelemetry.io/otel/trace"
)

// archiveRevisionStore reports the newest change any process has made to the
// rows the archive is read from. *cache.DB implements it.
type archiveRevisionStore interface {
	ArchiveRevision(context.Context) (int64, error)
}

// archiveRevision reads the store's archive revision, which data derived from
// the archive is compared with: a cmd/sync run changes rows without the
// scheduler, and so this process, hearing of it. A store without one reports
// zero, leaving exploreSnapshotMaxAge to notice such changes. A failed read is
// logged at WARN on its own span, since pages still render, as degraded ones.
func (a *application) archiveRevision(parent context.Context) (int64, error) {
	store, ok := a.store.(archiveRevisionStore)
	if !ok {
		return 0, nil
	}
	ctx, span := telemetry.Tracer().Start(parent, nwslconv.SpanCacheArchiveRevisionLoad, trace.WithSpanKind(trace.SpanKindInternal))
	defer span.End()
	revision, err := store.ArchiveRevision(ctx)
	if err != nil {
		return 0, telemetry.RecordWarningWithType(ctx, span, fmt.Errorf("load archive revision: %w", err), nwslconv.ErrorCodeCacheArchiveRevisionLoad, telemetry.ErrorTypeStorageFailure)
	}
	return revision, nil
}
