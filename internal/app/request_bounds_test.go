package app

import (
	"context"
	"errors"
	"net/http"
	"net/http/httptest"
	"testing"
	"time"

	"github.com/jrduncans/nwsl-season/internal/telemetry/nwslconv"
)

// boundedStack puts bounded routes behind the middleware NewApplication
// wraps them in.
func boundedStack(handler http.Handler) http.Handler {
	return withServerErrorTelemetry(withCacheHeaders(cachePolicy{}, handler))
}

func TestRequestBoundsShedBeyondTheInFlightCap(t *testing.T) {
	_, logs := captureExploreTelemetry(t)
	entered, release := make(chan struct{}), make(chan struct{})
	bounds := newRequestBounds(1, time.Minute)
	handler := bounds.wrap(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/slow" {
			close(entered)
			<-release
		}
		_, _ = w.Write([]byte("ok"))
	}))
	slow := make(chan int)
	go func() {
		response := httptest.NewRecorder()
		handler.ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/slow", nil))
		slow <- response.Code
	}()
	<-entered

	response, span := serveTraced(t, boundedStack(handler), "/fast")
	if response.Code != http.StatusServiceUnavailable || response.Header().Get("Retry-After") != inFlightRetryAfter || response.Header().Get("Cache-Control") != cacheControlNoStore {
		t.Fatalf("over the cap: status %d, Retry-After %q, Cache-Control %q; want an uncached 503 with Retry-After", response.Code, response.Header().Get("Retry-After"), response.Header().Get("Cache-Control"))
	}
	if got := spanAttributes(span)[string(nwslconv.HTTPLoadShedKey)].AsString(); got != nwslconv.HTTPLoadShedInFlight {
		t.Fatalf("nwsl.http.load_shed = %q, want %q", got, nwslconv.HTTPLoadShedInFlight)
	}
	if got := len(logs.named(nwslconv.EventHTTPUnrecordedServerErrorException)); got != 0 {
		t.Fatalf("shedding logged %d unrecorded server errors, want none", got)
	}

	close(release)
	if code := <-slow; code != http.StatusOK {
		t.Fatalf("admitted request: status %d, want 200", code)
	}
	if response, _ := serveTraced(t, boundedStack(handler), "/fast"); response.Code != http.StatusOK {
		t.Fatalf("after the slot freed: status %d, want 200", response.Code)
	}
}

func TestRequestBoundsEndRequestsAtTheDeadline(t *testing.T) {
	_, logs := captureExploreTelemetry(t)
	release := make(chan struct{})
	writeErr := make(chan error, 1)
	bounds := newRequestBounds(1, 20*time.Millisecond)
	handler := bounds.wrap(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path != "/slow" {
			_, _ = w.Write([]byte("ok"))
			return
		}
		<-r.Context().Done()
		<-release
		_, err := w.Write([]byte("too late"))
		writeErr <- err
	}))

	response, span := serveTraced(t, boundedStack(handler), "/slow")
	requireServerErrorSpan(t, span, nwslconv.ErrorCodeHTTPPageLoad, "timeout")
	if response.Code != http.StatusServiceUnavailable || response.Header().Get("Retry-After") != deadlineRetryAfter || response.Header().Get("Cache-Control") != cacheControlNoStore {
		t.Fatalf("past the deadline: status %d, Retry-After %q, Cache-Control %q; want an uncached 503 with Retry-After", response.Code, response.Header().Get("Retry-After"), response.Header().Get("Cache-Control"))
	}
	records := logs.named(nwslconv.EventHTTPPageLoadException)
	if len(records) != 1 {
		t.Fatalf("page load logs = %d, want one for the timeout", len(records))
	}
	if got := len(logs.named(nwslconv.EventHTTPUnrecordedServerErrorException)); got != 0 {
		t.Fatalf("timeout logged %d unrecorded server errors, want none", got)
	}

	// The abandoned handler keeps its slot until it returns.
	if response, _ := serveTraced(t, boundedStack(handler), "/fast"); response.Code != http.StatusServiceUnavailable {
		t.Fatalf("while the abandoned handler runs: status %d, want 503", response.Code)
	}
	close(release)
	if err := <-writeErr; !errors.Is(err, http.ErrHandlerTimeout) {
		t.Fatalf("write after the deadline = %v, want %v", err, http.ErrHandlerTimeout)
	}
	deadline := time.Now().Add(5 * time.Second)
	for len(bounds.slots) != 0 {
		if time.Now().After(deadline) {
			t.Fatal("the abandoned handler's slot was never released")
		}
		time.Sleep(time.Millisecond)
	}
}

func TestRequestBoundsReplayTheHandlersResponse(t *testing.T) {
	handler := newRequestBounds(1, time.Minute).wrap(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/sniffed" {
			_, _ = w.Write([]byte("<!doctype html><title>page</title>"))
			return
		}
		w.Header().Set("X-Test", "kept")
		w.WriteHeader(http.StatusTeapot)
		_, _ = w.Write([]byte("short and stout"))
	}))
	response := httptest.NewRecorder()
	handler.ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/explicit", nil))
	if response.Code != http.StatusTeapot || response.Header().Get("X-Test") != "kept" || response.Body.String() != "short and stout" {
		t.Fatalf("replayed %d %v %q, want the handler's response", response.Code, response.Header(), response.Body.String())
	}

	// Without an explicit status the body goes through Write alone, so the
	// cache policy still sees the detected HTML content type.
	response = httptest.NewRecorder()
	withCacheHeaders(cachePolicy{currentSeason: "2026"}, handler).ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/sniffed", nil))
	if got := response.Header().Get(edgeCacheControlHeader); got != edgeCacheCurrentPage {
		t.Fatalf("edge cache policy = %q, want %q", got, edgeCacheCurrentPage)
	}
}

func TestRequestBoundsPropagatePanics(t *testing.T) {
	bounds := newRequestBounds(1, time.Minute)
	handler := bounds.wrap(http.HandlerFunc(func(http.ResponseWriter, *http.Request) { panic("broken handler") }))
	func() {
		defer func() {
			if recovered := recover(); recovered != "broken handler" {
				t.Fatalf("recovered %v, want the handler's panic", recovered)
			}
		}()
		handler.ServeHTTP(httptest.NewRecorder(), httptest.NewRequest(http.MethodGet, "/", nil))
	}()
	if got := len(bounds.slots); got != 0 {
		t.Fatalf("busy slots after a panic = %d, want 0", got)
	}
}

// Route values survive the request copy the bounds hand the handler.
func TestRequestBoundsKeepRouteValues(t *testing.T) {
	mux := http.NewServeMux()
	got := make(chan string, 1)
	mux.Handle("GET /teams/{id}", newRequestBounds(1, time.Minute).wrap(http.HandlerFunc(func(_ http.ResponseWriter, r *http.Request) {
		got <- r.PathValue("id") + " " + r.Pattern
	})))
	mux.ServeHTTP(httptest.NewRecorder(), httptest.NewRequest(http.MethodGet, "/teams/alpha", nil).WithContext(context.Background()))
	if value := <-got; value != "alpha GET /teams/{id}" {
		t.Fatalf("path value and pattern = %q", value)
	}
}
