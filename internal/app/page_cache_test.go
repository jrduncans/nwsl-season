package app

import (
	"bytes"
	"compress/gzip"
	"context"
	"io"
	"maps"
	"net/http"
	"net/http/httptest"
	"strconv"
	"sync"
	"sync/atomic"
	"testing"
	"time"

	"github.com/jrduncans/nwsl-season/internal/apptest"
	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/klauspost/compress/zstd"
)

// pageRevisionStore is a store whose page revision a test moves.
type pageRevisionStore struct {
	stageStore
	mu       sync.Mutex
	revision int
	err      error
}

func (s *pageRevisionStore) Revisions(context.Context) (cache.Revisions, error) {
	s.mu.Lock()
	defer s.mu.Unlock()
	return cache.Revisions{Page: strconv.Itoa(s.revision)}, s.err
}

func (s *pageRevisionStore) move(app *application) {
	s.mu.Lock()
	s.revision++
	s.mu.Unlock()
	app.revisionMemo.expire()
}

// pageCacheTest serves one page through the page cache, counting renders.
type pageCacheTest struct {
	app     *application
	store   *pageRevisionStore
	renders atomic.Int32
	// render is the page's handler after counting; it defaults to a fixed
	// HTML page.
	render func(http.ResponseWriter, *http.Request)
}

const pageCacheTestBody = "<!doctype html><title>Standings</title><p>Same page, same data.</p>"

func newPageCacheTest() *pageCacheTest {
	store := &pageRevisionStore{stageStore: stageStore{}}
	test := &pageCacheTest{store: store, app: &application{store: store, rendered: newRenderedPages("test", 1<<20)}}
	test.render = func(w http.ResponseWriter, _ *http.Request) {
		w.Header().Set("Content-Type", "text/html; charset=utf-8")
		_, _ = io.WriteString(w, pageCacheTestBody)
	}
	return test
}

func (p *pageCacheTest) handler() http.HandlerFunc {
	return p.app.cached(func(w http.ResponseWriter, r *http.Request) {
		p.renders.Add(1)
		p.render(w, r)
	})
}

func (p *pageCacheTest) get(t *testing.T, header http.Header) *httptest.ResponseRecorder {
	t.Helper()
	request := httptest.NewRequest(http.MethodGet, "/seasons/2026/regular-season", nil)
	maps.Copy(request.Header, header)
	response := httptest.NewRecorder()
	p.handler()(response, request)
	return response
}

func decodedBody(t *testing.T, response *httptest.ResponseRecorder) string {
	t.Helper()
	body := response.Body.Bytes()
	switch encoding := response.Header().Get("Content-Encoding"); encoding {
	case "gzip":
		reader, err := gzip.NewReader(bytes.NewReader(body))
		if err != nil {
			t.Fatal(err)
		}
		if body, err = io.ReadAll(reader); err != nil {
			t.Fatal(err)
		}
	case "zstd":
		decoder, err := zstd.NewReader(nil)
		if err != nil {
			t.Fatal(err)
		}
		defer decoder.Close()
		if body, err = decoder.DecodeAll(body, nil); err != nil {
			t.Fatal(err)
		}
	case "":
	default:
		t.Fatalf("Content-Encoding = %q", encoding)
	}
	return string(body)
}

