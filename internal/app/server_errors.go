package app

import (
	"context"
	"errors"
	"fmt"
	"net/http"
	"sync/atomic"

	"github.com/jrduncans/nwsl-season/internal/telemetry"
	"github.com/jrduncans/nwsl-season/internal/telemetry/nwslconv"
	"go.opentelemetry.io/otel/trace"
)

// A server-error response must say why on its request span. Handlers that
// know the cause call recordPageLoadError or recordPageRenderError, or
// markServerError when a child span already logged the exception.
// withServerErrorTelemetry is the safety net: any 5xx or panic left
// unexplained is recorded as http.unrecorded_server_error, so a failed
// request is never silent. It also emits one nwsl.http.server_error log for
// every server-error response other than load shedding: logs are never
// sampled, so alerts count those exactly while request traces are sampled.

type serverErrorStateKey struct{}

type serverErrorState struct {
	recorded atomic.Bool
	// shed marks a load-shedding refusal, which is not a server error.
	shed atomic.Bool
}

// recordPageLoadError emits the correlated exception log for a failure to
// load or compute a response's data and marks the request span failed.
// errorType is the fallback classification when err carries none of its own.
func recordPageLoadError(r *http.Request, err error, errorType string) {
	ctx := r.Context()
	_ = telemetry.RecordErrorWithType(ctx, trace.SpanFromContext(ctx), err, nwslconv.ErrorCodeHTTPPageLoad, errorType)
	markServerErrorRecorded(ctx)
}

// recordPageRenderError does the same for a failed template execution.
func recordPageRenderError(r *http.Request, err error) {
	ctx := r.Context()
	_ = telemetry.RecordErrorWithType(ctx, trace.SpanFromContext(ctx), err, nwslconv.ErrorCodeHTTPPageRender, telemetry.ErrorTypeOther)
	markServerErrorRecorded(ctx)
}

// markServerError marks the request span failed for a cause a child span
// normally records already; telemetry logs it here only if none did.
func markServerError(r *http.Request, err error, errorType string) {
	ctx := r.Context()
	_ = telemetry.MarkError(trace.SpanFromContext(ctx), telemetry.ClassifyError(err, errorType))
	markServerErrorRecorded(ctx)
}

// markLoadShed marks the response as a load-shedding refusal.
func markLoadShed(ctx context.Context) {
	if state, ok := ctx.Value(serverErrorStateKey{}).(*serverErrorState); ok {
		state.recorded.Store(true)
		state.shed.Store(true)
	}
}

func markServerErrorRecorded(ctx context.Context) {
	if state, ok := ctx.Value(serverErrorStateKey{}).(*serverErrorState); ok {
		state.recorded.Store(true)
	}
}

func withServerErrorTelemetry(next http.Handler) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		state := &serverErrorState{}
		ctx := context.WithValue(r.Context(), serverErrorStateKey{}, state)
		writer := &serverErrorWriter{ResponseWriter: w}
		defer func() {
			if recovered := recover(); recovered != nil {
				// ErrAbortHandler is the deliberate way to abort a response.
				if abort, ok := recovered.(error); !ok || !errors.Is(abort, http.ErrAbortHandler) {
					if !state.recorded.Load() {
						recordUnexplained(ctx, fmt.Errorf("handler panicked: %v", recovered))
					}
					telemetry.EmitHTTPServerError(ctx, r.Method, r.Pattern, writer.status)
				}
				// otelhttp names the span by route only if the handler returns.
				if r.Pattern != "" {
					trace.SpanFromContext(ctx).SetName(r.Pattern)
				}
				panic(recovered)
			}
			if writer.status >= http.StatusInternalServerError && !state.shed.Load() {
				if !state.recorded.Load() {
					recordUnexplained(ctx, fmt.Errorf("handler returned HTTP %d without recording a cause", writer.status))
				}
				telemetry.EmitHTTPServerError(ctx, r.Method, r.Pattern, writer.status)
			}
		}()
		serveCopy(next, writer, r, r.WithContext(ctx))
	})
}

// serveCopy serves a copy of r and gives r the copy's matched route, even if
// the handler panics: the mux sets Pattern only on the request it receives,
// and otelhttp names the server span from the request it passed in.
// Middleware outside the mux that copies the request must use it.
func serveCopy(next http.Handler, w http.ResponseWriter, r, requestCopy *http.Request) {
	defer func() { r.Pattern = requestCopy.Pattern }()
	next.ServeHTTP(w, requestCopy)
}

func recordUnexplained(ctx context.Context, err error) {
	_ = telemetry.RecordErrorWithType(ctx, trace.SpanFromContext(ctx), err, nwslconv.ErrorCodeHTTPUnrecordedServerError, telemetry.ErrorTypeOther)
}

type serverErrorWriter struct {
	http.ResponseWriter
	status int
}

func (w *serverErrorWriter) WriteHeader(status int) {
	if w.status == 0 {
		w.status = status
	}
	w.ResponseWriter.WriteHeader(status)
}

func (w *serverErrorWriter) Write(body []byte) (int, error) {
	if w.status == 0 {
		w.status = http.StatusOK
	}
	return w.ResponseWriter.Write(body)
}

// Unwrap lets http.ResponseController reach the underlying writer.
func (w *serverErrorWriter) Unwrap() http.ResponseWriter {
	return w.ResponseWriter
}
