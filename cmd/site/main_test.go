package main

import (
	"bytes"
	"context"
	"database/sql"
	"errors"
	"io"
	"maps"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"syscall"
	"testing"
	"time"

	"github.com/jrduncans/nwsl-season/internal/apptest"
	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/fixtures"
	"github.com/jrduncans/nwsl-season/internal/sitefiles"
)

func TestSaveAndCompareLocalCache(t *testing.T) {
	ctx := context.Background()
	data, copies := t.TempDir(), t.TempDir()
	t.Setenv("NWSL_CONFIG_FILE", "/dev/null")
	t.Setenv("NWSL_DATA_DIR", data)
	db, err := cache.Open(ctx, filepath.Join(data, "nwsl-season.sqlite"))
	if err != nil {
		t.Fatal(err)
	}
	// Finish the 2026 season: from 2027 the server treats it as completed, and
	// Explore leaves out a completed season with matches still to play.
	scenario := apptest.CacheScenario(t, apptest.ScenarioSeasonTrend)
	for _, season := range scenario {
		for i := range season.Data.Games {
			if game := &season.Data.Games[i]; game.Status == fixtures.PreMatchStatus {
				game.Status = "FullTime"
				game.HomeScore, game.AwayScore = sql.NullInt64{Int64: 1, Valid: true}, sql.NullInt64{Valid: true}
			}
		}
	}
	apptest.SeedArchive(t, db, scenario)
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}

	first, second := filepath.Join(copies, "first"), filepath.Join(copies, "second")
	for _, directory := range []string{first, second} {
		var stdout bytes.Buffer
		if err := run(ctx, []string{"save", directory}, &stdout, io.Discard); err != nil {
			t.Fatal(err)
		}
		if !strings.HasPrefix(stdout.String(), "saved ") {
			t.Errorf("output = %q", stdout.String())
		}
	}
	var stdout bytes.Buffer
	if err := run(ctx, []string{"compare", first, second}, &stdout, io.Discard); err != nil {
		t.Errorf("two copies of one cache differ: %v\n%s", err, stdout.String())
	}

	site, err := sitefiles.Read(first)
	if err != nil {
		t.Fatal(err)
	}
	paths := slices.Sorted(maps.Keys(site))
	for _, want := range []string{"/explore", "/static/engine.", "/explore/data/all.", "/seasons/2026/regular-season/matches/"} {
		if !slices.ContainsFunc(paths, func(path string) bool { return strings.HasPrefix(path, want) }) {
			t.Errorf("no path starts with %s", want)
		}
	}

	// The rules fit Cloudflare's limits, and a dry run needs no account.
	var rules bytes.Buffer
	if err := run(ctx, []string{"publish", "-dry-run", "-hidden-host", "test.example", first}, &rules, io.Discard); err != nil {
		t.Fatal(err)
	}
	for _, want := range []string{
		"\n/seasons/2016/regular-season/forecast /seasons/2016/regular-season 307\n", "\n/seasons/2016/regular-season/clinching/* /seasons/2016/regular-season 307\n",
		"\nhttps://test.example/*\n  X-Robots-Tag: noindex\n",
	} {
		if !strings.Contains(rules.String(), want) {
			t.Errorf("the rules lack %q", want)
		}
	}
	credentials := filepath.Join(t.TempDir(), "credentials.env")
	if err := os.WriteFile(credentials, []byte("# no token\n"), 0o600); err != nil {
		t.Fatal(err)
	}
	// A token in the environment doesn't stand in for one in the file.
	t.Setenv("CLOUDFLARE_API_TOKEN", "from-environment")
	if err := run(ctx, []string{"publish", "-account", "a", "-worker", "x", "-credentials", credentials, first}, io.Discard, io.Discard); err == nil || !strings.Contains(err.Error(), "lacks CLOUDFLARE_API_TOKEN") {
		t.Errorf("published without a token: %v", err)
	}

	delete(site, "/explore")
	changed := filepath.Join(copies, "changed")
	if err := site.Write(changed); err != nil {
		t.Fatal(err)
	}
	stdout.Reset()
	if err := run(ctx, []string{"compare", first, changed}, &stdout, io.Discard); !errors.Is(err, errDifferent) {
		t.Errorf("error = %v, want %v", err, errDifferent)
	}
	if !strings.Contains(stdout.String(), "/explore: only in the first\n1 of ") {
		t.Errorf("output = %q", stdout.String())
	}

	if err := run(ctx, []string{"save", first}, io.Discard, io.Discard); err == nil {
		t.Error("saved over an existing directory")
	}
	t.Setenv("NWSL_DATA_DIR", t.TempDir())
	if err := run(ctx, []string{"save", filepath.Join(copies, "empty")}, io.Discard, io.Discard); err == nil {
		t.Error("saved a site without a cache")
	}
}

func TestUsage(t *testing.T) {
	for _, args := range [][]string{nil, {"upload"}, {"publish"}, {"publish", "x"}, {"publish", "-account", "a", "-worker", "w", "x"}, {"publish", "-worker", "w", "-credentials", "c", "x"}, {"save"}, {"save", "-concurrency", "0", "x"}, {"compare", "x"}} {
		if err := run(context.Background(), args, io.Discard, io.Discard); err == nil {
			t.Errorf("%q: no error", args)
		}
	}
}

func TestReadToken(t *testing.T) {
	path := filepath.Join(t.TempDir(), "credentials.env")
	if err := syscall.Mkfifo(path, 0o600); err != nil {
		t.Fatal(err)
	}
	// Nothing has written to the pipe, as before an approval.
	ctx, cancel := context.WithTimeout(context.Background(), 20*time.Millisecond)
	defer cancel()
	if _, err := readToken(ctx, path); !errors.Is(err, context.DeadlineExceeded) {
		t.Errorf("error = %v, want to stop waiting", err)
	}

	path += ".2"
	if err := syscall.Mkfifo(path, 0o600); err != nil {
		t.Fatal(err)
	}
	go func() { _ = os.WriteFile(path, []byte("CLOUDFLARE_API_TOKEN=token\n"), 0o600) }()
	token, err := readToken(context.Background(), path)
	if err != nil || token != "token" {
		t.Errorf("read %q: %v", token, err)
	}
}
