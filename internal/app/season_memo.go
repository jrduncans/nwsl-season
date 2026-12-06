package app

import (
	"slices"
	"sync"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"go.opentelemetry.io/otel/attribute"
)

// seasonMemoCapacity bounds the memo. The site has a few dozen stages, and
// only those whose pages are requested get an entry.
const seasonMemoCapacity = 64

// seasonMemo keeps the last season data read for each stage, together with the
// cache's page revision it was read at. Reading a season costs several queries
// and decodes every game's raw JSON, and a single request may ask for it more
// than once (a match page needs the season for the match, for the page frame
// and, in the playoffs, the regular season). The page revision changes with
// every write that can change what a page shows, so while it holds, the data
// is exactly what a fresh read would return.
type seasonMemo struct {
	mu      sync.Mutex
	entries map[seasonMemoKey]seasonMemoEntry
}

type seasonMemoKey struct{ season, stage string }

type seasonMemoEntry struct {
	revision   string
	data       cache.SeasonData
	attributes []attribute.KeyValue
}

// get returns a copy of the data read at revision.
func (m *seasonMemo) get(season, stage, revision string) (cache.SeasonData, []attribute.KeyValue, bool) {
	m.mu.Lock()
	defer m.mu.Unlock()
	entry, ok := m.entries[seasonMemoKey{season, stage}]
	if !ok || entry.revision != revision {
		return cache.SeasonData{}, nil, false
	}
	return cloneSeasonData(entry.data), entry.attributes, true
}

// put stores a copy of data, read at revision.
func (m *seasonMemo) put(season, stage, revision string, data cache.SeasonData, attributes []attribute.KeyValue) {
	m.mu.Lock()
	defer m.mu.Unlock()
	if m.entries == nil || len(m.entries) >= seasonMemoCapacity {
		m.entries = make(map[seasonMemoKey]seasonMemoEntry)
	}
	m.entries[seasonMemoKey{season, stage}] = seasonMemoEntry{revision: revision, data: cloneSeasonData(data), attributes: attributes}
}

// cloneSeasonData copies the slices and the sync run so a request that sorts or
// edits what it loaded can't change what another request, or the memo, holds.
func cloneSeasonData(data cache.SeasonData) cache.SeasonData {
	data.Teams = slices.Clone(data.Teams)
	data.Games = slices.Clone(data.Games)
	data.XGoals = slices.Clone(data.XGoals)
	data.VenueHistory = slices.Clone(data.VenueHistory)
	if data.LastSuccess != nil {
		run := *data.LastSuccess
		data.LastSuccess = &run
	}
	return data
}