// A repeat request for the same page and data is answered from memory, in
// the encoding the client prefers, already compressed.
func TestPageCacheServesRepeatsCompressedFromMemory(t *testing.T) {
	p := newPageCacheTest()
	first := p.get(t, nil)
	if first.Code != http.StatusOK || decodedBody(t, first) != pageCacheTestBody {
		t.Fatalf("first: status = %d, body = %q", first.Code, first.Body.String())
	}
	for _, test := range []struct{ accept, encoding string }{
		{"gzip, deflate, br, zstd", "zstd"},
		{"gzip, br", "gzip"},
		{"zstd;q=0, gzip;q=0.5", "gzip"},
		{"*", "gzip"},
		{"", ""},
		{"br", ""},
	} {
		response := p.get(t, http.Header{"Accept-Encoding": {test.accept}})
		if got := response.Header().Get("Content-Encoding"); got != test.encoding {
			t.Errorf("Accept-Encoding %q: Content-Encoding = %q, want %q", test.accept, got, test.encoding)
		}
		if got := decodedBody(t, response); got != pageCacheTestBody {
			t.Errorf("Accept-Encoding %q: body = %q", test.accept, got)
		}
		if got := response.Header().Get("Content-Length"); got != strconv.Itoa(response.Body.Len()) {
			t.Errorf("Accept-Encoding %q: Content-Length = %q for %d bytes", test.accept, got, response.Body.Len())
		}
		if got := response.Header().Get("Vary"); got != "Accept-Encoding" {
			t.Errorf("Vary = %q", got)
		}
		if response.Header().Get("ETag") != first.Header().Get("ETag") || first.Header().Get("ETag") == "" {
			t.Errorf("ETag = %q, first = %q", response.Header().Get("ETag"), first.Header().Get("ETag"))
		}
	}
	if got := p.renders.Load(); got != 1 {
		t.Fatalf("renders = %d, want 1", got)
	}

	// New data is a new page.
	p.store.move(p.app)
	if response := p.get(t, nil); response.Header().Get("ETag") == first.Header().Get("ETag") {
		t.Error("the ETag didn't change with the data")
	}
	if got := p.renders.Load(); got != 2 {
		t.Fatalf("renders after a data change = %d, want 2", got)
	}
}

// Paths that decode alike but are spelled differently on the wire are
// different pages: ServeMux routes on the escaped path, so /teams/a%2Fb and
// /teams/a/b can reach different handlers, and neither may be served the
// other's page.
func TestPageCacheKeysOnTheEscapedPath(t *testing.T) {
	p := newPageCacheTest()
	p.render = func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "text/html; charset=utf-8")
		spelling := "plain"
		if r.URL.RawPath != "" {
			spelling = "escaped"
		}
		_, _ = io.WriteString(w, spelling)
	}
	get := func(target string) string {
		t.Helper()
		response := httptest.NewRecorder()
		p.handler()(response, httptest.NewRequest(http.MethodGet, target, nil))
		if response.Code != http.StatusOK {
			t.Fatalf("%s: status = %d", target, response.Code)
		}
		return decodedBody(t, response)
	}
	for _, test := range []struct{ target, want string }{
		{"/teams/a/b", "plain"},
		{"/teams/a%2Fb", "escaped"},
		{"/teams/a/b", "plain"},
	} {
		if got := get(test.target); got != test.want {
			t.Errorf("%s: body = %q, want %q", test.target, got, test.want)
		}
	}
	if got := p.renders.Load(); got != 2 {
		t.Errorf("renders = %d, want 2", got)
	}
}

// A HEAD request is answered from the kept page without a body, however the
// client accepts encodings, and a HEAD that misses renders the page once for
// the GET requests that follow.
func TestPageCacheAnswersHeadWithoutABody(t *testing.T) {
	p := newPageCacheTest()
	head := func(acceptEncoding string) *httptest.ResponseRecorder {
		request := httptest.NewRequest(http.MethodHead, "/seasons/2026/regular-season", nil)
		request.Header.Set("Accept-Encoding", acceptEncoding)
		response := httptest.NewRecorder()
		p.handler()(response, request)
		return response
	}

	first := head("zstd")
	if first.Code != http.StatusOK || first.Body.Len() != 0 {
		t.Fatalf("HEAD miss: status = %d with %d body bytes", first.Code, first.Body.Len())
	}
	for _, acceptEncoding := range []string{"zstd", "gzip", ""} {
		response := head(acceptEncoding)
		if response.Code != http.StatusOK || response.Body.Len() != 0 {
			t.Errorf("Accept-Encoding %q: status = %d with %d body bytes", acceptEncoding, response.Code, response.Body.Len())
		}
		if got := response.Header().Get("ETag"); got == "" || got != first.Header().Get("ETag") {
			t.Errorf("Accept-Encoding %q: ETag = %q, want %q", acceptEncoding, got, first.Header().Get("ETag"))
		}
		if acceptEncoding == "" && response.Header().Get("Content-Length") != "" {
			t.Errorf("identity HEAD has Content-Length %q without a body to measure", response.Header().Get("Content-Length"))
		}
	}
	if got := p.get(t, nil); decodedBody(t, got) != pageCacheTestBody {
		t.Errorf("GET after HEAD: body = %q", got.Body.String())
	}
	if got := p.renders.Load(); got != 1 {
		t.Fatalf("renders = %d, want 1 for a HEAD and the requests after it", got)
	}
}

