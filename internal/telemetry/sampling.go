package telemetry

import (
	"context"
	"net/http"
	"sync"
	"time"

	"go.opentelemetry.io/otel/sdk/trace"
)

// Public requests are traced up to a steady rate. Under a flood the rest go
// unsampled: their traces would add export cost and noise without telling
// anything the sampled ones, and the server's metrics and logs, don't.
const (
	// PublicTraceRate is the sustained number of public request traces
	// started per second.
	PublicTraceRate = 20.0
	// PublicTraceBurst is how many may start at once before the rate applies.
	PublicTraceBurst = 40.0
)

type publicRequestKey struct{}

// PublicRequests marks each request's context as coming from outside, so the
// tracer provider's sampler can limit the traces visitors start. It must wrap
// the instrumented handler, which starts the request's span. Spans of
// background work (the scheduler, sync runs) carry no mark and are always
// sampled.
func PublicRequests(next http.Handler) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		next.ServeHTTP(w, r.WithContext(context.WithValue(r.Context(), publicRequestKey{}, true)))
	})
}

// NewPublicRequestSampler samples every trace that background work starts and
// at most rate per second (after a burst) of those public requests start. A
// span with a parent follows the parent's decision.
func NewPublicRequestSampler(rate, burst float64) trace.Sampler {
	return trace.ParentBased(&publicRequestSampler{rate: rate, burst: burst, tokens: burst, now: time.Now})
}

type publicRequestSampler struct {
	rate, burst float64
	now         func() time.Time

	mu     sync.Mutex
	tokens float64
	last   time.Time
}

func (s *publicRequestSampler) ShouldSample(parameters trace.SamplingParameters) trace.SamplingResult {
	if parameters.ParentContext.Value(publicRequestKey{}) == nil || s.take() {
		return trace.AlwaysSample().ShouldSample(parameters)
	}
	return trace.NeverSample().ShouldSample(parameters)
}

func (s *publicRequestSampler) Description() string {
	return "PublicRequestSampler"
}

// take spends one token, refilled at the sampler's rate, and reports whether
// one was available.
func (s *publicRequestSampler) take() bool {
	s.mu.Lock()
	defer s.mu.Unlock()
	now := s.now()
	if !s.last.IsZero() {
		s.tokens = min(s.burst, s.tokens+now.Sub(s.last).Seconds()*s.rate)
	}
	s.last = now
	if s.tokens < 1 {
		return false
	}
	s.tokens--
	return true
}
