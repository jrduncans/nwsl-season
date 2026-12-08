package app

import (
	"bytes"
	"context"
	"fmt"
	"maps"
	"net/http"
	"sync"
	"time"

	"github.com/jrduncans/nwsl-season/internal/telemetry"
	"github.com/jrduncans/nwsl-season/internal/telemetry/nwslconv"
)

const (
	// defaultMaxInFlight bounds the requests the server handles at once.
	// Explore and heavy clinching renders have their own, lower limits
	// (renderLimiter); this cap keeps a flood of cheaper requests from
	// saturating the CPU and memory while they queue. Too low a cap sheds
	// real visitors, so tune it against production traffic.
	defaultMaxInFlight = 64
	// defaultRequestTimeout ends any request that runs this long. It must
	// exceed the forecast timeout, so a slow forecast still answers with its
	// own error first. Production's proxies give up later (README "Runtime
	// and deployment"), so the edge receives the 503 and can serve its cached
	// copy instead.
	defaultRequestTimeout = 30 * time.Second
	// inFlightRetryAfter and deadlineRetryAfter are the Retry-After values,
	// in seconds, on those refusals.
	inFlightRetryAfter = "5"
	deadlineRetryAfter = "10"
)

// requestBounds caps how many requests run at once and how long each may
// take. Wrap each route rather than the mux, so the mux has already named the
// request's route when a refusal is recorded.
type requestBounds struct {
	slots   chan struct{}
	timeout time.Duration
}

func newRequestBounds(maxInFlight int, timeout time.Duration) *requestBounds {
	return &requestBounds{slots: make(chan struct{}, maxInFlight), timeout: timeout}
}

// wrap serves next within the bounds. A request that finds every slot taken
// is shed at once (shedLoad). An admitted request keeps its slot until next
// returns, even past the deadline, so the cap counts the work actually
// running. next writes to a buffer: at the deadline the client gets a 503
// instead, and next's context is canceled so it can stop early.
func (b *requestBounds) wrap(next http.Handler) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		select {
		case b.slots <- struct{}{}:
		default:
			shedLoad(w, r, nwslconv.HTTPLoadShedInFlight, "The server is busy; please try again shortly.", inFlightRetryAfter)
			return
		}
		ctx, cancel := context.WithTimeout(r.Context(), b.timeout)
		defer cancel()
		buffer := &bufferedResponse{header: make(http.Header)}
		done := make(chan struct{})
		panicked := make(chan any, 1)
		// Clone, not WithContext: handlers rewrite the URL, which the
		// middleware outside reads after a timeout.
		request := r.Clone(ctx)
		go func() {
			// Free the slot before reporting how next ended, so a caller that
			// sees the answer (or the re-raised panic) never finds it held.
			// A timed-out next keeps its slot until it actually returns.
			defer func() {
				recovered := recover()
				<-b.slots
				if recovered != nil {
					panicked <- recovered
					return
				}
				close(done)
			}()
			next.ServeHTTP(buffer, request)
		}()
		select {
		case recovered := <-panicked:
			panic(recovered)
		case <-done:
			buffer.replay(w)
			return
		case <-ctx.Done():
		}
		if r.Context().Err() != nil {
			// The client went away; there is no one to answer. next sees the
			// cancellation too, so give it until the deadline to record how
			// it ended on the request span.
			end, _ := ctx.Deadline()
			timer := time.NewTimer(time.Until(end))
			defer timer.Stop()
			select {
			case recovered := <-panicked:
				panic(recovered)
			case <-done:
			case <-timer.C:
			}
			buffer.abandon()
			return
		}
		select {
		case <-done:
			// Finished as the deadline passed.
			buffer.replay(w)
			return
		default:
		}
		buffer.abandon()
		recordPageLoadError(r, fmt.Errorf("request exceeded its %s deadline: %w", b.timeout, context.DeadlineExceeded), telemetry.ErrorTypeTimeout)
		w.Header().Set("Retry-After", deadlineRetryAfter)
		http.Error(w, "The server took too long; please try again shortly.", http.StatusServiceUnavailable)
	})
}

// bufferedResponse holds a response until its handler returns. Once
// abandoned, it refuses further writes.
type bufferedResponse struct {
	header http.Header

	mu        sync.Mutex
	status    int
	body      bytes.Buffer
	abandoned bool
}

func (b *bufferedResponse) Header() http.Header { return b.header }

func (b *bufferedResponse) WriteHeader(status int) {
	b.mu.Lock()
	defer b.mu.Unlock()
	if b.status == 0 && !b.abandoned {
		b.status = status
	}
}

func (b *bufferedResponse) Write(body []byte) (int, error) {
	b.mu.Lock()
	defer b.mu.Unlock()
	if b.abandoned {
		return 0, http.ErrHandlerTimeout
	}
	return b.body.Write(body)
}

func (b *bufferedResponse) abandon() {
	b.mu.Lock()
	defer b.mu.Unlock()
	b.abandoned = true
}

// replay writes the finished response to w as the handler wrote it. A body
// without an explicit status goes through Write alone, so writers outside
// still detect its content type.
func (b *bufferedResponse) replay(w http.ResponseWriter) {
	b.mu.Lock()
	defer b.mu.Unlock()
	header := w.Header()
	maps.Copy(header, b.header)
	if b.status != 0 {
		w.WriteHeader(b.status)
	}
	if b.body.Len() > 0 {
		_, _ = w.Write(b.body.Bytes())
	}
}
