package telemetry

import (
	"context"
	"math"
	"math/rand/v2"
	"slices"
	"testing"
	"time"

	"go.opentelemetry.io/otel/attribute"
	sdktrace "go.opentelemetry.io/otel/sdk/trace"
	"go.opentelemetry.io/otel/sdk/trace/tracetest"
	oteltrace "go.opentelemetry.io/otel/trace"
)

// samplerHarness starts root spans through a publicRequestSampler on a fixed
// clock and reports each one's decision and SampleRate.
type samplerHarness struct {
	t       *testing.T
	clock   time.Time
	sampler *publicRequestSampler
	tracer  func(ctx context.Context) (sampled bool, rate int64)
}

func newSamplerHarness(t *testing.T, rate float64, random func() float64) *samplerHarness {
	t.Helper()
	h := &samplerHarness{t: t, clock: time.Date(2026, 12, 5, 12, 0, 0, 0, time.UTC)}
	h.sampler = &publicRequestSampler{rate: rate, now: func() time.Time { return h.clock }, random: random}
	exporter := tracetest.NewInMemoryExporter()
	provider := sdktrace.NewTracerProvider(sdktrace.WithSpanProcessor(SampleRateProcessor{}), sdktrace.WithSyncer(exporter), sdktrace.WithSampler(sampleOwnRequests(h.sampler)))
	t.Cleanup(func() { _ = provider.Shutdown(context.Background()) })
	tracer := provider.Tracer("test")
	h.tracer = func(ctx context.Context) (bool, int64) {
		_, span := tracer.Start(ctx, "span")
		span.End()
		if !span.SpanContext().IsSampled() {
			return false, 0
		}
		return true, spanSampleRate(exporter.GetSpans()[len(exporter.GetSpans())-1].Attributes)
	}
	return h
}

func (h *samplerHarness) public() (bool, int64) {
	return h.tracer(context.WithValue(context.Background(), publicRequestKey{}, true))
}

func spanSampleRate(attributes []attribute.KeyValue) int64 {
	for _, kv := range attributes {
		if kv.Key == sampleRateKey {
			return kv.Value.AsInt64()
		}
	}
	return 0
}

func TestPublicRequestSamplerKeepsEveryRequestBelowTheRate(t *testing.T) {
	h := newSamplerHarness(t, 20, func() float64 { return 0.999 })
	for second := range 3 {
		for index := range 20 {
			if sampled, rate := h.public(); !sampled || rate != 1 {
				t.Fatalf("second %d request %d: sampled=%v SampleRate=%d, want kept with SampleRate 1", second, index, sampled, rate)
			}
		}
		h.clock = h.clock.Add(time.Second)
	}
}

func TestPublicRequestSamplerRaisesTheRateWithTraffic(t *testing.T) {
	// A random draw of 0 keeps every request, exposing each one's N.
	h := newSamplerHarness(t, 2, func() float64 { return 0 })
	var rates []int64
	for range 6 {
		_, rate := h.public()
		rates = append(rates, rate)
	}
	// Within the first window N follows the requests seen so far.
	if want := []int64{1, 1, 2, 2, 3, 3}; !slices.Equal(rates, want) {
		t.Fatalf("first window rates = %v, want %v", rates, want)
	}

	// The next window starts from the previous window's six requests.
	h.clock = h.clock.Add(time.Second)
	if _, rate := h.public(); rate != 3 {
		t.Fatalf("next window rate = %d, want 3 from the previous window", rate)
	}

	// After an idle window, both counts are forgotten.
	h.clock = h.clock.Add(2 * time.Second)
	if _, rate := h.public(); rate != 1 {
		t.Fatalf("rate after idle = %d, want 1", rate)
	}
}

func TestPublicRequestSamplerDropsAboveTheRate(t *testing.T) {
	// A draw just under 1 keeps only requests whose N is 1.
	h := newSamplerHarness(t, 2, func() float64 { return 0.999 })
	var kept int
	for range 10 {
		if sampled, _ := h.public(); sampled {
			kept++
		}
	}
	if kept != 2 {
		t.Fatalf("kept %d of 10, want the 2 that arrived before N rose", kept)
	}
}

func TestPublicRequestSamplerWeightsCountTheFlood(t *testing.T) {
	random := rand.New(rand.NewPCG(1, 2)) //nolint:gosec // a seeded source makes the test repeatable; sampling isn't security.
	h := newSamplerHarness(t, PublicTraceRate, random.Float64)
	const perSecond, seconds = 1000, 10
	var kept int
	var weighted int64
	for range seconds {
		for range perSecond {
			if sampled, rate := h.public(); sampled {
				kept++
				weighted += rate
			}
		}
		h.clock = h.clock.Add(time.Second)
	}
	total := perSecond * seconds
	if math.Abs(float64(weighted-int64(total))) > 0.1*float64(total) {
		t.Fatalf("SampleRate-weighted count %d, want within 10%% of %d requests", weighted, total)
	}
	// Steady state keeps about PublicTraceRate a second; the first second
	// keeps more while N rises.
	if kept > int(PublicTraceRate)*seconds*2 {
		t.Fatalf("kept %d traces in %d seconds, want about %v a second", kept, seconds, PublicTraceRate)
	}
}

