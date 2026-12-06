package app

import (
	"context"
	"fmt"
	"net/http"
	"net/http/httptest"
	"reflect"
	"testing"
	"time"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/telemetry"
	"github.com/jrduncans/nwsl-season/internal/telemetry/nwslconv"
	"go.opentelemetry.io/contrib/instrumentation/net/http/otelhttp"
	"go.opentelemetry.io/otel/attribute"
	"go.opentelemetry.io/otel/codes"
	otellog "go.opentelemetry.io/otel/log"
	sdktrace "go.opentelemetry.io/otel/sdk/trace"
	"go.opentelemetry.io/otel/sdk/trace/tracetest"
)

// serveTraced serves one request through otelhttp, as production does, and
// returns the response with the request's server span.
func serveTraced(t *testing.T, handler http.Handler, target string) (*httptest.ResponseRecorder, tracetest.SpanStub) {
	t.Helper()
	exporter := tracetest.NewInMemoryExporter()
	provider := sdktrace.NewTracerProvider(sdktrace.WithSyncer(exporter))
	t.Cleanup(func() { _ = provider.Shutdown(context.Background()) })
	response := httptest.NewRecorder()
	otelhttp.NewHandler(handler, "HTTP server", otelhttp.WithTracerProvider(provider)).ServeHTTP(response, httptest.NewRequest(http.MethodGet, target, nil))
	spans := exporter.GetSpans()
	if len(spans) != 1 {
		t.Fatalf("exported spans = %d, want 1", len(spans))
	}
	return response, spans[0]
}

// requireServerErrorSpan checks the classification a failed request keeps.
// otelhttp sets the status again after the handler returns, which clears the
// description, so the message lives on the correlated exception log.
func requireServerErrorSpan(t *testing.T, span tracetest.SpanStub, code, errorType string) {
	t.Helper()
	if span.Status.Code != codes.Error {
		t.Errorf("span status = %v, want error", span.Status.Code)
	}
	attributes := spanAttributes(span)
	if got := attributes["nwsl.error.code"].AsString(); got != code {
		t.Errorf("nwsl.error.code = %q, want %q", got, code)
	}
	if got := attributes["error.type"].AsString(); got != errorType {
		t.Errorf("error.type = %q, want %q", got, errorType)
	}
}

func TestSeasonPageServerErrorRecordsItsCause(t *testing.T) {
	handler := NewHandlerWithOptions(fakeStore{}, Options{CurrentSeason: "2026", Location: time.UTC})
	response, span := serveTraced(t, handler, "/seasons/2026/regular-season")
	if response.Code != http.StatusInternalServerError {
		t.Fatalf("status = %d, want 500", response.Code)
	}
	requireServerErrorSpan(t, span, nwslconv.ErrorCodeHTTPPageLoad, telemetry.ErrorTypeInvalidData)
}

func TestUncatalogedSeasonNotFoundIsNotASpanError(t *testing.T) {
	handler := NewHandlerWithOptions(fakeStore{}, Options{CurrentSeason: "2026", Location: time.UTC})
	response, span := serveTraced(t, handler, "/seasons/2026../regular-season")
	if response.Code != http.StatusNotFound {
		t.Fatalf("status = %d, want 404", response.Code)
	}
	if span.Status.Code == codes.Error {
		t.Errorf("span status = error %q, want unset for a 404", span.Status.Description)
	}
	if _, found := spanAttributes(span)["nwsl.error.code"]; found {
		t.Error("404 span carries nwsl.error.code")
	}
}

func TestUnexplainedServerErrorIsRecordedBySafetyNet(t *testing.T) {
	handler := withServerErrorTelemetry(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		http.Error(w, "boom", http.StatusBadGateway)
	}))
	response, span := serveTraced(t, handler, "/anything")
	if response.Code != http.StatusBadGateway {
		t.Fatalf("status = %d, want 502", response.Code)
	}
	requireServerErrorSpan(t, span, nwslconv.ErrorCodeHTTPUnrecordedServerError, telemetry.ErrorTypeOther)
}

