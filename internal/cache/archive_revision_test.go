package cache

import (
	"context"
	"testing"
	"time"
)

// The revision moves only when a source refresh changes rows, so that a server
// rebuilds what it derived from the archive then and not after every sync.
func TestArchiveRevisionGrowsWithRowChanges(t *testing.T) {
	t.Parallel()
	ctx := context.Background()
	db, err := Open(ctx, t.TempDir()+"/cache.sqlite")
	if err != nil {
		t.Fatal(err)
	}
	defer func() { _ = db.Close() }()
	revision := func() int64 {
		t.Helper()
		value, err := db.ArchiveRevision(ctx)
		if err != nil {
			t.Fatal(err)
		}
		return value
	}
	upsert := func(name string) {
		t.Helper()
		now := time.Now().UTC()
		team := Team{ASAID: "alpha", Name: name, ShortName: name, Abbreviation: "ALP", RawJSON: "{}"}
		if _, err := db.UpsertTeams(ctx, []Team{team}, FullRefreshMetadata{Trigger: SourceTriggerCLI, StartedAt: now, FinishedAt: now}); err != nil {
			t.Fatal(err)
		}
	}
	if got := revision(); got != 0 {
		t.Fatalf("empty cache revision = %d, want 0", got)
	}
	upsert("Alpha")
	inserted := revision()
	if inserted <= 0 {
		t.Fatalf("revision after an insert = %d", inserted)
	}
	upsert("Alpha")
	if got := revision(); got != inserted {
		t.Fatalf("revision after an unchanged refresh = %d, want %d", got, inserted)
	}
	upsert("Alpha FC")
	if got := revision(); got <= inserted {
		t.Fatalf("revision after an update = %d, want more than %d", got, inserted)
	}
}
