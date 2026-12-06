package app

import (
	"maps"
	"net/http"
	"sync"
	"time"

	"github.com/jrduncans/nwsl-season/internal/cache"
)

// statusMemoTTL is how long /cache/status answers from its last successful
// response. Each answer costs several queries, and the URL is public, so a
// flood would otherwise turn into a flood of reads. Monitors poll far less
// often. The scheduler expires it after every operation (NoteCacheWrite), and
// a sync from another process shows up within the TTL.
const statusMemoTTL = cache.RevisionShareWindow

// statusMemo shares one successful /cache/status response among the requests
// of a short window. The zero value is ready to use. Failures are never kept.
type statusMemo struct {
	mu      sync.Mutex
	readAt  time.Time
	header  http.Header
	body    []byte
	expired bool
}

// expire makes the next request build the response again.
func (m *statusMemo) expire() {
	m.mu.Lock()
	m.expired = true
	m.mu.Unlock()
}

// serve answers from the last successful response while it is fresh and
// otherwise builds one with next. Requests arriving during a build wait for it
// and share its answer.
func (m *statusMemo) serve(w http.ResponseWriter, r *http.Request, next http.HandlerFunc) {
	m.mu.Lock()
	defer m.mu.Unlock()
	if m.body == nil || m.expired || time.Since(m.readAt) >= statusMemoTTL {
		recorder := &pageRecorder{header: make(http.Header)}
		next(recorder, r)
		status := recorder.statusCode()
		if status != http.StatusOK {
			maps.Copy(w.Header(), recorder.header)
			w.WriteHeader(status)
			if r.Method != http.MethodHead {
				_, _ = w.Write(recorder.body.Bytes())
			}
			return
		}
		m.header, m.body, m.readAt, m.expired = recorder.header, recorder.body.Bytes(), time.Now(), false
	}
	maps.Copy(w.Header(), m.header)
	w.WriteHeader(http.StatusOK)
	if r.Method != http.MethodHead {
		_, _ = w.Write(m.body)
	}
}
