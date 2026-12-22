package app

import (
	"bytes"
	"compress/gzip"
	"container/list"
	"context"
	"crypto/rand"
	"crypto/sha256"
	"encoding/hex"
	"fmt"
	"io"
	"io/fs"
	"maps"
	"net/http"
	"runtime/debug"
	"strconv"
	"strings"
	"sync"
	"sync/atomic"
	"time"

	"github.com/jrduncans/nwsl-season/internal/telemetry"
	"github.com/jrduncans/nwsl-season/internal/telemetry/nwslconv"
	publisherfiles "github.com/jrduncans/nwsl-season/publisher"
	"github.com/klauspost/compress/zstd"
	"go.opentelemetry.io/otel/trace"
)

// The page cache renders each page once per data update. The site's pages are
// a fixed list of paths (ADR 0003) and no response depends on a query string,
// so a page is identified by its path, the cache's page revision
// (cache.Revisions.Page) and the build. Every input to a page must be in that
// key:
//   - The path, as escaped on the wire, names the page; the mount path and the options are fixed for
//     the process (pageBuildVersion covers them across processes).
//   - The page revision moves with every write a page can show, from any
//     process.
//   - The hour covers the one input read from the clock: which unfinished
//     matches are recent enough to flag as delayed (resultsDueSince).
//   - Anything else a render can't vouch for, such as a forecast that failed
//     or an Explore snapshot the store has moved past, marks the page degraded
//     (markDegraded), and a degraded page is never kept.
//
// Pages are kept already compressed with gzip and zstd, so the proxy, which
// skips responses that are already encoded, serves them without compressing.
// Requests for a page being rendered wait for that render. Each response
// carries a weak ETag from the same key, so a revalidation of an unchanged
// page answers 304 without rendering, even after a restart.

// defaultPageCacheBytes bounds the compressed bodies the page cache keeps.
// The least recently served pages go first.
const defaultPageCacheBytes = 64 << 20

// pageCacheEntryOverhead approximates an entry's memory besides its bodies.
const pageCacheEntryOverhead = 1 << 10

type renderedPages struct {
	// build identifies the code, templates, assets and options pages are
	// rendered with.
	build  string
	budget int

	mu      sync.Mutex
	entries map[string]*list.Element // by escaped path; values are *pageEntry
	lru     *list.List               // most recently served first
	bytes   int
	flights map[pageKey]*pageFlight
}

// pageKey identifies one rendering of a page. path is the request's escaped
// path.
type pageKey struct {
	path, revision string
}

// pageEntry is a kept page.
type pageEntry struct {
	key        pageKey
	header     http.Header
	gzip, zstd []byte
}

func (e *pageEntry) size() int {
	return len(e.gzip) + len(e.zstd) + pageCacheEntryOverhead
}

// pageFlight is a render other requests for the same key wait for. result is
// set before done closes; it is nil when the render's own request gave up, and
// waiters then try again.
type pageFlight struct {
	done   chan struct{}
	result *pageResult
}

// pageResult is a finished render: entry when it was kept, otherwise the
// response as rendered.
type pageResult struct {
	entry    *pageEntry
	status   int
	header   http.Header
	body     []byte
	degraded bool
}

func newRenderedPages(build string, budget int) *renderedPages {
	return &renderedPages{build: build, budget: budget, entries: map[string]*list.Element{}, lru: list.New(), flights: map[pageKey]*pageFlight{}}
}

// pageBuildVersion identifies what a page's rendering depends on besides its
// path and data: the embedded templates and static files, the source revision
// the binary was built from, and the options that reach pages. A binary built
// from modified or unknown source gets a random version, so its pages never
// match another process's ETags.
func pageBuildVersion(options Options) string {
	sum := sha256.New()
	for _, files := range []fs.FS{publisherfiles.Static, pageFiles} {
		_ = fs.WalkDir(files, ".", func(name string, entry fs.DirEntry, err error) error {
			if err != nil || entry.IsDir() {
				return err
			}
			contents, err := fs.ReadFile(files, name)
			if err != nil {
				return err
			}
			_, _ = fmt.Fprintf(sum, "%s\x00%d\x00", name, len(contents))
			_, _ = sum.Write(contents)
			return nil
		})
	}
	revision, modified := "", true
	if info, ok := debug.ReadBuildInfo(); ok {
		for _, setting := range info.Settings {
			switch setting.Key {
			case "vcs.revision":
				revision = setting.Value
			case "vcs.modified":
				modified = setting.Value == "true"
			}
		}
	}
	if revision == "" || modified {
		nonce := make([]byte, 16)
		_, _ = rand.Read(nonce)
		revision = hex.EncodeToString(nonce)
	}
	location := ""
	if options.Location != nil {
		location = options.Location.String()
	}
	_, _ = fmt.Fprintf(sum, "\x00%s\x00%s\x00%s\x00%s\x00%d\x00%s\x00%s", revision, options.CurrentSeason, options.Stage, options.Rules.Version, options.ForecastIterations, location, options.PublicURL)
	return hex.EncodeToString(sum.Sum(nil))[:16]
}