func TestSafetyNetKeepsTheHandlersRecordedCause(t *testing.T) {
	handler := withServerErrorTelemetry(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		recordPageLoadError(r, context.DeadlineExceeded, telemetry.ErrorTypeOther)
		http.Error(w, "slow", http.StatusServiceUnavailable)
	}))
	_, span := serveTraced(t, handler, "/anything")
	requireServerErrorSpan(t, span, nwslconv.ErrorCodeHTTPPageLoad, telemetry.ErrorTypeTimeout)
}

func TestSafetyNetRecordsPanicsAndRepanics(t *testing.T) {
	handler := withServerErrorTelemetry(http.HandlerFunc(func(http.ResponseWriter, *http.Request) {
		panic("broken handler")
	}))
	exporter := tracetest.NewInMemoryExporter()
	provider := sdktrace.NewTracerProvider(sdktrace.WithSyncer(exporter))
	t.Cleanup(func() { _ = provider.Shutdown(context.Background()) })
	func() {
		defer func() {
			if recover() == nil {
				t.Error("panic was swallowed, want it re-raised for net/http")
			}
		}()
		otelhttp.NewHandler(handler, "HTTP server", otelhttp.WithTracerProvider(provider)).ServeHTTP(httptest.NewRecorder(), httptest.NewRequest(http.MethodGet, "/anything", nil))
	}()
	spans := exporter.GetSpans()
	if len(spans) != 1 {
		t.Fatalf("exported spans = %d, want 1", len(spans))
	}
	requireServerErrorSpan(t, spans[0], nwslconv.ErrorCodeHTTPUnrecordedServerError, telemetry.ErrorTypeOther)
}

// panickingStore makes the matched standings route panic. (Explore's
// snapshot build recovers its own panics; see
// TestExploreSnapshotCacheSurvivesPanics.)
type panickingStore struct{ archiveHTTPStore }

func (*panickingStore) Season(context.Context, string, string) (cache.SeasonData, error) {
	panic("broken store")
}

func (*panickingStore) Status(context.Context, string, string) (cache.Status, error) {
	panic("broken store")
}

// otelhttp names spans only after the handler returns, so a panicking
// request's span gets its route from the safety net.
func TestPanickingRequestKeepsItsRoute(t *testing.T) {
	for _, target := range []string{"/"} {
		t.Run(target, func(t *testing.T) {
			handler := NewHandlerWithOptions(&panickingStore{}, Options{CurrentSeason: "2026", Location: time.UTC})
			exporter := tracetest.NewInMemoryExporter()
			provider := sdktrace.NewTracerProvider(sdktrace.WithSyncer(exporter))
			t.Cleanup(func() { _ = provider.Shutdown(context.Background()) })
			var request *http.Request
			capture := http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				request = r
				handler.ServeHTTP(w, r)
			})
			func() {
				defer func() {
					if recovered := recover(); recovered != "broken store" {
						t.Errorf("recovered %v, want the original panic", recovered)
					}
				}()
				otelhttp.NewHandler(capture, "HTTP server", otelhttp.WithTracerProvider(provider)).ServeHTTP(httptest.NewRecorder(), httptest.NewRequest(http.MethodGet, target, nil))
			}()
			if request.Pattern != "GET /" {
				t.Errorf("request pattern = %q, want GET /", request.Pattern)
			}
			spans := exporter.GetSpans()
			if len(spans) != 1 {
				t.Fatalf("exported spans = %d, want 1", len(spans))
			}
			if spans[0].Name != "GET /" {
				t.Errorf("span name = %q, want GET /", spans[0].Name)
			}
			requireServerErrorSpan(t, spans[0], nwslconv.ErrorCodeHTTPUnrecordedServerError, telemetry.ErrorTypeOther)
		})
	}
}

