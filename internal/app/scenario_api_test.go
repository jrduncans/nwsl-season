package app

import (
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"
)

func scenarioTestApplication(options Options) *Application {
	return NewApplication(fakeStore{season: testSeasonData()}, defaultOptions(Options{Rules: testRules(30), ForecastIterations: 20, Location: time.UTC, Turnstile: options.Turnstile}))
}

const forecastScenarioTarget = "/api/seasons/2026/regular-season/forecast?p=future-1%3Ah"

func TestScenarioEndpointRefusesRequestsFromElsewhere(t *testing.T) {
	application := scenarioTestApplication(Options{})
	for _, site := range []string{"", "cross-site", "same-site", "none"} {
		request := httptest.NewRequest(http.MethodGet, forecastScenarioTarget, nil)
		if site != "" {
			request.Header.Set("Sec-Fetch-Site", site)
		}
		response := httptest.NewRecorder()
		application.ServeHTTP(response, request)
		if response.Code != http.StatusForbidden || response.Header().Get("X-Robots-Tag") != "noindex" {
			t.Errorf("Sec-Fetch-Site %q: status %d, X-Robots-Tag %q", site, response.Code, response.Header().Get("X-Robots-Tag"))
		}
	}
}

func TestScenarioEndpointServesOnlyTheScenarioRoot(t *testing.T) {
	response := httptest.NewRecorder()
	scenarioTestApplication(Options{}).ServeHTTP(response, sameOriginRequest(forecastScenarioTarget))
	if response.Code != http.StatusOK {
		t.Fatalf("status %d: %s", response.Code, response.Body.String())
	}
	body := response.Body.String()
	if response.Header().Get("X-Robots-Tag") != "noindex" {
		t.Error("scenario response is indexable")
	}
	if strings.Contains(body, "<html") || strings.Contains(body, "site-nav") {
		t.Error("scenario response rendered the whole page")
	}
	requireElements(t, body, "[data-scenario-root]", "ul.forecast-assumptions li")
	// Links inside resolve against the page, not the endpoint.
	requireAttr(t, body, "[data-scenario-root]", "data-scenario-api", "../../../api/seasons/2026/regular-season/forecast")
}

func TestScenarioEndpointRefusesEmptyAndNonCanonicalQueries(t *testing.T) {
	application := scenarioTestApplication(Options{})
	for _, target := range []string{
		"/api/seasons/2026/regular-season/forecast",
		"/api/seasons/2026/regular-season/forecast?p=future-1:h",
		"/api/seasons/2026/regular-season/forecast?p=future-1%3Ah&x=1",
		"/api/seasons/2026/regular-season/forecast?p=future-2%3Ad&p=future-1%3Ah",
		"/api/seasons/2026/regular-season/forecast?v=2&p=future-1%3Ah",
	} {
		response := httptest.NewRecorder()
		application.ServeHTTP(response, sameOriginRequest(target))
		if response.Code != http.StatusBadRequest {
			t.Errorf("%s: status %d, want 400", target, response.Code)
		}
	}
}

func TestScenarioEndpointShedsLoadWhenCalculationsAreBusy(t *testing.T) {
	application := scenarioTestApplication(Options{})
	// A calculated scenario is cached and needs no slot.
	cached := "/api/seasons/2026/regular-season/forecast?p=future-1%3Aa"
	first := httptest.NewRecorder()
	application.ServeHTTP(first, sameOriginRequest(cached))
	if first.Code != http.StatusOK {
		t.Fatalf("first calculation: status %d", first.Code)
	}
	for range cap(application.app.scenarioCalculations) {
		application.app.scenarioCalculations <- struct{}{}
	}
	response := httptest.NewRecorder()
	application.ServeHTTP(response, sameOriginRequest(forecastScenarioTarget))
	if response.Code != http.StatusServiceUnavailable || response.Header().Get("Retry-After") == "" {
		t.Fatalf("busy: status %d, Retry-After %q", response.Code, response.Header().Get("Retry-After"))
	}
	response = httptest.NewRecorder()
	application.ServeHTTP(response, sameOriginRequest(cached))
	if response.Code != http.StatusOK {
		t.Fatalf("cached scenario while busy: status %d", response.Code)
	}
	// Pages never take a scenario slot.
	response = httptest.NewRecorder()
	application.ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/seasons/2026/regular-season/forecast", nil))
	if response.Code != http.StatusOK {
		t.Fatalf("baseline page while busy: status %d", response.Code)
	}
}