// etag is the weak entity tag of key's rendering.
func (c *renderedPages) etag(key pageKey) string {
	sum := sha256.Sum256([]byte(c.build + "\x00" + key.path + "\x00" + key.revision))
	return `W/"` + hex.EncodeToString(sum[:8]) + `"`
}

// pageRevision is the revision part of a page's key, or false when the store
// has none or it can't be read; the page is then rendered and not kept.
func (a *application) pageRevision(ctx context.Context, now time.Time) (string, bool) {
	revisions, ok, err := a.revisions(ctx)
	if !ok || err != nil {
		return "", false
	}
	return revisions.Page + "." + now.UTC().Format("2006010215"), true
}

// cached serves next through the page cache.
func (a *application) cached(next http.HandlerFunc) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		c := a.rendered
		if c == nil {
			next(w, r)
			return
		}
		revision, ok := a.pageRevision(r.Context(), time.Now())
		if !ok {
			next(w, r)
			return
		}
		// ServeMux routes on the escaped path, so two spellings that
		// decode alike can be different pages.
		key := pageKey{path: r.URL.EscapedPath(), revision: revision}
		etag := c.etag(key)
		span := trace.SpanFromContext(r.Context())
		if etagMatches(r.Header.Get("If-None-Match"), etag) {
			span.SetAttributes(nwslconv.HTTPPageCache(nwslconv.HTTPPageCacheNotModified))
			header := w.Header()
			header.Set("ETag", etag)
			header.Set("Vary", "Accept-Encoding")
			w.WriteHeader(http.StatusNotModified)
			return
		}
		for {
			c.mu.Lock()
			if entry := c.lookupLocked(key); entry != nil {
				c.mu.Unlock()
				span.SetAttributes(nwslconv.HTTPPageCache(nwslconv.HTTPPageCacheHit))
				c.serve(w, r, &pageResult{entry: entry, status: http.StatusOK}, key)
				return
			}
			if flight := c.flights[key]; flight != nil {
				c.mu.Unlock()
				select {
				case <-flight.done:
				case <-r.Context().Done():
					recordPageLoadError(r, fmt.Errorf("wait for a page render: %w", r.Context().Err()), telemetry.ErrorTypeTimeout)
					w.Header().Set("Retry-After", deadlineRetryAfter)
					http.Error(w, "The server took too long; please try again shortly.", http.StatusServiceUnavailable)
					return
				}
				if flight.result == nil {
					continue
				}
				span.SetAttributes(nwslconv.HTTPPageCache(nwslconv.HTTPPageCacheShared))
				c.serve(w, r, flight.result, key)
				return
			}
			flight := &pageFlight{done: make(chan struct{})}
			c.flights[key] = flight
			c.mu.Unlock()
			span.SetAttributes(nwslconv.HTTPPageCache(nwslconv.HTTPPageCacheRender))
			result := c.render(next, r, key, flight)
			c.serve(w, r, result, key)
			return
		}
	}
}