// Concurrent requests for a page nobody has rendered for this data wait for
// one render.
func TestPageCacheRendersConcurrentMissesOnce(t *testing.T) {
	p := newPageCacheTest()
	release := make(chan struct{})
	page := p.render
	p.render = func(w http.ResponseWriter, r *http.Request) {
		<-release
		page(w, r)
	}
	const requests = 8
	responses := make([]*httptest.ResponseRecorder, requests)
	var group sync.WaitGroup
	for i := range requests {
		group.Go(func() { responses[i] = p.get(t, http.Header{"Accept-Encoding": {"gzip"}}) })
	}
	// Let every request reach the cache before the render finishes.
	deadline := time.Now().Add(5 * time.Second)
	for p.renders.Load() == 0 && time.Now().Before(deadline) {
		time.Sleep(time.Millisecond)
	}
	time.Sleep(50 * time.Millisecond)
	close(release)
	group.Wait()
	if got := p.renders.Load(); got != 1 {
		t.Fatalf("renders = %d, want 1", got)
	}
	for i, response := range responses {
		if response.Code != http.StatusOK || decodedBody(t, response) != pageCacheTestBody {
			t.Errorf("request %d: status = %d, body = %q", i, response.Code, response.Body.String())
		}
	}
}

// A page that left something out, or an error, is served as rendered and
// rendered again next time; requests waiting for it share it.
func TestPageCacheKeepsOnlyCompletePages(t *testing.T) {
	for name, render := range map[string]func(http.ResponseWriter, *http.Request){
		"degraded": func(w http.ResponseWriter, r *http.Request) {
			markDegraded(r.Context())
			w.Header().Set("Content-Type", "text/html; charset=utf-8")
			_, _ = io.WriteString(w, pageCacheTestBody)
		},
		"error": func(w http.ResponseWriter, _ *http.Request) {
			http.Error(w, "nope", http.StatusInternalServerError)
		},
		"not found": func(w http.ResponseWriter, r *http.Request) { http.NotFound(w, r) },
	} {
		t.Run(name, func(t *testing.T) {
			p := newPageCacheTest()
			p.render = render
			for range 2 {
				degraded := new(atomic.Bool)
				request := httptest.NewRequest(http.MethodGet, "/seasons/2026/regular-season", nil)
				request = request.WithContext(context.WithValue(request.Context(), degradedContextKey{}, degraded))
				request.Header.Set("Accept-Encoding", "gzip")
				response := httptest.NewRecorder()
				p.handler()(response, request)
				if response.Header().Get("ETag") != "" || response.Header().Get("Content-Encoding") != "" {
					t.Errorf("ETag = %q, Content-Encoding = %q, want neither", response.Header().Get("ETag"), response.Header().Get("Content-Encoding"))
				}
				if want := name == "degraded"; degraded.Load() != want {
					t.Errorf("request degraded = %t, want %t", degraded.Load(), want)
				}
			}
			if got := p.renders.Load(); got != 2 {
				t.Fatalf("renders = %d, want 2", got)
			}
		})
	}
}

