package telemetry

import (
	"context"
	"math"
	"math/rand/v2"
	"net/http"
	"sync"
	"time"

	"go.opentelemetry.io/otel/sdk/trace"
	oteltrace "go.opentelemetry.io/otel/trace"
)

// Public requests are traced one in N, with N chosen from the request rate so
// that about PublicTraceRate traces a second are kept. Under a flood the rest
// go unsampled: their traces would add export cost and noise without telling
// anything the sampled ones don't. Each span of a sampled trace carries N as
// SampleRate, so Honeycomb's counts and percentiles still describe every
// request.
const (
	// PublicTraceRate is the number of public request traces kept per
	// second once requests arrive faster than that.
	PublicTraceRate = 20.0
	// sampleWindow is how long the sampler counts requests before the count
	// becomes the previous window's.
	sampleWindow = time.Second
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
// about rate per second of public requests, marking each sampled public
// request's span with its SampleRate. A public request's span joins the trace
// of the proxy in front, which always samples, so the decision for a span with
// a remote parent is still this process's own: otherwise a flood would trace
// every request. A span with a local parent follows the parent's decision;
// SampleRateProcessor copies the parent's rate onto it.
func NewPublicRequestSampler(rate float64) trace.Sampler {
	return sampleOwnRequests(&publicRequestSampler{rate: rate, now: time.Now, random: rand.Float64})
}

// sampleOwnRequests applies root to roots and to spans with a remote parent,
// and lets spans with a local parent follow it.
func sampleOwnRequests(root trace.Sampler) trace.Sampler {
	return trace.ParentBased(root, trace.WithRemoteParentSampled(root), trace.WithRemoteParentNotSampled(root))
}

type publicRequestSampler struct {
	rate   float64
	now    func() time.Time
	random func() float64

	mu sync.Mutex
	// start begins the current window; current counts its public requests
	// so far and previous the whole window before it.
	start             time.Time
	current, previous int
}

func (s *publicRequestSampler) ShouldSample(parameters trace.SamplingParameters) trace.SamplingResult {
	if parameters.ParentContext.Value(publicRequestKey{}) == nil {
		return trace.AlwaysSample().ShouldSample(parameters)
	}
	rate := s.sampleRate()
	// Sampling with probability 1/rate and weighting by rate keeps counts
	// unbiased even as the rate changes within a window.
	if rate > 1 && s.random()*float64(rate) >= 1 {
		return trace.NeverSample().ShouldSample(parameters)
	}
	result := trace.AlwaysSample().ShouldSample(parameters)
	result.Attributes = append(result.Attributes, sampleRate(rate))
	return result
}

func (s *publicRequestSampler) Description() string {
	return "PublicRequestSampler"
}

// sampleRate counts one public request and returns N for it: the busier of
// the previous window and the current one so far, divided by the target rate.
// Using the current window too lets N rise within the first second of a flood
// rather than a second late.
func (s *publicRequestSampler) sampleRate() int {
	s.mu.Lock()
	defer s.mu.Unlock()
	now := s.now()
	switch elapsed := now.Sub(s.start); {
	case s.start.IsZero() || elapsed >= 2*sampleWindow:
		s.start, s.current, s.previous = now, 0, 0
	case elapsed >= sampleWindow:
		s.start, s.current, s.previous = now, 0, s.current
	}
	s.current++
	seen := max(s.current, s.previous)
	return max(1, int(math.Ceil(float64(seen)/s.rate)))
}

// SampleRateProcessor gives each span its parent's SampleRate, since a child
// follows its parent's sampling decision without the sampler marking it.
// Honeycomb weights each span by its own rate.
type SampleRateProcessor struct{}

func (SampleRateProcessor) OnStart(parent context.Context, span trace.ReadWriteSpan) {
	parentSpan, ok := oteltrace.SpanFromContext(parent).(trace.ReadOnlySpan)
	if !ok || !span.SpanContext().IsSampled() {
		return
	}
	for _, kv := range parentSpan.Attributes() {
		if kv.Key == sampleRateKey {
			span.SetAttributes(kv)
			return
		}
	}
}

func (SampleRateProcessor) OnEnd(trace.ReadOnlySpan)         {}
func (SampleRateProcessor) Shutdown(context.Context) error   { return nil }
func (SampleRateProcessor) ForceFlush(context.Context) error { return nil }
