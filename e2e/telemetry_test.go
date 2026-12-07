//go:build e2e

package e2e

import (
	"context"
	"fmt"
	"net/url"
	"os"
	"strings"
	"sync"
	"testing"
	"time"

	"go.opentelemetry.io/otel"
	"go.opentelemetry.io/otel/attribute"
	"go.opentelemetry.io/otel/codes"
	"go.opentelemetry.io/otel/exporters/otlp/otlptrace/otlptracehttp"
	"go.opentelemetry.io/otel/sdk/resource"
	sdktrace "go.opentelemetry.io/otel/sdk/trace"
	"go.opentelemetry.io/otel/trace"
)

// E2E runs export a trace of the suite when the standard OTLP endpoint
// variables are set (CI sets them only when it has a Honeycomb key); otherwise
// the global no-op tracer makes every span free. The trace has one root span
// for the suite, a span per test from the first instrumented helper it calls,
// spans for fixture builds and page visits, and the server's own sync spans
// beneath the fixture builds, because fixtures pass their span's context to
// server.Build and CheckNow. Server spans with no E2E parent, such as page
// requests from the browser, are dropped.

const (
	suiteSpanName = "e2e.suite"
	tracerName    = "github.com/jrduncans/nwsl-season/e2e"
)

var (
	// suiteCtx carries the suite span; test spans are its children.
	suiteCtx = context.Background()

	testSpansMu sync.Mutex
	testSpans   = map[string]context.Context{}
)

func tracer() trace.Tracer { return otel.Tracer(tracerName) }

// startTelemetry installs the exporting tracer provider when an OTLP endpoint
// is configured, starts the suite span, and returns a function that ends it
// and flushes. Export failures are reported but never fail the suite.
func startTelemetry() func(failed bool) {
	if os.Getenv("OTEL_EXPORTER_OTLP_ENDPOINT") == "" && os.Getenv("OTEL_EXPORTER_OTLP_TRACES_ENDPOINT") == "" {
		return func(bool) {}
	}
	ctx := context.Background()
	exporter, err := otlptracehttp.New(ctx)
	if err != nil {
		fmt.Fprintf(os.Stderr, "E2E telemetry disabled: %v\n", err)
		return func(bool) {}
	}
	// OTEL_SERVICE_NAME and OTEL_RESOURCE_ATTRIBUTES (CI run, commit, shard,
	// CPU model) describe the run.
	res, err := resource.New(ctx, resource.WithFromEnv(), resource.WithTelemetrySDK())
	if err != nil {
		fmt.Fprintf(os.Stderr, "E2E telemetry resource: %v\n", err)
	}
	provider := sdktrace.NewTracerProvider(
		sdktrace.WithBatcher(exporter),
		sdktrace.WithResource(res),
		sdktrace.WithSampler(sdktrace.ParentBased(suiteRootSampler{})),
	)
	otel.SetTracerProvider(provider)
	otel.SetErrorHandler(otel.ErrorHandlerFunc(func(err error) {
		fmt.Fprintf(os.Stderr, "E2E telemetry: %v\n", err)
	}))

	var span trace.Span
	suiteCtx, span = tracer().Start(ctx, suiteSpanName)
	return func(failed bool) {
		endTestSpans()
		if failed {
			span.SetStatus(codes.Error, "E2E suite failed")
		}
		span.End()
		flushCtx, cancel := context.WithTimeout(context.Background(), 30*time.Second)
		defer cancel()
		if err := provider.Shutdown(flushCtx); err != nil {
			fmt.Fprintf(os.Stderr, "E2E telemetry flush: %v\n", err)
		}
	}
}

// suiteRootSampler keeps only the suite span among roots, so ParentBased
// keeps its descendants and drops traces the server starts on its own.
type suiteRootSampler struct{}

func (suiteRootSampler) ShouldSample(p sdktrace.SamplingParameters) sdktrace.SamplingResult {
	decision := sdktrace.Drop
	if p.Name == suiteSpanName {
		decision = sdktrace.RecordAndSample
	}
	return sdktrace.SamplingResult{Decision: decision, Tracestate: trace.SpanContextFromContext(p.ParentContext).TraceState()}
}

func (suiteRootSampler) Description() string { return "E2ESuiteRoot" }

// testContext returns the context carrying t's span, starting the span on
// first use and ending it when t finishes. A subtest's span is a child of its
// parent test's span when the parent has one. The shared fixture, built
// outside any test, uses its own span.
func testContext(t testing.TB) context.Context {
	if s, ok := t.(*suiteTB); ok {
		return s.ctx
	}
	name := t.Name()
	testSpansMu.Lock()
	defer testSpansMu.Unlock()
	if ctx, ok := testSpans[name]; ok {
		return ctx
	}
	parent := suiteCtx
	if i := strings.LastIndex(name, "/"); i >= 0 {
		if ctx, ok := testSpans[name[:i]]; ok {
			parent = ctx
		}
	}
	ctx, span := tracer().Start(parent, name, trace.WithAttributes(attribute.String("test.name", name)))
	testSpans[name] = ctx
	t.Cleanup(func() {
		span.SetAttributes(attribute.Bool("test.skipped", t.Skipped()))
		if t.Failed() {
			span.SetStatus(codes.Error, "test failed")
		}
		span.End()
		testSpansMu.Lock()
		delete(testSpans, name)
		testSpansMu.Unlock()
	})
	return ctx
}

// endTestSpans ends any test span still open when the suite ends; a test's
// cleanup normally ends it first, and ending a span twice is harmless.
func endTestSpans() {
	testSpansMu.Lock()
	defer testSpansMu.Unlock()
	for _, ctx := range testSpans {
		trace.SpanFromContext(ctx).End()
	}
}

// startSpan starts a span named name under t's span. Callers defer the
// returned end function.
func startSpan(t testing.TB, name string, attrs ...attribute.KeyValue) (context.Context, func()) {
	ctx, span := tracer().Start(testContext(t), name, trace.WithAttributes(attrs...))
	return ctx, func() { span.End() }
}

// pagePath is the path and fragment of rawURL, without the per-test host.
func pagePath(rawURL string) string {
	u, err := url.Parse(rawURL)
	if err != nil {
		return rawURL
	}
	path := u.EscapedPath()
	if u.Fragment != "" {
		path += "#" + u.Fragment
	}
	return path
}
