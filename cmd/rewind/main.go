// Command rewind copies the local cache and takes the current season back to a
// moment in it, to see the site as it was then (README "Season sandboxes").
//
//	rewind -before 2026-08-26T12:00:00Z data/matchday18
//
// It reads the cache in NWSL_DATA_DIR, never changes it, and never contacts ASA.
package main

import (
	"context"
	"database/sql"
	"errors"
	"flag"
	"fmt"
	"io"
	"os"
	"os/signal"
	"path/filepath"
	"syscall"
	"time"

	_ "modernc.org/sqlite"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/competition"
	"github.com/jrduncans/nwsl-season/internal/config"
	"github.com/jrduncans/nwsl-season/internal/qualification"
	"github.com/jrduncans/nwsl-season/internal/scenariorefresh"
	"github.com/jrduncans/nwsl-season/internal/syncer"
)

const (
	cacheName     = "nwsl-season.sqlite"
	regularSeason = "Regular Season"
	playoffs      = "Playoffs"
)

var errUsage = errors.New("usage: rewind -before <RFC 3339 time> <new data directory>")

func main() {
	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	err := run(ctx, os.Args[1:], os.Stdout, os.Stderr)
	stop()
	if err != nil {
		_, _ = fmt.Fprintf(os.Stderr, "rewind: %v\n", err)
		os.Exit(1)
	}
}

func run(ctx context.Context, args []string, stdout, stderr io.Writer) error {
	flags := flag.NewFlagSet("rewind", flag.ContinueOnError)
	flags.SetOutput(stderr)
	moment := flags.String("before", "", "keep only results of matches that kicked off before this time")
	if err := flags.Parse(args); err != nil {
		return err
	}
	if flags.NArg() != 1 || *moment == "" {
		return errUsage
	}
	before, err := time.Parse(time.RFC3339, *moment)
	if err != nil {
		return fmt.Errorf("read -before: %w", err)
	}
	if err := config.LoadEnvironmentFile(); err != nil {
		return fmt.Errorf("load configuration environment file: %w", err)
	}
	cfg, err := config.FromEnvironment()
	if err != nil {
		return fmt.Errorf("configuration: %w", err)
	}
	target := filepath.Join(flags.Arg(0), cacheName)
	if _, err := os.Lstat(target); err == nil {
		return fmt.Errorf("%s exists; delete its directory to make it again", target)
	}
	// Work on a partial copy, so a failure never leaves one that looks finished.
	if err := os.MkdirAll(flags.Arg(0), 0o750); err != nil {
		return err
	}
	work, err := os.MkdirTemp(flags.Arg(0), "partial-")
	if err != nil {
		return err
	}
	defer func() { _ = os.RemoveAll(work) }()
	partial := filepath.Join(work, cacheName)
	if err := copyCache(ctx, cfg.DBPath, partial); err != nil {
		return err
	}
	counts, err := rewind(ctx, partial, cfg.SyncSeason, before)
	if err != nil {
		return err
	}
	// The last copy leaves out what the history took up, and has no -wal file.
	final := filepath.Join(work, "final.sqlite")
	if err := copyCache(ctx, partial, final); err != nil {
		return err
	}
	if err := os.Rename(final, target); err != nil {
		return err
	}
	_, err = fmt.Fprintf(stdout, "%s: %s has %d matches played and %d to play\n",
		target, cfg.SyncSeason, counts.played, counts.unplayed)
	return err
}

// copyCache writes a consistent copy, even while a server uses the original.
func copyCache(ctx context.Context, from, to string) error {
	// Opening a file that isn't there would create it.
	if _, err := os.Stat(from); err != nil {
		return fmt.Errorf("find the cache: %w", err)
	}
	db, err := sql.Open("sqlite", from+"?_pragma=busy_timeout(5000)")
	if err != nil {
		return fmt.Errorf("open %s: %w", from, err)
	}
	defer func() { _ = db.Close() }()
	if _, err := db.ExecContext(ctx, `VACUUM INTO ?`, to); err != nil {
		return fmt.Errorf("copy %s: %w", from, err)
	}
	return nil
}

type counts struct{ played, unplayed int }

// rewind takes a season in a cache back to before a moment, and calculates its
// clinching data again.
func rewind(ctx context.Context, path, season string, before time.Time) (counts, error) {
	if err := resetMatches(ctx, path, season, before); err != nil {
		return counts{}, err
	}
	db, err := cache.Open(ctx, path)
	if err != nil {
		return counts{}, err
	}
	defer func() { _ = db.Close() }()
	var total counts
	for _, entry := range competition.PublicEntriesForSeason(season) {
		games, err := publishStage(ctx, db, path, season, entry.Stage)
		if err != nil {
			return counts{}, fmt.Errorf("%s %s: %w", season, entry.Stage, err)
		}
		for _, game := range games {
			if game.Status == "PreMatch" {
				total.unplayed++
			} else {
				total.played++
			}
		}
	}
	rules, ok := competition.ClinchingRules(season, regularSeason)
	if !ok {
		return counts{}, fmt.Errorf("%s has no clinching rules", season)
	}
	service := syncer.Service{
		Store:         db,
		Qualification: qualification.Refresher{Store: db, Rules: rules},
		Scenarios:     scenariorefresh.Refresher{Store: db, Rules: rules},
	}
	result, err := service.Recalculate(ctx, syncer.RecalculateOptions{Season: season, Stage: regularSeason, Force: true, Trigger: "cli"})
	if err != nil {
		return counts{}, err
	}
	for _, failure := range []string{result.QualificationError, result.ScenarioError} {
		if failure != "" {
			return counts{}, fmt.Errorf("calculate clinching data: %s", failure)
		}
	}
	return total, nil
}

