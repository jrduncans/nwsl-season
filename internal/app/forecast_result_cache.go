package app

import (
	"container/list"

	"github.com/jrduncans/nwsl-season/internal/simulation"
)

// forecastResultCache holds finished forecast results in two tiers. Pinned
// entries are the pre-calculated baselines; they are never evicted, so scenario
// traffic cannot push them out. Every other entry sits in a least-recently-used
// list of fixed capacity, which keeps user-controlled scenarios from retaining
// unbounded result sets.
//
// It is not safe for concurrent use: forecastExecutor guards it with its mutex.
type forecastResultCache struct {
	capacity int
	// pinKeys is the set of keys the caller asked to keep. It can name keys with
	// no result yet; their results are pinned when they arrive.
	pinKeys map[string]struct{}
	pinned  map[string]simulation.Result
	// order lists the unpinned entries, most recently used first.
	order   *list.List
	entries map[string]*list.Element
}

type forecastResultEntry struct {
	key    string
	result simulation.Result
}

func newForecastResultCache(capacity int) *forecastResultCache {
	return &forecastResultCache{
		capacity: capacity,
		pinKeys:  make(map[string]struct{}),
		pinned:   make(map[string]simulation.Result),
		order:    list.New(),
		entries:  make(map[string]*list.Element),
	}
}

// get returns the stored result and marks an unpinned entry recently used.
func (c *forecastResultCache) get(key string) (simulation.Result, bool) {
	if result, ok := c.pinned[key]; ok {
		return result, true
	}
	if element, ok := c.entries[key]; ok {
		c.order.MoveToFront(element)
		return element.Value.(*forecastResultEntry).result, true
	}
	return simulation.Result{}, false
}

// put stores a result, pinned when its key is in the pinned set and otherwise
// as the most recently used entry, evicting the least recently used one when
// the list is full.
func (c *forecastResultCache) put(key string, result simulation.Result) {
	if _, ok := c.pinKeys[key]; ok {
		c.pinned[key] = result
		return
	}
	if element, ok := c.entries[key]; ok {
		element.Value.(*forecastResultEntry).result = result
		c.order.MoveToFront(element)
		return
	}
	c.entries[key] = c.order.PushFront(&forecastResultEntry{key: key, result: result})
	for c.order.Len() > c.capacity {
		oldest := c.order.Back()
		c.order.Remove(oldest)
		delete(c.entries, oldest.Value.(*forecastResultEntry).key)
	}
}

// pin replaces the pinned set. Entries that are no longer pinned (the previous
// data revision's baselines) become ordinary entries and age out; entries newly
// pinned leave the least-recently-used list.
func (c *forecastResultCache) pin(keys []string) {
	next := make(map[string]struct{}, len(keys))
	for _, key := range keys {
		next[key] = struct{}{}
	}
	c.pinKeys = next
	for key, result := range c.pinned {
		if _, ok := next[key]; !ok {
			delete(c.pinned, key)
			c.put(key, result)
		}
	}
	for key := range next {
		if element, ok := c.entries[key]; ok {
			c.pinned[key] = element.Value.(*forecastResultEntry).result
			c.order.Remove(element)
			delete(c.entries, key)
		}
	}
}

// len counts every stored result.
func (c *forecastResultCache) len() int { return len(c.pinned) + c.order.Len() }
