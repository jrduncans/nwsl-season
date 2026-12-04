package app

import (
	"net/http"
	"time"
)

const (
	// Explore renders read a shared archive snapshot (explore_snapshot.go)
	// and cost a few megabytes each, but building that snapshot costs about
	// 100 MB. Without a bound, a crawler burst could still queue renders
	// until their combined working memory exhausts the service.
	defaultExploreConcurrency = 2
	// defaultExploreWait lets a request ride out a short burst instead of
	// being refused at once. Waiting holds no render data, and the wait
	// bounds how many requests can be waiting at any arrival rate.
	defaultExploreWait = 2 * time.Second
	// exploreRetryAfter is the Retry-After value, in seconds, on a refusal.
	exploreRetryAfter = "5"
)

// exploreLimiter bounds concurrent Explore renders for the whole process.
type exploreLimiter struct {
	slots chan struct{}
	wait  time.Duration
}

func newExploreLimiter(concurrency int, wait time.Duration) *exploreLimiter {
	return &exploreLimiter{slots: make(chan struct{}, concurrency), wait: wait}
}

// limit runs next once a render slot is free. A request that finds none
// within the wait gets 429 with Retry-After, which cache headers keep out of
// every cache.
func (l *exploreLimiter) limit(next http.HandlerFunc) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		select {
		case l.slots <- struct{}{}:
		default:
			timer := time.NewTimer(l.wait)
			defer timer.Stop()
			select {
			case l.slots <- struct{}{}:
			case <-timer.C:
				w.Header().Set("Retry-After", exploreRetryAfter)
				http.Error(w, "Explore is busy; please try again shortly.", http.StatusTooManyRequests)
				return
			case <-r.Context().Done():
				return
			}
		}
		defer func() { <-l.slots }()
		next(w, r)
	}
}