// resetMatches takes back the results from a moment on, and removes everything
// that was calculated from them. A match keeps ASA's row, which still has the
// result.
func resetMatches(ctx context.Context, path, season string, before time.Time) error {
	db, err := sql.Open("sqlite", path+"?_pragma=foreign_keys(ON)")
	if err != nil {
		return fmt.Errorf("open the copy: %w", err)
	}
	defer func() { _ = db.Close() }()
	tx, err := db.BeginTx(ctx, nil)
	if err != nil {
		return fmt.Errorf("begin: %w", err)
	}
	defer func() { _ = tx.Rollback() }()
	from := sql.Named("from", before.UTC().Format("2006-01-02 15:04:05 UTC"))
	for _, statement := range []string{
		// ASA lists a playoff match once both teams are known: after the regular
		// season, and after the matches they came from.
		`DELETE FROM games WHERE season = @season AND stage = @playoffs AND EXISTS (
			SELECT 1 FROM games earlier
			WHERE earlier.season = @season AND earlier.kickoff_utc >= @from
				AND earlier.kickoff_utc < games.kickoff_utc
				AND (earlier.stage = @regular OR (earlier.stage = @playoffs AND (
					earlier.home_team_id IN (games.home_team_id, games.away_team_id)
					OR earlier.away_team_id IN (games.home_team_id, games.away_team_id)))))`,
		`DELETE FROM game_xg WHERE asa_game_id IN (
			SELECT asa_game_id FROM games WHERE season = @season AND kickoff_utc >= @from)`,
		`UPDATE games SET status = 'PreMatch', home_score = NULL, away_score = NULL,
			expanded_minutes = NULL, extra_time = NULL, penalties = NULL,
			home_penalties = NULL, away_penalties = NULL
			WHERE season = @season AND kickoff_utc >= @from`,
		`DELETE FROM scenario_results WHERE scenario_run_id IN (SELECT id FROM scenario_runs WHERE season = @season)`,
		`DELETE FROM scenario_runs WHERE season = @season`,
		`DELETE FROM qualification_statuses WHERE qualification_run_id IN (SELECT id FROM qualification_runs WHERE season = @season)`,
		`DELETE FROM qualification_runs WHERE season = @season`,
		`DELETE FROM xg_sync_runs WHERE season = @season`,
		`DELETE FROM sync_runs WHERE season = @season`,
		`DELETE FROM venue_summaries WHERE season = @season`,
	} {
		if _, err := tx.ExecContext(ctx, statement, sql.Named("season", season), from,
			sql.Named("regular", regularSeason), sql.Named("playoffs", playoffs)); err != nil {
			return fmt.Errorf("take back results: %w", err)
		}
	}
	return tx.Commit()
}

// publishStage records a stage's matches and xG as a sync would, with the
// snapshot and totals that pages check. A stage without matches has no sync.
func publishStage(ctx context.Context, db *cache.DB, path, season, stage string) ([]cache.Game, error) {
	data, err := db.Season(ctx, season, stage)
	if err != nil || len(data.Games) == 0 {
		return nil, err
	}
	teams, err := stageTeams(ctx, path, season, stage)
	if err != nil {
		return nil, err
	}
	now := time.Now().UTC()
	if _, err := db.ReplaceSeason(ctx, season, stage, teams, data.Games, now); err != nil {
		return nil, err
	}
	available := make([]cache.GameXG, 0, len(data.XGoals))
	for _, xg := range data.XGoals {
		if xg.Availability == cache.XGAvailable {
			available = append(available, xg)
		}
	}
	if _, err := db.ReplaceGameXG(ctx, season, stage, data.Games, available, now); err != nil {
		return nil, err
	}
	return data.Games, nil
}

// stageTeams loads teams with ASA's rows, which the cache's own reads leave out.
func stageTeams(ctx context.Context, path, season, stage string) (_ []cache.Team, err error) {
	db, err := sql.Open("sqlite", path)
	if err != nil {
		return nil, fmt.Errorf("open the copy: %w", err)
	}
	defer func() { err = errors.Join(err, db.Close()) }()
	rows, err := db.QueryContext(ctx, `SELECT asa_team_id, name, short_name, abbreviation, raw_json FROM teams
		WHERE asa_team_id IN (
			SELECT home_team_id FROM games WHERE season = @season AND stage = @stage
			UNION SELECT away_team_id FROM games WHERE season = @season AND stage = @stage)
		ORDER BY name, asa_team_id`, sql.Named("season", season), sql.Named("stage", stage))
	if err != nil {
		return nil, fmt.Errorf("load teams: %w", err)
	}
	defer func() { _ = rows.Close() }()
	var teams []cache.Team
	for rows.Next() {
		var team cache.Team
		if err := rows.Scan(&team.ASAID, &team.Name, &team.ShortName, &team.Abbreviation, &team.RawJSON); err != nil {
			return nil, fmt.Errorf("load teams: %w", err)
		}
		teams = append(teams, team)
	}
	return teams, rows.Err()
}