// When the request rendering a page gives up, a request waiting for it renders
// it itself rather than share an answer to nobody.
func TestPageCacheWaiterRendersAfterAbandonedRender(t *testing.T) {
	p := newPageCacheTest()
	started, release := make(chan struct{}), make(chan struct{})
	page := p.render
	p.render = func(w http.ResponseWriter, r *http.Request) {
		if p.renders.Load() == 1 {
			close(started)
			<-release
			http.Error(w, "gave up", http.StatusServiceUnavailable)
			return
		}
		page(w, r)
	}
	ctx, cancel := context.WithCancel(context.Background())
	done := make(chan struct{})
	go func() {
		defer close(done)
		p.handler()(httptest.NewRecorder(), httptest.NewRequestWithContext(ctx, http.MethodGet, "/seasons/2026/regular-season", nil))
	}()
	<-started
	waiter := make(chan *httptest.ResponseRecorder)
	go func() { waiter <- p.get(t, nil) }()
	time.Sleep(50 * time.Millisecond)
	cancel()
	close(release)
	<-done
	if response := <-waiter; response.Code != http.StatusOK || decodedBody(t, response) != pageCacheTestBody {
		t.Fatalf("waiter: status = %d, body = %q", response.Code, response.Body.String())
	}
	if got := p.renders.Load(); got != 2 {
		t.Fatalf("renders = %d, want 2", got)
	}
}

// Without a readable revision there is no key, so pages render as before.
func TestPageCacheStepsAsideWithoutARevision(t *testing.T) {
	p := newPageCacheTest()
	p.store.err = errTransientLoad
	for range 2 {
		if response := p.get(t, nil); response.Code != http.StatusOK || response.Header().Get("ETag") != "" {
			t.Fatalf("status = %d, ETag = %q", response.Code, response.Header().Get("ETag"))
		}
	}
	if got := p.renders.Load(); got != 2 {
		t.Fatalf("renders = %d, want 2", got)
	}
}

// Kept pages stay within the budget, the least recently served going first.
func TestPageCacheEvictsLeastRecentlyServed(t *testing.T) {
	c := newRenderedPages("test", 16*pageCacheEntryOverhead)
	entry := func(path string) *pageEntry {
		return &pageEntry{key: pageKey{path: path, revision: "1"}, gzip: make([]byte, pageCacheEntryOverhead)}
	}
	for _, path := range []string{"/a", "/b", "/c", "/d", "/e", "/f", "/g", "/h", "/i", "/j"} {
		c.storeLocked(entry(path))
		c.lookupLocked(pageKey{path: "/a", revision: "1"})
	}
	if c.bytes > c.budget {
		t.Fatalf("bytes = %d over the budget %d", c.bytes, c.budget)
	}
	if c.lookupLocked(pageKey{path: "/a", revision: "1"}) == nil {
		t.Error("the most recently served page was dropped")
	}
	if c.lookupLocked(pageKey{path: "/b", revision: "1"}) != nil {
		t.Error("the least recently served page was kept")
	}
}

func TestETagMatchesWeakly(t *testing.T) {
	const etag = `W/"0123456789abcdef"`
	for header, want := range map[string]bool{
		etag:                            true,
		`"0123456789abcdef"`:            true,
		`W/"0123456789abcdef-gzip"`:     true,
		`"0123456789abcdef-zstd"`:       true,
		`"other", W/"0123456789abcdef"`: true,
		`"other"`:                       false,
		`*`:                             false,
		``:                              false,
	} {
		if got := etagMatches(header, etag); got != want {
			t.Errorf("etagMatches(%q) = %t, want %t", header, got, want)
		}
	}
}