func TestSuccessfulResponseIsNotRecorded(t *testing.T) {
	handler := withServerErrorTelemetry(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		_, _ = w.Write([]byte("ok"))
	}))
	_, span := serveTraced(t, handler, "/anything")
	if span.Status.Code == codes.Error {
		t.Errorf("span status = error, want unset")
	}
}

// serverErrorLogAttributes returns each nwsl.http.server_error log's
// attributes by key.
func serverErrorLogAttributes(logs *exploreLogExporter) []map[string]string {
	var found []map[string]string
	for _, record := range logs.named(nwslconv.EventHTTPServerError) {
		attributes := map[string]string{}
		record.WalkAttributes(func(kv attribute.KeyValue) bool {
			attributes[string(kv.Key)] = kv.Value.String()
			return true
		})
		if record.Severity() != otellog.SeverityError {
			attributes["unexpected"] = fmt.Sprintf("severity %v", record.Severity())
		}
		found = append(found, attributes)
	}
	return found
}

// Every server-error response other than load shedding logs one
// nwsl.http.server_error, with or without a recorded cause; logs are never
// sampled, so alerts can count them exactly.
func TestServerErrorResponsesLogOneServerError(t *testing.T) {
	for _, tc := range []struct {
		name    string
		handler http.HandlerFunc
		want    []map[string]string
	}{
		{"unexplained", func(w http.ResponseWriter, _ *http.Request) {
			http.Error(w, "boom", http.StatusBadGateway)
		}, []map[string]string{{"http.request.method": "GET", "http.response.status_code": "502"}}},
		{"recorded cause", func(w http.ResponseWriter, r *http.Request) {
			recordPageLoadError(r, context.DeadlineExceeded, telemetry.ErrorTypeOther)
			http.Error(w, "slow", http.StatusServiceUnavailable)
		}, []map[string]string{{"http.request.method": "GET", "http.response.status_code": "503"}}},
		{"load shedding", func(w http.ResponseWriter, r *http.Request) {
			shedLoad(w, r, nwslconv.HTTPLoadShedInFlight, "busy", "1")
		}, nil},
		{"not found", func(w http.ResponseWriter, r *http.Request) {
			http.NotFound(w, r)
		}, nil},
		{"success", func(w http.ResponseWriter, _ *http.Request) {
			_, _ = w.Write([]byte("ok"))
		}, nil},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, logs := captureExploreTelemetry(t)
			serveTraced(t, withServerErrorTelemetry(tc.handler), "/anything")
			if got := serverErrorLogAttributes(logs); !reflect.DeepEqual(got, tc.want) {
				t.Fatalf("server error logs = %v, want %v", got, tc.want)
			}
		})
	}
}

func TestServerErrorLogNamesTheRoute(t *testing.T) {
	_, logs := captureExploreTelemetry(t)
	handler := NewHandlerWithOptions(fakeStore{}, Options{CurrentSeason: "2026", Location: time.UTC})
	serveTraced(t, handler, "/seasons/2026/regular-season")
	want := []map[string]string{{"http.request.method": "GET", "http.route": "GET /seasons/{season}/{stage}", "http.response.status_code": "500"}}
	if got := serverErrorLogAttributes(logs); !reflect.DeepEqual(got, want) {
		t.Fatalf("server error logs = %v, want %v", got, want)
	}
}

func TestPanickingRequestLogsAServerError(t *testing.T) {
	_, logs := captureExploreTelemetry(t)
	handler := withServerErrorTelemetry(http.HandlerFunc(func(http.ResponseWriter, *http.Request) {
		panic("broken handler")
	}))
	func() {
		defer func() { _ = recover() }()
		handler.ServeHTTP(httptest.NewRecorder(), httptest.NewRequest(http.MethodGet, "/anything", nil))
	}()
	want := []map[string]string{{"http.request.method": "GET"}}
	if got := serverErrorLogAttributes(logs); !reflect.DeepEqual(got, want) {
		t.Fatalf("server error logs = %v, want %v", got, want)
	}
}
