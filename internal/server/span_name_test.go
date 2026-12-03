package server

import (
	"context"
	"net/http"
	"net/http/httptest"
	"testing"

	"go.opentelemetry.io/otel"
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
		// A mount path makes withBasePath copy the request as well.
		{http.MethodGet, "/mounted/explore", "GET /explore"},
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
