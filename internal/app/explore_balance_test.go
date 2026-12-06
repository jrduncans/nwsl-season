package app

import (
	"net/http"
	"testing"

	"github.com/jrduncans/nwsl-season/internal/cache"
)

// Scoring balance is the default chart, with a 5-match average, so the venue
// record tiles stay hidden until explore.js draws single matches.
func TestExploreSeasonBalanceTilesAndRolling(t *testing.T) {
	t.Parallel()
	archive := testArchive(t, map[string]archiveState{"2025": {Lifecycle: cache.SourceScopeCompleted, Goals: 3, XGCovered: 19}})
	code, body := getPage(t, archive, "/explore/match-by-match/alpha/2025")
	if code != http.StatusOK {
		t.Fatal(code)
	}
	requireAttr(t, body, "[data-trend-margin-tiles]", "hidden", "")
	requireAttr(t, body, "[data-season-trend-note]", "hidden", "")
	requireText(t, body, "[data-trend-headings]", "Points", "xG for", "xG against", "xPoints")
}
