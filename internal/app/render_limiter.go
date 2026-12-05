package app

import (
	"net/http"
	"time"
)

const (
	// Explore renders read a shared archive snapshot (explore_snapshot.go)
	// and cost a few megabytes each. The limit is a backstop: without a bound,
	// a crawler burst could still queue renders until their combined working
	// memory exhausts the service.
	defaultExploreConcurrency = 2
	// Late in the season a rest-of-season or seeding clinching view holds
	// tens to a few hundred megabytes while it renders (docs/clinching-logic-
	// guide.md "Render limit"); four unbounded seeding renders measured over
	// the service's 2 GiB limit.
	clinchingRenderConcurrency = 2
	// defaultRenderWait lets a request ride out a short burst instead of
	// being refused at once. Waiting holds no render data, and the wait
	// bounds how many requests can be waiting at any arrival rate.
	defaultRenderWait = 2 * time.Second
	// renderRetryAfter is the Retry-After value, in seconds, on a refusal.
	renderRetryAfter = "5"
)

// renderLimiter bounds concurrent renders of one kind for the whole process.
type renderLimiter struct {
	slots chan struct{}
	wait  time.Duration
	busy  string
}

func newRenderLimiter(concurrency int, wait time.Duration, busy string) *renderLimiter {
	return &renderLimiter{slots: make(chan struct{}, concurrency), wait: wait, busy: busy}
}

// acquire takes a render slot, waiting up to the limiter's wait. When none
// frees in time it writes 429 with Retry-After, which cache headers keep out
// of every cache, and reports false; a canceled request also reports false.
// Otherwise the caller must call release when the render is done.
func (l *renderLimiter) acquire(w http.ResponseWriter, r *http.Request) (release func(), ok bool) {
	select {
	case l.slots <- struct{}{}:
	default:
		timer := time.NewTimer(l.wait)
		defer timer.Stop()
		select {
		case l.slots <- struct{}{}:
		case <-timer.C:
			w.Header().Set("Retry-After", renderRetryAfter)
			http.Error(w, l.busy, http.StatusTooManyRequests)
			return nil, false
		case <-r.Context().Done():
			return nil, false
		}
	}
	return func() { <-l.slots }, true
}

// limit runs next once a render slot is free.
func (l *renderLimiter) limit(next http.HandlerFunc) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		release, ok := l.acquire(w, r)
		if !ok {
			return
		}
		defer release()
		next(w, r)
	}
}
