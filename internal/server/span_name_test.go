package server

import (
	"context"
	"net/http"
	"net/http/httptest"
	"testing"

	"go.opentelemetry.io/otel"
	"go.opentelemetry.io/otel/propagation"
	sdktrace "go.opentelemetry.io/otel/sdk/trace"
	"go.opentelemetry.io/otel/sdk/trace/tracetest"
	"go.opentelemetry.io/otel/trace"
)

// TestServerSpansAreNamedByRoute serves through the composed production
// handler, because middleware that copies the request hides the route the mux
// matched from the span namer.
func TestServerSpansAreNamedByRoute(t *testing.T) {
	fake := newCountingASA(t, false, 0)
	srv := buildTestServer(t, testConfig(t, fake.server.URL), Options{})

	exporter := tracetest.NewInMemoryExporter()
	provider := sdktrace.NewTracerProvider(sdktrace.WithSyncer(exporter))
	previous := otel.GetTracerProvider()
	otel.SetTracerProvider(provider)
	t.Cleanup(func() {
		otel.SetTracerProvider(previous)
		_ = provider.Shutdown(context.Background())
	})

	for _, test := range []struct {
		method, target, want string
	}{
		{http.MethodGet, "/healthz", "GET /healthz"},
		{http.MethodGet, "/explore", "GET /explore"},
		{http.MethodGet, "/explore/scoring-trend?metric=xg", "GET /explore/{slug}"},
		{http.MethodGet, "/seasons/2026/regular-season/fixtures", "GET /seasons/{season}/{stage}/fixtures"},
		// The mux matches HEAD to GET patterns, and "GET /" catches every
		// path that has no route of its own.
		{http.MethodHead, "/healthz", "GET /healthz"},
		{http.MethodGet, "/no-such-page", "GET /"},
		// No pattern: another method, or an answer given before the mux.
		{http.MethodPost, "/explore", "POST unknown_route"},
		{http.MethodGet, "/explore/", "GET unknown_route"},
	} {
		t.Run(test.method+" "+test.target, func(t *testing.T) {
			exporter.Reset()
			srv.Handler().ServeHTTP(httptest.NewRecorder(), httptest.NewRequest(test.method, test.target, nil))
			var names []string
			for _, span := range exporter.GetSpans() {
				if span.SpanKind == trace.SpanKindServer {
					names = append(names, span.Name)
				}
			}
			if len(names) != 1 || names[0] != test.want {
				t.Errorf("server span names = %q, want [%q]", names, test.want)
			}
		})
	}
}

// TestClientTraceparentDoesNotDecideSampling serves a request that claims to
// belong to an unsampled trace. The server starts its own trace, links the
// caller's, and still samples it.
func TestClientTraceparentDoesNotDecideSampling(t *testing.T) {
	fake := newCountingASA(t, false, 0)
	srv := buildTestServer(t, testConfig(t, fake.server.URL), Options{})

	exporter := tracetest.NewInMemoryExporter()
	provider := sdktrace.NewTracerProvider(sdktrace.WithSyncer(exporter))
	previous := otel.GetTracerProvider()
	otel.SetTracerProvider(provider)
	t.Cleanup(func() {
		otel.SetTracerProvider(previous)
		_ = provider.Shutdown(context.Background())
	})

	// The production propagator, which telemetry.Setup installs.
	previousPropagator := otel.GetTextMapPropagator()
	otel.SetTextMapPropagator(propagation.NewCompositeTextMapPropagator(propagation.TraceContext{}, propagation.Baggage{}))
	t.Cleanup(func() { otel.SetTextMapPropagator(previousPropagator) })

	const callerTrace = "4bf92f3577b34da6a3ce929d0e0e4736"
	request := httptest.NewRequest(http.MethodGet, "/healthz", nil)
	request.Header.Set("traceparent", "00-"+callerTrace+"-00f067aa0c5902b7-00")
	srv.Handler().ServeHTTP(httptest.NewRecorder(), request)

	var served []tracetest.SpanStub
	for _, span := range exporter.GetSpans() {
		if span.SpanKind == trace.SpanKindServer {
			served = append(served, span)
		}
	}
	if len(served) != 1 {
		t.Fatalf("recorded %d server spans for a request marked unsampled, want 1", len(served))
	}
	span := served[0]
	if got := span.SpanContext.TraceID().String(); got == callerTrace {
		t.Error("server span joined the caller's trace")
	}
	if span.Parent.IsValid() {
		t.Errorf("server span has the caller's span as parent %s", span.Parent.SpanID())
	}
	if len(span.Links) != 1 || span.Links[0].SpanContext.TraceID().String() != callerTrace {
		t.Errorf("links = %+v, want one to the caller's trace", span.Links)
	}
}
