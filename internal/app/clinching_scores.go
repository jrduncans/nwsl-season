package app

import (
	"context"
	"slices"
	"strings"
	"sync"
	"time"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/competition"
	"github.com/jrduncans/nwsl-season/internal/fixtures"
	"github.com/jrduncans/nwsl-season/internal/scenarios"
	"github.com/jrduncans/nwsl-season/internal/standings"
)

type scenarioHistory struct {
	Maximum int
	// Goals is the most one team has scored in a match.
	Goals         int
	Scope, Cutoff string
}

// marginSeason is what the comparison keeps of one verified complete prior
// regular season, so the archive is scanned once rather than per request.
type marginSeason struct {
	Season, Latest string
	Maximum, Goals int
}

// marginSeasons summarizes seasons with verified official inventories and
// completed valid results, including source-backed awarded scores.
func marginSeasons(archive []cache.HistoricalSeason) []marginSeason {
	out := []marginSeason{}
	for _, season := range archive {
		if season.Entry.Stage != "Regular Season" || season.Readiness == nil || season.Readiness.Completeness != cache.InventoryCompletenessComplete || season.Readiness.Scope.Lifecycle != cache.SourceScopeCompleted || len(season.Data.Games) == 0 {
			continue
		}
		summary, valid := marginSeason{Season: season.Entry.Season}, true
		for _, g := range season.Data.Games {
			kickoff, err := fixtures.ParseKickoff(g.KickoffUTC)
			if err != nil || g.Status != standings.CompletedStatus || !g.HomeScore.Valid || !g.AwayScore.Valid || g.HomeScore.Int64 < 0 || g.AwayScore.Int64 < 0 {
				valid = false
				break
			}
			summary.Maximum = max(summary.Maximum, absInt(int(g.HomeScore.Int64-g.AwayScore.Int64)))
			summary.Goals = max(summary.Goals, int(g.HomeScore.Int64), int(g.AwayScore.Int64))
			summary.Latest = max(summary.Latest, kickoff.UTC().Format("2006-01-02"))
		}
		awards, complete := historicalMarginInventory(season)
		if !complete {
			continue
		}
		for _, award := range awards {
			summary.Maximum = max(summary.Maximum, award.WinnerGoals-award.LoserGoals)
			summary.Goals = max(summary.Goals, award.WinnerGoals)
		}
		if valid {
			out = append(out, summary)
		}
	}
	return out
}

// historicalMarginInventory uses the same official inventory policy as cache
// readiness, source refresh validation and season-page finality.
func historicalMarginInventory(season cache.HistoricalSeason) ([]competition.OutcomeAward, bool) {
	appearances := map[string]int{}
	for _, game := range season.Data.Games {
		appearances[game.HomeTeamID]++
		appearances[game.AwayTeamID]++
	}
	awards, err := competition.ReconcileInventory(season.Entry.Season, season.Entry.Stage, season.Entry.Inventory, len(season.Data.Games), appearances)
	return awards, err == nil
}

// marginHistoryBefore is a scoped comparison, never an all-time record: seasons
// from cutoff onward are future observations and are excluded.
func marginHistoryBefore(summaries []marginSeason, cutoff string) scenarioHistory {
	h := scenarioHistory{}
	seasons := []string{}
	for _, s := range summaries {
		if s.Season >= cutoff {
			continue
		}
		h.Maximum, h.Goals = max(h.Maximum, s.Maximum), max(h.Goals, s.Goals)
		h.Cutoff = max(h.Cutoff, s.Latest)
		seasons = append(seasons, s.Season)
	}
	slices.Sort(seasons)
	if len(seasons) > 0 {
		h.Scope = "NWSL regular seasons " + strings.Join(seasons, ", ")
	}
	return h
}

// scenarioHistoryCache holds the archive summary for all seasons. It is filled
// by every Explore snapshot build, including those at startup and after a sync
// changes stored rows (RebuildArchiveCaches); a request that finds it empty
// fills it once. The zero value is ready to use.
type scenarioHistoryCache struct {
	mu        sync.RWMutex
	summaries []marginSeason
	// revision is the store's archive revision, read before the archive.
	revision int64
	loaded   bool
}

func (c *scenarioHistoryCache) get() (summaries []marginSeason, revision int64, loaded bool) {
	c.mu.RLock()
	defer c.mu.RUnlock()
	return c.summaries, c.revision, c.loaded
}

// set stores summaries unless those held came from a newer revision.
func (c *scenarioHistoryCache) set(summaries []marginSeason, revision int64) {
	c.mu.Lock()
	defer c.mu.Unlock()
	if !c.loaded || revision >= c.revision {
		c.summaries, c.revision, c.loaded = summaries, revision, true
	}
}

// rebuildArchiveCaches rereads the archive, then rebuilds both caches derived
// from it (exploreSnapshotBuilder). The read and build run as one Explore
// snapshot build, so they never overlap another. A failed or unsupported
// read keeps whatever was cached before.
func (a *application) rebuildArchiveCaches(ctx context.Context) error {
	store, ok := a.store.(historicalStore)
	if !ok {
		return nil
	}
	return a.exploreCache.refresh(ctx, a.exploreSnapshotBuilder(store))
}

// scenarioHistory compares with the seasons before season. A request that gets
// no comparison after a failed read, or one the store has changed since, is
// degraded.
func (a *application) scenarioHistory(ctx context.Context, season string) scenarioHistory {
	store, ok := a.store.(historicalStore)
	if !ok {
		return scenarioHistory{}
	}
	revision, err := a.archiveRevision(ctx)
	if err != nil {
		markDegraded(ctx)
	}
	summaries, built, loaded := a.historyCache.get()
	switch {
	case !loaded:
		archive, err := store.HistoricalRegularSeasons(ctx)
		if err != nil {
			markDegraded(ctx)
			return scenarioHistory{}
		}
		summaries = marginSeasons(archive)
		a.historyCache.set(summaries, revision)
	case built < revision:
		a.exploreCache.rebuild(ctx, time.Now(), a.exploreSnapshotBuilder(store))
		markDegraded(ctx)
	}
	return marginHistoryBefore(summaries, season)
}

// scoreRecord is the most lopsided result and the most goals by one team in
// prior seasons and in data so far. It is zero without verified prior seasons.
func (a *application) scoreRecord(ctx context.Context, season string, data cache.SeasonData) scenarios.ScoreRecord {
	history := a.scenarioHistory(ctx, season)
	if history.Scope == "" {
		return scenarios.ScoreRecord{}
	}
	record := scenarios.ScoreRecord{Margin: history.Maximum, Goals: history.Goals}
	for _, g := range data.Games {
		if g.Status == standings.CompletedStatus && g.HomeScore.Valid && g.AwayScore.Valid {
			home, away := int(g.HomeScore.Int64), int(g.AwayScore.Int64)
			record.Margin, record.Goals = max(record.Margin, absInt(home-away)), max(record.Goals, home, away)
		}
	}
	return record
}