// Through the whole server: a page carries its version, a revalidation of an
// unchanged page answers 304 with the page's cache policy, and a data change
// makes it a new page.
func TestUnchangedPageRevalidatesWithNotModified(t *testing.T) {
	ctx := context.Background()
	db, err := cache.Open(ctx, t.TempDir()+"/cache.sqlite")
	if err != nil {
		t.Fatal(err)
	}
	defer func() { _ = db.Close() }()
	apptest.Seed(t, db, apptest.ScenarioNames()[0])
	application := NewApplication(db, Options{CurrentSeason: "2026", Location: time.UTC, ForecastIterations: 20, EdgeCachePurge: true})
	if err := application.RebuildArchiveCaches(ctx); err != nil {
		t.Fatal(err)
	}
	serve := func(header http.Header) *httptest.ResponseRecorder {
		t.Helper()
		request := httptest.NewRequest(http.MethodGet, "/explore/season-by-season", nil)
		maps.Copy(request.Header, header)
		response := httptest.NewRecorder()
		application.ServeHTTP(response, request)
		return response
	}
	page := serve(http.Header{"Accept-Encoding": {"gzip"}})
	etag := page.Header().Get("ETag")
	if page.Code != http.StatusOK || etag == "" || page.Header().Get("Content-Encoding") != "gzip" {
		t.Fatalf("status = %d, ETag = %q, Content-Encoding = %q: %s", page.Code, etag, page.Header().Get("Content-Encoding"), page.Body.String())
	}
	revalidated := serve(http.Header{"If-None-Match": {`W/"` + opaqueTag(etag) + `-gzip"`}})
	if revalidated.Code != http.StatusNotModified || revalidated.Body.Len() != 0 {
		t.Fatalf("revalidation: status = %d, body = %q", revalidated.Code, revalidated.Body.String())
	}
	for _, name := range []string{"Cache-Control", edgeCacheControlHeader, "Cache-Tag"} {
		if got, want := revalidated.Header().Get(name), page.Header().Get(name); got != want || got == "" {
			t.Errorf("304 %s = %q, want the page's %q", name, got, want)
		}
	}
	if got := revalidated.Header().Get("ETag"); got != etag {
		t.Errorf("304 ETag = %q, want %q", got, etag)
	}

	now := time.Now().UTC()
	team := cache.Team{ASAID: "new-team", Name: "New Team", ShortName: "New", Abbreviation: "NEW", RawJSON: "{}"}
	if _, err := db.UpsertTeams(ctx, []cache.Team{team}, cache.FullRefreshMetadata{Trigger: cache.SourceTriggerCLI, StartedAt: now, FinishedAt: now}); err != nil {
		t.Fatal(err)
	}
	application.app.revisionMemo.expire()
	if changed := serve(http.Header{"If-None-Match": {etag}}); changed.Code != http.StatusOK || changed.Header().Get("ETag") == etag {
		t.Fatalf("after a sync: status = %d, ETag = %q, want a new page", changed.Code, changed.Header().Get("ETag"))
	}
}

// sitemapArchiveStore serves stages and an archive, counting archive reads.
type sitemapArchiveStore struct {
	stageStore
	archive      []cache.HistoricalSeason
	archiveReads atomic.Int32
}

func (s *sitemapArchiveStore) HistoricalRegularSeasons(context.Context) ([]cache.HistoricalSeason, error) {
	s.archiveReads.Add(1)
	return s.archive, nil
}

func (s *sitemapArchiveStore) Revisions(context.Context) (cache.Revisions, error) {
	return cache.Revisions{Page: "1"}, nil
}

// The sitemap lists Explore's team pages from the snapshot, and repeat
// fetches come from the page cache, so none reads the archive.
func TestSitemapReusesTheExploreSnapshot(t *testing.T) {
	store := &sitemapArchiveStore{
		stageStore: stageStore{{"2026", "Regular Season"}: testSeasonData()},
		archive:    testArchive(t, map[string]archiveState{"2025": {Lifecycle: cache.SourceScopeCompleted, Goals: 3, XGCovered: 20}}),
	}
	application := NewApplication(store, Options{CurrentSeason: "2026", Rules: testRules(30), ForecastIterations: 20, Location: time.UTC, PublicURL: "https://example.test/"})
	if err := application.RebuildArchiveCaches(context.Background()); err != nil {
		t.Fatal(err)
	}
	var first string
	for i := range 3 {
		response := get(t, application, "/sitemap.xml")
		if response.Code != http.StatusOK {
			t.Fatalf("status = %d: %s", response.Code, response.Body.String())
		}
		if i == 0 {
			first = response.Body.String()
		} else if response.Body.String() != first {
			t.Fatal("a repeat fetch listed different pages")
		}
	}
	if got := store.archiveReads.Load(); got != 1 {
		t.Fatalf("archive reads = %d, want only the snapshot build's", got)
	}
}