func TestScenarioEndpointServesOnlyScenarioPages(t *testing.T) {
	application := scenarioTestApplication(Options{})
	for _, target := range []string{
		"/api/seasons/2026/regular-season?p=future-1%3Ah",
		"/api/seasons/2026/regular-season/clinching/rest-of-season?p=future-1%3Ah",
		"/api/seasons/2026/regular-season/fixtures?p=future-1%3Ah",
	} {
		response := httptest.NewRecorder()
		application.ServeHTTP(response, sameOriginRequest(target))
		if response.Code != http.StatusNotFound {
			t.Errorf("%s: status %d, want 404", target, response.Code)
		}
	}
}

func TestScenarioEndpointVerifiesTurnstileWhenConfigured(t *testing.T) {
	var verified []string
	siteverify := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		_ = r.ParseForm()
		verified = append(verified, r.PostForm.Get("response"))
		if r.PostForm.Get("secret") == "test-secret" && r.PostForm.Get("response") == "good-token" {
			_, _ = w.Write([]byte(`{"success":true}`))
			return
		}
		_, _ = w.Write([]byte(`{"success":false}`))
	}))
	defer siteverify.Close()
	application := scenarioTestApplication(Options{Turnstile: &TurnstileOptions{SiteKey: "test-site-key", Secret: "test-secret", verifyURL: siteverify.URL}})
	for _, test := range []struct {
		token string
		code  int
	}{
		{"", http.StatusForbidden},
		{"bad-token", http.StatusForbidden},
		{"good-token", http.StatusOK},
	} {
		request := sameOriginRequest(forecastScenarioTarget)
		if test.token != "" {
			request.Header.Set(turnstileTokenHeader, test.token)
		}
		response := httptest.NewRecorder()
		application.ServeHTTP(response, request)
		if response.Code != test.code {
			t.Errorf("token %q: status %d, want %d", test.token, response.Code, test.code)
		}
	}
	if len(verified) != 2 {
		t.Errorf("Siteverify calls = %q, want one per token sent", verified)
	}
	page := httptest.NewRecorder()
	application.ServeHTTP(page, httptest.NewRequest(http.MethodGet, "/seasons/2026/regular-season/forecast", nil))
	requireAttr(t, page.Body.String(), "[data-scenario-root]", "data-turnstile-sitekey", "test-site-key")
	if csp := page.Header().Get("Content-Security-Policy"); !strings.Contains(csp, turnstileOrigin) {
		t.Errorf("CSP %q does not allow Turnstile", csp)
	}
}

func TestScenarioPagesHaveNoLinksThatCalculate(t *testing.T) {
	application := scenarioTestApplication(Options{})
	for _, target := range []string{
		"/seasons/2026/regular-season/forecast",
		"/seasons/2026/regular-season/clinching",
	} {
		response := httptest.NewRecorder()
		application.ServeHTTP(response, httptest.NewRequest(http.MethodGet, target, nil))
		if response.Code != http.StatusOK {
			t.Fatalf("%s: status %d", target, response.Code)
		}
		for _, link := range find(t, response.Body.String(), "a") {
			if href := attr(link, "href"); strings.Contains(href, "?") || strings.Contains(href, "api/") {
				t.Errorf("%s: link %q", target, href)
			}
		}
		forbidElements(t, response.Body.String(), "form[action]")
	}
}