func TestPublicRequestSamplerAlwaysSamplesBackgroundWork(t *testing.T) {
	h := newSamplerHarness(t, 1, func() float64 { return 0.999 })
	for range 5 {
		h.public()
	}
	if sampled, rate := h.tracer(context.Background()); !sampled || rate != 0 {
		t.Fatalf("background root: sampled=%v SampleRate=%d, want sampled with no rate", sampled, rate)
	}
}

func TestSampleRateProcessorGivesChildrenTheirRootsRate(t *testing.T) {
	exporter := tracetest.NewInMemoryExporter()
	sampler := &publicRequestSampler{rate: 1, now: time.Now, random: func() float64 { return 0 }}
	provider := sdktrace.NewTracerProvider(sdktrace.WithSpanProcessor(SampleRateProcessor{}), sdktrace.WithSyncer(exporter), sdktrace.WithSampler(sampleOwnRequests(sampler)))
	t.Cleanup(func() { _ = provider.Shutdown(context.Background()) })
	tracer := provider.Tracer("test")
	public := context.WithValue(context.Background(), publicRequestKey{}, true)

	// The third public root in the window is kept with N = 3.
	for range 2 {
		_, span := tracer.Start(public, "earlier")
		span.End()
	}
	exporter.Reset()
	ctx, root := tracer.Start(public, "root")
	ctx, child := tracer.Start(ctx, "child")
	_, grandchild := tracer.Start(ctx, "grandchild")
	grandchild.End()
	child.End()
	root.End()
	for _, span := range exporter.GetSpans() {
		if rate := spanSampleRate(span.Attributes); rate != 3 {
			t.Errorf("%s SampleRate = %d, want its root's 3", span.Name, rate)
		}
	}

	// A background trace carries no rate anywhere.
	exporter.Reset()
	ctx, root = tracer.Start(context.Background(), "background")
	_, child = tracer.Start(ctx, "child")
	child.End()
	root.End()
	for _, span := range exporter.GetSpans() {
		if rate := spanSampleRate(span.Attributes); rate != 0 {
			t.Errorf("background %s SampleRate = %d, want none", span.Name, rate)
		}
	}
}

func TestPublicRequestSamplerChildrenFollowTheirParent(t *testing.T) {
	sampler := &publicRequestSampler{rate: 1, now: time.Now, random: func() float64 { return 0.999 }}
	provider := sdktrace.NewTracerProvider(sdktrace.WithSpanProcessor(SampleRateProcessor{}), sdktrace.WithSyncer(tracetest.NewInMemoryExporter()), sdktrace.WithSampler(sampleOwnRequests(sampler)))
	t.Cleanup(func() { _ = provider.Shutdown(context.Background()) })
	tracer := provider.Tracer("test")
	public := context.WithValue(context.Background(), publicRequestKey{}, true)

	// The first public root is kept (N = 1); the second, with N = 2 and a
	// high draw, is not, and its child follows it.
	_, kept := tracer.Start(public, "kept")
	kept.End()
	ctx, root := tracer.Start(public, "root")
	_, child := tracer.Start(ctx, "child")
	if root.SpanContext().IsSampled() || child.SpanContext().IsSampled() {
		t.Fatal("unsampled public trace had a sampled span")
	}
	child.End()
	root.End()
}

func TestPublicRequestSamplerDecidesUnderTheProxyTrace(t *testing.T) {
	// The proxy samples every request, but a flood behind it is still cut to
	// the rate, and each kept span carries its own SampleRate.
	h := newSamplerHarness(t, 2, func() float64 { return 0.999 })
	proxy := oteltrace.ContextWithRemoteSpanContext(context.WithValue(context.Background(), publicRequestKey{}, true), oteltrace.NewSpanContext(oteltrace.SpanContextConfig{
		TraceID:    oteltrace.TraceID{1},
		SpanID:     oteltrace.SpanID{1},
		TraceFlags: oteltrace.FlagsSampled,
		Remote:     true,
	}))
	var kept []int64
	for range 10 {
		if sampled, rate := h.tracer(proxy); sampled {
			kept = append(kept, rate)
		}
	}
	if !slices.Equal(kept, []int64{1, 1}) {
		t.Fatalf("kept rates %v of 10 sampled-parent requests, want the 2 that arrived before N rose, each with rate 1", kept)
	}
}
