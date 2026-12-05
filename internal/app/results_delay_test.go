package app

import (
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/fixtures"
)

func TestResultsDueSince(t *testing.T) {
	now := time.Date(2026, 9, 12, 20, 0, 0, 0, time.UTC)
	game := func(status string, kickoff time.Time) cache.Game {
		return cache.Game{Status: status, KickoffUTC: kickoff.Format("2006-01-02 15:04:05 MST")}
	}
	for _, test := range []struct {
		name  string
		games []cache.Game
		want  string
	}{
		{"no games", nil, ""},
		{"only finished or abandoned", []cache.Game{game(fixtures.CompletedStatus, now.Add(-3*time.Hour)), game(fixtures.AbandonedStatus, now.Add(-4*time.Hour))}, ""},
		{"earliest unfinished, past or future", []cache.Game{game(fixtures.PreMatchStatus, now.Add(48*time.Hour)), game(fixtures.PreMatchStatus, now.Add(-3*time.Hour)), game(fixtures.CompletedStatus, now.Add(-5*time.Hour))}, "2026-09-12T17:00:00Z"},
		{"only upcoming", []cache.Game{game(fixtures.PreMatchStatus, now.Add(26*time.Hour)), game(fixtures.PreMatchStatus, now.Add(2*time.Hour))}, "2026-09-12T22:00:00Z"},
		// A match still unfinished days after kickoff was postponed.
		{"skips likely postponements", []cache.Game{game(fixtures.PreMatchStatus, now.Add(-resultsDueLookback-time.Hour)), game(fixtures.PreMatchStatus, now.Add(24*time.Hour))}, "2026-09-13T20:00:00Z"},
		{"skips unparsable kickoffs", []cache.Game{{Status: fixtures.PreMatchStatus, KickoffUTC: "soon"}}, ""},
	} {
		t.Run(test.name, func(t *testing.T) {
			if got := resultsDueSince(test.games, now); got != test.want {
				t.Fatalf("resultsDueSince = %q, want %q", got, test.want)
			}
		})
	}
}

// Season pages carry the earliest unfinished kickoff for standings.js; the
// notice stays hidden until the script decides the match is overdue.
func TestSeasonPagesCarryTheResultsDelayCheck(t *testing.T) {
	data := testSeasonData()
	soon := time.Now().Add(time.Hour).UTC().Truncate(time.Second)
	for i := range data.Games {
		if data.Games[i].Status == fixtures.PreMatchStatus {
			data.Games[i].KickoffUTC = soon.Format("2006-01-02 15:04:05 MST")
			break
		}
	}
	handler := NewHandlerWithOptions(fakeStore{season: data}, Options{Rules: testRules(30), Location: time.UTC, ForecastIterations: 20})
	for _, path := range []string{"/seasons/2026/regular-season", "/seasons/2026/regular-season/fixtures"} {
		response := httptest.NewRecorder()
		handler.ServeHTTP(response, httptest.NewRequest(http.MethodGet, path, nil))
		if response.Code != http.StatusOK {
			t.Fatalf("%s: status %d", path, response.Code)
		}
		want := `data-results-due="` + soon.Format(time.RFC3339) + `" hidden`
		if !strings.Contains(response.Body.String(), want) {
			t.Errorf("%s does not carry %s", path, want)
		}
	}

	response := httptest.NewRecorder()
	NewHandlerWithOptions(&archiveHTTPStore{}, Options{ForecastIterations: 20}).ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/explore", nil))
	if strings.Contains(response.Body.String(), "data-results-due") {
		t.Error("Explore carries the results delay check")
	}
}