// render runs next for key's flight, keeps the result when it can and hands
// it to the flight's waiters. It always finishes the flight, even when next
// panics.
func (c *renderedPages) render(next http.HandlerFunc, r *http.Request, key pageKey, flight *pageFlight) (result *pageResult) {
	defer func() {
		recovered := recover()
		c.mu.Lock()
		delete(c.flights, key)
		if result != nil && result.entry != nil {
			c.storeLocked(result.entry)
		}
		c.mu.Unlock()
		if recovered != nil || r.Context().Err() != nil {
			// Waiters render it themselves rather than share an answer
			// to a request that gave up.
			flight.result = nil
		} else {
			flight.result = result
		}
		close(flight.done)
		if recovered != nil {
			panic(recovered)
		}
	}()
	degraded := new(atomic.Bool)
	recorder := &pageRecorder{header: make(http.Header)}
	next(recorder, r.Clone(context.WithValue(r.Context(), degradedContextKey{}, degraded)))
	result = &pageResult{status: recorder.statusCode(), header: recorder.header, body: recorder.body.Bytes(), degraded: degraded.Load()}
	if keepable(result) {
		entry, err := newPageEntry(key, result)
		if err != nil {
			recordPageRenderError(r, err)
		} else {
			result = &pageResult{entry: entry, status: http.StatusOK}
		}
	}
	return result
}

// keepable reports whether a render may be kept: a complete, current page.
func keepable(result *pageResult) bool {
	if result.status != http.StatusOK || result.degraded || result.header.Get("Content-Encoding") != "" || result.header.Get("Set-Cookie") != "" {
		return false
	}
	contentType := result.header.Get("Content-Type")
	return strings.HasPrefix(contentType, "text/html") || strings.HasPrefix(contentType, "application/xml") || contentType == "application/json"
}

var zstdEncoder = sync.OnceValues(func() (*zstd.Encoder, error) {
	return zstd.NewWriter(nil, zstd.WithEncoderLevel(zstd.SpeedBetterCompression))
})

// newPageEntry compresses a render. Each page is compressed once per data
// update, so it uses slower, smaller settings than the proxy would.
func newPageEntry(key pageKey, result *pageResult) (*pageEntry, error) {
	var gzipped bytes.Buffer
	writer, err := gzip.NewWriterLevel(&gzipped, gzip.BestCompression)
	if err != nil {
		return nil, fmt.Errorf("compress page: %w", err)
	}
	if _, err := writer.Write(result.body); err != nil {
		return nil, fmt.Errorf("compress page: %w", err)
	}
	if err := writer.Close(); err != nil {
		return nil, fmt.Errorf("compress page: %w", err)
	}
	encoder, err := zstdEncoder()
	if err != nil {
		return nil, fmt.Errorf("compress page: %w", err)
	}
	header := result.header.Clone()
	header.Del("Content-Length")
	return &pageEntry{key: key, header: header, gzip: gzipped.Bytes(), zstd: encoder.EncodeAll(result.body, nil)}, nil
}

// lookupLocked returns the kept rendering of key, marking it recently served.
func (c *renderedPages) lookupLocked(key pageKey) *pageEntry {
	element, ok := c.entries[key.path]
	if !ok {
		return nil
	}
	entry := element.Value.(*pageEntry)
	if entry.key != key {
		return nil
	}
	c.lru.MoveToFront(element)
	return entry
}

// storeLocked keeps entry in place of its path's earlier rendering, then
// drops the least recently served pages past the budget. A page larger than a
// quarter of the budget isn't kept.
func (c *renderedPages) storeLocked(entry *pageEntry) {
	if entry.size() > c.budget/4 {
		return
	}
	if element, ok := c.entries[entry.key.path]; ok {
		c.bytes -= element.Value.(*pageEntry).size()
		c.lru.Remove(element)
	}
	c.entries[entry.key.path] = c.lru.PushFront(entry)
	c.bytes += entry.size()
	for c.bytes > c.budget {
		oldest := c.lru.Back()
		evicted := oldest.Value.(*pageEntry)
		c.lru.Remove(oldest)
		delete(c.entries, evicted.key.path)
		c.bytes -= evicted.size()
	}
}

