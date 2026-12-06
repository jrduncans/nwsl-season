package telemetry

import (
	"context"
	"testing"
	"time"

	sdktrace "go.opentelemetry.io/otel/sdk/trace"
	"go.opentelemetry.io/otel/sdk/trace/tracetest"
)

func TestPublicRequestSamplerLimitsOnlyPublicRequests(t *testing.T) {
	clock := time.Date(2026, 12, 5, 12, 0, 0, 0, time.UTC)
	sampler := &publicRequestSampler{rate: 2, burst: 3, tokens: 3, now: func() time.Time { return clock }}
	provider := sdktrace.NewTracerProvider(sdktrace.WithSyncer(tracetest.NewInMemoryExporter()), sdktrace.WithSampler(sdktrace.ParentBased(sampler)))
	t.Cleanup(func() { _ = provider.Shutdown(context.Background()) })
	tracer := provider.Tracer("test")

	sampled := func(ctx context.Context) bool {
		_, span := tracer.Start(ctx, "span")
		defer span.End()
		return span.SpanContext().IsSampled()
	}
	public := context.WithValue(context.Background(), publicRequestKey{}, true)

	for index := range 3 {
		if !sampled(public) {
			t.Fatalf("public request %d inside the burst was not sampled", index)
		}
	}
	if sampled(public) {
		t.Fatal("public request past the burst was sampled")
	}
	if !sampled(context.Background()) {
		t.Fatal("background work was not sampled during a flood")
	}

	clock = clock.Add(time.Second) // refills two tokens
	for index := range 2 {
		if !sampled(public) {
			t.Fatalf("public request %d was not sampled after the bucket refilled", index)
		}
	}
	if sampled(public) {
		t.Fatal("bucket refilled faster than its rate")
	}
}

func TestPublicRequestSamplerChildrenFollowTheirParent(t *testing.T) {
	sampler := &publicRequestSampler{rate: 0, burst: 0, now: time.Now}
	provider := sdktrace.NewTracerProvider(sdktrace.WithSyncer(tracetest.NewInMemoryExporter()), sdktrace.WithSampler(sdktrace.ParentBased(sampler)))
	t.Cleanup(func() { _ = provider.Shutdown(context.Background()) })
	tracer := provider.Tracer("test")

	// A background root is sampled even with no tokens; its child follows it.
	ctx, root := tracer.Start(context.Background(), "root")
	_, child := tracer.Start(ctx, "child")
	if !root.SpanContext().IsSampled() || !child.SpanContext().IsSampled() {
		t.Fatal("background trace was not sampled throughout")
	}
	child.End()
	root.End()

	// An unsampled public root keeps its children unsampled.
	public := context.WithValue(context.Background(), publicRequestKey{}, true)
	ctx, root = tracer.Start(public, "root")
	_, child = tracer.Start(ctx, "child")
	if root.SpanContext().IsSampled() || child.SpanContext().IsSampled() {
		t.Fatal("unsampled public trace had a sampled span")
	}
	child.End()
	root.End()
}
