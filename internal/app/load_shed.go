package app

import (
	"net/http"

	"github.com/jrduncans/nwsl-season/internal/telemetry/nwslconv"
	"go.opentelemetry.io/otel/trace"
)

// shedLoad refuses a request the server has no room for. It answers 503, not
// 429: Cloudflare replaces a 5xx with its cached copy (stale-if-error) but
// passes a 4xx straight to the visitor. Cache headers keep the refusal out of
// every cache. The request span carries nwsl.http.load_shed, so alerts can
// tell shedding from failures, and neither an exception log nor an
// nwsl.http.server_error log.
func shedLoad(w http.ResponseWriter, r *http.Request, reason, message, retryAfter string) {
	ctx := r.Context()
	trace.SpanFromContext(ctx).SetAttributes(nwslconv.HTTPLoadShed(reason))
	markLoadShed(ctx)
	w.Header().Set("Retry-After", retryAfter)
	http.Error(w, message, http.StatusServiceUnavailable)
}
