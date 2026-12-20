package main

import (
	"context"
	"database/sql"
	"fmt"
	"io"
	"path/filepath"
	"testing"
	"time"

	"github.com/jrduncans/nwsl-season/internal/cache"
)

var start = time.Date(2026, time.March, 14, 19, 0, 0, 0, time.UTC)

// seed fills a cache with a finished 2026: a match a day for 240 days, in which
// the home team always wins 1–0, and then the playoffs, also one a day.
func seed(t *testing.T, path string) {
	t.Helper()
	ctx := context.Background()
	db, err := cache.Open(ctx, path)
	if err != nil {
		t.Fatal(err)
	}
	defer func() { _ = db.Close() }()
	var teams []cache.Team
	for i := range 16 {
		id := fmt.Sprintf("t%02d", i)
		teams = append(teams, cache.Team{ASAID: id, Name: id, ShortName: id, Abbreviation: id, RawJSON: "{}"})
	}
	one, zero := sql.NullInt64{Int64: 1, Valid: true}, sql.NullInt64{Valid: true}
	day := 0
	put := func(stage string, teams []cache.Team, pairs [][2]int) {
		var games []cache.Game
		var xg []cache.GameXG
		for _, pair := range pairs {
			home, away := teams[pair[0]].ASAID, teams[pair[1]].ASAID
			id := fmt.Sprintf("m%03d", day)
			games = append(games, cache.Game{
				ASAID: id, Season: "2026", Stage: stage, Status: "FullTime",
				KickoffUTC: start.AddDate(0, 0, day).Format("2006-01-02 15:04:05 UTC"),
				HomeTeamID: home, AwayTeamID: away, HomeScore: one, AwayScore: zero,
				Matchday: one, ExpandedMinutes: sql.NullInt64{Int64: 95, Valid: true}, RawJSON: "{}",
			})
			xg = append(xg, cache.GameXG{
				GameID: id, Availability: cache.XGAvailable, HomeTeamID: home, AwayTeamID: away, RawJSON: "{}",
				HomeXG: sql.NullFloat64{Float64: 1.25, Valid: true}, AwayXG: sql.NullFloat64{Float64: 0.5, Valid: true},
			})
			day++
		}
		if _, err := db.ReplaceSeason(ctx, "2026", stage, teams, games, start); err != nil {
			t.Fatal(err)
		}
		if _, err := db.ReplaceGameXG(ctx, "2026", stage, games, xg, start); err != nil {
			t.Fatal(err)
		}
	}
	var everyPair [][2]int
	for home := range 16 {
		for away := range 16 {
			if home != away {
				everyPair = append(everyPair, [2]int{home, away})
			}
		}
	}
	put(regularSeason, teams, everyPair)
	put(playoffs, teams[:8], [][2]int{{0, 7}, {1, 6}, {2, 5}, {3, 4}, {0, 3}, {1, 2}, {0, 1}})
}

func TestRewind(t *testing.T) {
	data, copies := t.TempDir(), t.TempDir()
	t.Setenv("NWSL_CONFIG_FILE", "/dev/null")
	t.Setenv("NWSL_DATA_DIR", data)
	seed(t, filepath.Join(data, cacheName))

	for name, want := range map[string]struct {
		day                         int
		played, playoffs, completed int
	}{
		"preseason": {day: 0},
		// No playoff match is listed while the regular season goes on.
		"midseason": {day: 100, played: 100},
		// The teams of every quarterfinal are known, but not of the semifinals.
		"quarterfinals": {day: 240, played: 240, playoffs: 4},
		// The second semifinal is still to play, so the final isn't listed.
		"semifinals": {day: 245, played: 240, playoffs: 6, completed: 5},
	} {
		t.Run(name, func(t *testing.T) {
			ctx := context.Background()
			directory := filepath.Join(copies, name)
			args := []string{"-before", start.AddDate(0, 0, want.day).Format(time.RFC3339), directory}
			if err := run(ctx, args, io.Discard, io.Discard); err != nil {
				t.Fatal(err)
			}
			if err := run(ctx, args, io.Discard, io.Discard); err == nil {
				t.Error("a second run replaced the copy")
			}
			db, err := cache.Open(ctx, filepath.Join(directory, cacheName))
			if err != nil {
				t.Fatal(err)
			}
			defer func() { _ = db.Close() }()
			check := func(stage string, games, played int) cache.SeasonData {
				t.Helper()
				// This fails if the snapshot doesn't fit the matches.
				season, err := db.Season(ctx, "2026", stage)
				if err != nil {
					t.Fatal(err)
				}
				completed := 0
				for _, game := range season.Games {
					if game.Status == "FullTime" {
						completed++
					} else if game.Status != "PreMatch" || game.HomeScore.Valid || game.AwayScore.Valid || game.ExpandedMinutes.Valid {
						t.Errorf("match %s isn't reset: %+v", game.ASAID, game)
					}
				}
				if len(season.Games) != games || completed != played || len(season.XGoals) != played {
					t.Errorf("%s has %d matches, %d of them played and %d with xG; want %d, %d and %d",
						stage, len(season.Games), completed, len(season.XGoals), games, played, played)
				}
				return season
			}
			regular := check(regularSeason, 240, want.played)
			check(playoffs, want.playoffs, want.completed)
			inputs, err := db.ClinchingInputs(ctx, "2026", regularSeason)
			if err != nil {
				t.Fatal(err)
			}
			if inputs.SyncRun.FixtureSnapshotID != regular.FixtureSnapshotID {
				t.Error("the clinching data is of other matches")
			}
		})
	}

	original, err := cache.Open(context.Background(), filepath.Join(data, cacheName))
	if err != nil {
		t.Fatal(err)
	}
	defer func() { _ = original.Close() }()
	season, err := original.Season(context.Background(), "2026", playoffs)
	if err != nil || len(season.Games) != 7 || season.Games[6].Status != "FullTime" {
		t.Errorf("the original changed: %+v, %v", season.Games, err)
	}
}
