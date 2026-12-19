package app

import (
	"context"
	"encoding/json"
	"fmt"
	"net/http"
	"time"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/competition"
	"github.com/jrduncans/nwsl-season/internal/telemetry"
)

// lastFetchedPath serves when each stage's data was last fetched, for
// last-fetched.js to fill in page footers. The times live here, and in no
// page, payload or sitemap, because every successful sync moves them: a sync
// that finds nothing new changes this file and nothing else
// (TestSyncWithoutChangesLeavesPagesAlone).
const lastFetchedPath = "/last-fetched.json"

// lastSuccessStore reads a stage's last successful sync without the rest of
// its data. *cache.DB implements it.
type lastSuccessStore interface {
	LastSuccess(ctx context.Context, season, stage string) (*cache.SyncRun, error)
}

// lastFetchedKey names a stage in the last-fetched file.
func lastFetchedKey(season, slug string) string { return season + "/" + slug }

// lastFetched serves the file: each public stage that has been synced, with
// the time its last successful sync finished.
func (a *application) lastFetched(w http.ResponseWriter, r *http.Request) {
	times, err := a.lastFetchedTimes(r.Context())
	if err != nil {
		recordPageLoadError(r, err, telemetry.ErrorTypeStorageFailure)
		http.Error(w, "fetch times unavailable", http.StatusInternalServerError)
		return
	}
	// encoding/json sorts map keys, so equal times give equal bytes.
	body, err := json.Marshal(times)
	if err != nil {
		recordPageLoadError(r, fmt.Errorf("encode fetch times: %w", err), telemetry.ErrorTypeOther)
		http.Error(w, "fetch times unavailable", http.StatusInternalServerError)
		return
	}
	w.Header().Set("Content-Type", "application/json")
	_, _ = w.Write(body)
}

func (a *application) lastFetchedTimes(ctx context.Context) (map[string]string, error) {
	times := map[string]string{}
	for _, entry := range competition.PublicEntries() {
		run, err := a.lastSuccess(ctx, entry.Season, entry.Stage)
		if err != nil {
			return nil, fmt.Errorf("read the last sync of %s %s: %w", entry.Season, entry.Stage, err)
		}
		if run != nil {
			times[lastFetchedKey(entry.Season, entry.Slug)] = run.FinishedAt.UTC().Format(time.RFC3339)
		}
	}
	return times, nil
}

func (a *application) lastSuccess(ctx context.Context, season, stage string) (*cache.SyncRun, error) {
	if store, ok := a.store.(lastSuccessStore); ok {
		return store.LastSuccess(ctx, season, stage)
	}
	data, err := a.loadSeasonData(ctx, season, stage)
	return data.LastSuccess, err
}
