package cache

import (
	"context"
	"database/sql"
	"errors"
	"fmt"
	"sort"
	"strconv"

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

// ArchiveRevision identifies the newest change any process has made to the
// cached rows HistoricalRegularSeasons reads: it grows when a source refresh
// inserts, updates or deletes team, game or xG rows, or changes calculation
// inputs, and not otherwise. A server compares it with the revision it derived
// data at to notice a sync run elsewhere. It is zero when no change is
// recorded.
func (c *DB) ArchiveRevision(ctx context.Context) (int64, error) {
	// Newest first, so the read stops at the latest audit that changed rows.
	var revision int64
	err := c.db.QueryRowContext(ctx, `SELECT id FROM source_refresh_audits
		WHERE rows_inserted + rows_updated + rows_deleted > 0 OR downstream_inputs_changed = 1
		ORDER BY id DESC LIMIT 1`).Scan(&revision)
	if errors.Is(err, sql.ErrNoRows) {
		return 0, nil
	}
	if err != nil {
		return 0, fmt.Errorf("read archive revision: %w", err)
	}
	return revision, nil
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
