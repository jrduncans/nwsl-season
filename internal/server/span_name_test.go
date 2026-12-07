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

	"github.com/jrduncans/nwsl-season/internal/telemetry"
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

// TestProxyTraceparentParentsTheServerSpan serves a request whose proxy sent
// a traceparent marked unsampled. The server span joins the proxy's trace as
// its child, but the sampler, not the flag, decides it is sampled.
func TestProxyTraceparentParentsTheServerSpan(t *testing.T) {
	fake := newCountingASA(t, false, 0)
	srv := buildTestServer(t, testConfig(t, fake.server.URL), Options{})

	exporter := tracetest.NewInMemoryExporter()
	provider := sdktrace.NewTracerProvider(sdktrace.WithSyncer(exporter), sdktrace.WithSampler(telemetry.NewPublicRequestSampler(telemetry.PublicTraceRate)))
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

	const proxyTrace, proxySpan = "4bf92f3577b34da6a3ce929d0e0e4736", "00f067aa0c5902b7"
	request := httptest.NewRequest(http.MethodGet, "/healthz", nil)
	request.Header.Set("traceparent", "00-"+proxyTrace+"-"+proxySpan+"-00")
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
	if got := span.SpanContext.TraceID().String(); got != proxyTrace {
		t.Errorf("server span trace = %s, want the proxy's %s", got, proxyTrace)
	}
	if got := span.Parent.SpanID().String(); !span.Parent.IsRemote() || got != proxySpan {
		t.Errorf("server span parent = %s (remote %t), want the proxy's span %s", got, span.Parent.IsRemote(), proxySpan)
	}
	if len(span.Links) != 0 {
		t.Errorf("links = %+v, want none", span.Links)
	}
}
