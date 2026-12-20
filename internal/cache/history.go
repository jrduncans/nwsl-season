package cache

import (
	"context"
	"database/sql"
	"fmt"
	"sort"
	"strconv"
	"time"

	"github.com/jrduncans/nwsl-season/internal/competition"
)

// HistoricalSeason is one public, source-backed regular season and the cached
// data observed for it. Readiness is nil when that catalog scope has not been
// persisted yet.
type HistoricalSeason struct {
	Entry     competition.Entry
	Readiness *SeasonReadinessSnapshot
	Data      SeasonData
	// PlayoffGames is read in the same transaction as the regular season.
	// It supplies observed qualification and seed evidence to Explore.
	PlayoffGames []Game
}

// HistoricalRegularSeasons reads every public, source-backed, fixture-capable
// Regular Season catalog entry from one cache snapshot. It never creates
// source scopes or refreshes upstream data.
func (c *DB) HistoricalRegularSeasons(ctx context.Context) ([]HistoricalSeason, error) {
	entries := historicalRegularSeasonEntries()
	tx, err := c.db.BeginTx(ctx, &sql.TxOptions{ReadOnly: true})
	if err != nil {
		return nil, fmt.Errorf("begin historical regular seasons read: %w", err)
	}
	defer rollback(tx)

	seasons := make([]HistoricalSeason, 0, len(entries))
	for _, entry := range entries {
		readiness, found, err := seasonReadiness(ctx, tx, entry.Season, entry.Stage)
		if err != nil {
			return nil, fmt.Errorf("load historical readiness %s %s: %w", entry.Season, entry.Stage, err)
		}
		data, err := loadSeasonData(ctx, tx, entry.Season, entry.Stage)
		if err != nil {
			return nil, fmt.Errorf("load historical season %s %s: %w", entry.Season, entry.Stage, err)
		}
		season := HistoricalSeason{Entry: entry, Data: data}
		playoffs, err := seasonGames(ctx, tx, entry.Season, "Playoffs")
		if err != nil {
			return nil, fmt.Errorf("load historical playoffs %s: %w", entry.Season, err)
		}
		season.PlayoffGames = playoffs
		if found {
			readinessCopy := readiness
			season.Readiness = &readinessCopy
		}
		seasons = append(seasons, season)
	}
	return seasons, nil
}

// RevisionShareWindow is how long the server shares one Revisions read among
// requests, and so how long after a write it may still serve pages from the
// data before it. A process that writes the cache outside the server and then
// invalidates what was rendered from it, as cmd/sync purges the edge, waits
// this long first, so the refetch sees the write. The server's own writers
// expire the shared read instead.
const RevisionShareWindow = time.Second

// Revisions identifies the cache contents pages are rendered from.
type Revisions struct {
	// Archive identifies the newest change any process has made to the
	// cached rows HistoricalRegularSeasons reads: it grows when a source
	// refresh inserts, updates or deletes team, game or xG rows, or changes
	// calculation inputs, and not otherwise. A server compares it with the
	// revision it derived data at to notice a sync run elsewhere. It is zero
	// when no change is recorded.
	Archive int64
	// Page changes whenever any process records a source refresh, a match or
	// xG sync, or a qualification or scenario calculation: every write that
	// can change what a page shows, including the sync times pages print. It
	// never repeats, since each part is an AUTOINCREMENT id, so it identifies
	// one state of the data across processes and restarts.
	Page string
}

// Revisions reads both revisions in one query. Each part is the newest id of
// an AUTOINCREMENT table, an index lookup.
func (c *DB) Revisions(ctx context.Context) (Revisions, error) {
	var archive, audits, syncs, xg, qualification, scenario int64
	err := c.db.QueryRowContext(ctx, `SELECT
		COALESCE((SELECT id FROM source_refresh_audits
			WHERE rows_inserted + rows_updated + rows_deleted > 0 OR downstream_inputs_changed = 1
			ORDER BY id DESC LIMIT 1), 0),
		COALESCE((SELECT MAX(id) FROM source_refresh_audits), 0),
		COALESCE((SELECT MAX(id) FROM sync_runs), 0),
		COALESCE((SELECT MAX(id) FROM xg_sync_runs), 0),
		COALESCE((SELECT MAX(id) FROM qualification_runs), 0),
		COALESCE((SELECT MAX(id) FROM scenario_runs), 0)`).Scan(&archive, &audits, &syncs, &xg, &qualification, &scenario)
	if err != nil {
		return Revisions{}, fmt.Errorf("read cache revisions: %w", err)
	}
	return Revisions{Archive: archive, Page: fmt.Sprintf("a%d.s%d.x%d.q%d.c%d", audits, syncs, xg, qualification, scenario)}, nil
}

// LastChange is when a source refresh last changed a season and stage's rows,
// a team's, or the inputs of its calculations; false when none is recorded.
// Unlike LastSuccess, a sync that finds nothing new doesn't move it.
func (c *DB) LastChange(ctx context.Context, season, stage string) (time.Time, bool, error) {
	var finished sql.NullString
	err := c.db.QueryRowContext(ctx, `SELECT MAX(finished_at) FROM source_refresh_audits
		WHERE ((season = ? AND stage = ?) OR resource = 'teams')
			AND (rows_inserted + rows_updated + rows_deleted > 0 OR downstream_inputs_changed = 1)`, season, stage).Scan(&finished)
	if err != nil {
		return time.Time{}, false, fmt.Errorf("read last change: %w", err)
	}
	if !finished.Valid {
		return time.Time{}, false, nil
	}
	changed, err := parseSourceRefreshTime("last change", finished.String)
	if err != nil {
		return time.Time{}, false, err
	}
	return changed, true, nil
}

// PlayedRegularSeason reports whether a team has a regular-season result in any
// season.
func (c *DB) PlayedRegularSeason(ctx context.Context, teamID string) (bool, error) {
	var played bool
	err := c.db.QueryRowContext(ctx, `SELECT EXISTS (SELECT 1 FROM games
		WHERE stage = 'Regular Season' AND status = 'FullTime'
			AND (home_team_id = ? OR away_team_id = ?))`, teamID, teamID).Scan(&played)
	if err != nil {
		return false, fmt.Errorf("find a result of team %q: %w", teamID, err)
	}
	return played, nil
}

func historicalRegularSeasonEntries() []competition.Entry {
	entries := make([]competition.Entry, 0)
	for _, entry := range competition.PublicEntries() {
		if entry.Stage == "Regular Season" && entry.SourceAvailable && entry.Supports(competition.CapabilityFixtures) {
			entries = append(entries, entry)
		}
	}
	sort.Slice(entries, func(i, j int) bool {
		left, _ := strconv.Atoi(entries[i].Season)
		right, _ := strconv.Atoi(entries[j].Season)
		return left < right
	})
	return entries
}
