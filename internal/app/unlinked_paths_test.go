package app

import (
	"net/http"
	"net/http/httptest"
	"slices"
	"strings"
	"testing"
	"time"
)

// A "*" address must redirect as a real team's does, since a published copy
// uses its answer for every team.
func TestUnlinkedPathsRedirectOnADecidedStage(t *testing.T) {
	handler := NewHandlerWithOptions(fakeStore{season: testSeasonData()}, Options{CurrentSeason: "2026", Location: time.UTC})
	redirect := func(path string) (int, string) {
		response := httptest.NewRecorder()
		handler.ServeHTTP(response, httptest.NewRequest(http.MethodGet, path, http.NoBody))
		return response.Code, response.Header().Get("Location")
	}
	paths := UnlinkedPaths()
	const stage = "/seasons/2016/regular-season"
	var checked int
	for _, path := range paths {
		suffix, ok := strings.CutPrefix(path, stage)
		// Matches have their own page until the store shows otherwise.
		if !ok || suffix == "/fixtures" {
			continue
		}
		checked++
		want := http.StatusTemporaryRedirect
		if suffix == "/model-evaluation" {
			want = http.StatusPermanentRedirect
		}
		if code, location := redirect(path); code != want || location == "" {
			t.Errorf("%s: status %d to %q, want %d", path, code, location, want)
		}
	}
	if checked < 10 {
		t.Errorf("only %d paths on a decided stage: %v", checked, paths)
	}
	if !slices.Contains(paths, stage+"/clinching/*") {
		t.Fatal("no address stands for every clinching team page")
	}
	anyCode, anyLocation := redirect(stage + "/clinching/*")
	teamCode, teamLocation := redirect(stage + "/clinching/portland-thorns")
	if anyCode != teamCode || anyLocation != teamLocation {
		t.Errorf("* redirects %d to %q, a team %d to %q", anyCode, anyLocation, teamCode, teamLocation)
	}
}

func TestUnlinkedPathsCoverFormerSlugs(t *testing.T) {
	for id, slug := range exploreTeamSlugs {
		if len(slug.Former) > 0 {
			t.Errorf("team %s has a former slug %v: add its redirects to UnlinkedPaths, or published copies of the site lose them", id, slug.Former)
		}
	}
}

// Compare teams at the season that /explore shows is a page that no page
// links, and so is the current season's before its first result.
func TestUnlinkedPathsHaveCompareTeamsForEachRegularSeason(t *testing.T) {
	paths := UnlinkedPaths()
	for _, season := range []string{"2016", "2025", "2026"} {
		if !slices.Contains(paths, "/explore/"+season) {
			t.Errorf("no /explore/%s in %v", season, paths)
		}
	}
	// The NWSL had no regular season in 2020.
	if slices.Contains(paths, "/explore/2020") {
		t.Error("/explore/2020 names a season without a regular season")
	}
}

// explore.js names the season in Match by match's address when it isn't the
// default one, whether or not the team played in it.
func TestUnlinkedPathsHaveMatchByMatchForEachTeamAndSeason(t *testing.T) {
	paths := UnlinkedPaths()
	for _, path := range []string{"portland-thorns/2016", "portland-thorns/2026", "angel-city/2016"} {
		if !slices.Contains(paths, "/explore/match-by-match/"+path) {
			t.Errorf("no /explore/match-by-match/%s", path)
		}
	}
}