// serve writes result to one request: a kept page in the encoding the client
// prefers, with its ETag, or the render as it was.
func (c *renderedPages) serve(w http.ResponseWriter, r *http.Request, result *pageResult, key pageKey) {
	if result.degraded {
		markDegraded(r.Context())
	}
	header := w.Header()
	entry := result.entry
	if entry == nil {
		maps.Copy(header, result.header)
		w.WriteHeader(result.status)
		if r.Method != http.MethodHead {
			_, _ = w.Write(result.body)
		}
		return
	}
	body, encoding := entry.gzip, "gzip"
	switch preferredEncoding(r.Header.Get("Accept-Encoding")) {
	case "zstd":
		body, encoding = entry.zstd, "zstd"
	case "":
		if r.Method == http.MethodHead {
			// There is no body to send, so don't decompress one only to
			// measure it; the response simply has no Content-Length.
			body, encoding = nil, ""
			break
		}
		plain, err := gunzip(entry.gzip)
		if err != nil {
			recordPageRenderError(r, err)
			http.Error(w, "render page", http.StatusInternalServerError)
			return
		}
		body, encoding = plain, ""
	}
	maps.Copy(header, entry.header)
	header.Set("ETag", c.etag(key))
	header.Set("Vary", "Accept-Encoding")
	if encoding != "" {
		header.Set("Content-Encoding", encoding)
	}
	if body != nil {
		header.Set("Content-Length", strconv.Itoa(len(body)))
	}
	w.WriteHeader(http.StatusOK)
	if r.Method != http.MethodHead {
		_, _ = w.Write(body)
	}
}

func gunzip(body []byte) ([]byte, error) {
	reader, err := gzip.NewReader(bytes.NewReader(body))
	if err != nil {
		return nil, fmt.Errorf("decompress kept page: %w", err)
	}
	plain, err := io.ReadAll(reader)
	if err != nil {
		return nil, fmt.Errorf("decompress kept page: %w", err)
	}
	return plain, nil
}

// preferredEncoding picks zstd, then gzip, from an Accept-Encoding header,
// or "" for an uncompressed body. A wildcard counts as gzip.
func preferredEncoding(acceptEncoding string) string {
	var gzipOK, zstdOK bool
	for part := range strings.SplitSeq(acceptEncoding, ",") {
		name, params, _ := strings.Cut(strings.TrimSpace(part), ";")
		if !acceptable(params) {
			continue
		}
		switch strings.ToLower(strings.TrimSpace(name)) {
		case "zstd":
			zstdOK = true
		case "gzip", "x-gzip", "*":
			gzipOK = true
		}
	}
	switch {
	case zstdOK:
		return "zstd"
	case gzipOK:
		return "gzip"
	default:
		return ""
	}
}

// acceptable reports whether an Accept-Encoding entry's parameters leave it a
// nonzero quality.
func acceptable(params string) bool {
	for param := range strings.SplitSeq(params, ";") {
		name, value, ok := strings.Cut(strings.TrimSpace(param), "=")
		if ok && strings.EqualFold(strings.TrimSpace(name), "q") {
			quality, err := strconv.ParseFloat(strings.TrimSpace(value), 64)
			return err == nil && quality > 0
		}
	}
	return true
}

// etagMatches compares an If-None-Match header with etag weakly, as a GET
// must: Cloudflare weakens ETags it passes on, and a proxy that compresses a
// response appends its encoding to the tag (Caddy's "-gzip" and "-zstd").
func etagMatches(ifNoneMatch, etag string) bool {
	if ifNoneMatch == "" {
		return false
	}
	want := opaqueTag(etag)
	for candidate := range strings.SplitSeq(ifNoneMatch, ",") {
		// "*" isn't honored: a path with no page, such as a 404, would
		// answer 304.
		tag := opaqueTag(strings.TrimSpace(candidate))
		for _, suffix := range []string{"-gzip", "-zstd", "-br"} {
			tag = strings.TrimSuffix(tag, suffix)
		}
		if tag != "" && tag == want {
			return true
		}
	}
	return false
}

// opaqueTag strips an entity tag's weakness marker and quotes.
func opaqueTag(tag string) string {
	return strings.Trim(strings.TrimPrefix(tag, "W/"), `"`)
}

// pageRecorder holds a render's response.
type pageRecorder struct {
	header http.Header
	status int
	body   bytes.Buffer
}

func (p *pageRecorder) Header() http.Header { return p.header }

func (p *pageRecorder) WriteHeader(status int) {
	if p.status == 0 {
		p.status = status
	}
}

func (p *pageRecorder) Write(body []byte) (int, error) {
	if p.status == 0 {
		if p.header.Get("Content-Type") == "" {
			p.header.Set("Content-Type", http.DetectContentType(body))
		}
		p.status = http.StatusOK
	}
	return p.body.Write(body)
}

func (p *pageRecorder) statusCode() int {
	if p.status == 0 {
		return http.StatusOK
	}
	return p.status
}
