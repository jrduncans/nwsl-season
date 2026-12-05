package app

import (
	"time"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/fixtures"
)

// resultsDueLookback skips unfinished matches that kicked off this long
// before the render. A match still PreMatch days after its kickoff was
// almost certainly postponed, and it would otherwise show the delay notice
// on every page until ASA moves it.
const resultsDueLookback = 72 * time.Hour

// resultsDueSince is the earliest kickoff, as RFC 3339 UTC, among games not
// yet finished at now, skipping those that kicked off more than
// resultsDueLookback before now. "" means none. Pages carry it so
// standings.js can show the "results may be delayed" notice once that match
// should have finished: on a copy the edge kept while the server was down, or
// while ASA is slow to publish a result.
func resultsDueSince(games []cache.Game, now time.Time) string {
	var earliest time.Time
	for _, game := range games {
		if game.Status != fixtures.PreMatchStatus {
			continue
		}
		kickoff, err := fixtures.ParseKickoff(game.KickoffUTC)
		if err != nil || kickoff.Before(now.Add(-resultsDueLookback)) {
			continue
		}
		if earliest.IsZero() || kickoff.Before(earliest) {
			earliest = kickoff
		}
	}
	if earliest.IsZero() {
		return ""
	}
	return earliest.UTC().Format(time.RFC3339)
}
