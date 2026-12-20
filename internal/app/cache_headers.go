package app

import (
	"context"
	"net/http"
	"strings"
	"sync/atomic"

	"github.com/jrduncans/nwsl-season/internal/edgecache"
)

// Cache policies for responses whose handler sets no Cache-Control of its own.
//
// Pages read only the local SQLite cache, which changes when the scheduler
// syncs. Browsers get Cache-Control and always revalidate (max-age=0), which
// an edge hit answers without reaching the origin. Production's Cloudflare
// edge reads Cloudflare-CDN-Cache-Control instead, ahead of Cache-Control, and
// strips it before responses reach visitors. Its cache rule stores a page for
// that header's max-age and keeps nothing it isn't told to.
//
// The edge policies leave out s-maxage, which would stop Cloudflare from
// serving stale copies (it implies proxy-revalidate). stale-while-revalidate
// lets the edge answer the first request after an invalidation or expiry with
// the cached copy while one background fetch replaces it, so no visitor waits
// on a render and the copy is stale for about one render. stale-if-error lets
// the edge answer with a cached copy while the server is down or failing, for
// as long as the edge keeps it.
//
// Deploys and syncs invalidate pages rather than delete them, so the next
// request fetches the page from the server while a failed fetch still falls
// back to the cached copy. When the server invalidates by tag after a sync
// changes data (Options.EdgeCachePurge), pages stay at the edge much longer;
// otherwise expiry alone bounds how stale they get. See README "Runtime and
// deployment".
const (
	// edgeCacheControlHeader carries the edge policy. Cloudflare reads it
	// ahead of Cache-Control and never forwards it.
	edgeCacheControlHeader = "Cloudflare-CDN-Cache-Control"
	// cacheControlPage is what browsers get for every page the edge may
	// keep.
	cacheControlPage = "public, max-age=0"
	// Current and future seasons can change on every sync. Without
	// invalidation, the edge keeps them 15 minutes.
	edgeCacheCurrentPage = "public, max-age=900, stale-while-revalidate=300, stale-if-error=604800"
	// With invalidation, a sync that changes data marks them stale, so expiry
	// only bounds staleness when an invalidation fails. A page nobody
	// requests within stale-while-revalidate of its invalidation waits for
	// one render.
	edgeCachePurgedCurrentPage = "public, max-age=86400, stale-while-revalidate=300, stale-if-error=604800"
	// Earlier seasons are complete and their data rarely changes.
	edgeCachePastSeasonPage       = "public, max-age=86400, stale-while-revalidate=86400, stale-if-error=604800"
	edgeCachePurgedPastSeasonPage = "public, max-age=604800, stale-while-revalidate=86400, stale-if-error=604800"
	// Explore may lag live data by up to 15 minutes. The scheduler
	// invalidates it at most every 10 minutes (TagExplore), so its
	// stale-while-revalidate window outlasts that spacing.
	edgeCacheExplorePage       = "public, max-age=900, stale-while-revalidate=900, stale-if-error=604800"
	edgeCachePurgedExplorePage = "public, max-age=86400, stale-while-revalidate=900, stale-if-error=604800"
	// A degraded page (markDegraded) is one a later request could render
	// better, and nothing invalidates it when it can. The edge keeps it only
	// long enough to shield the server from a burst, though it still beats an
	// error while the server is down. It has no stale-while-revalidate, so
	// once it expires the next visitor gets the better page.
	edgeCacheDegradedPage = "public, max-age=60, stale-if-error=604800"
	// Every sync moves the last-fetched times, but only one that changes data
	// invalidates the edge, so expiry keeps them current.
	edgeCacheLastFetched = "public, max-age=60, stale-while-revalidate=60, stale-if-error=604800"
	// A redirect to a current versioned file, which only a page cached before
	// a deploy or sync links to the old version of: kept just long enough to
	// shield the server from a burst.
	edgeCacheRedirect = "public, max-age=60"
	// A 404 is deterministic for its path until data changes, so the edge
	// answers a crawler's made-up paths for a few minutes. No
	// stale-while-revalidate: once it expires the next request asks the server.
	edgeCacheNotFound = "public, max-age=300, stale-if-error=604800"
	// With invalidation, any data purge or deploy clears a 404 (it carries
	// every tag), so the edge can keep a crawler's made-up paths for a day.
	edgeCachePurgedNotFound = "public, max-age=86400, stale-if-error=604800"
	// Errors, operator endpoints and anything else not listed:
	// stored nowhere, so a transient failure or data-dependent redirect is
	// never replayed.
	cacheControlNoStore = "no-store"
)

// pageCache says whether shared caches may keep a response, for how long, and
// which edge cache invalidations mark it stale.
type pageCache int

const (
	pageNotCached pageCache = iota
	// pageLive can change with current-season data.
	pageLive
	// pagePastSeason belongs to an earlier season.
	pagePastSeason
	// pageExplore is an Explore page, which may lag live data.
	pageExplore
	// pageNotFound is a 404. A path or season that doesn't exist now may
	// after a sync, so any data invalidation clears it.
	pageNotFound
	// pageDeployment changes only with a deploy, which invalidates
	// nwsl-page: /robots.txt and static files requested without their
	// content hash. It keeps live pages' lifetimes.
	pageDeployment
	// pageLastFetched is the last-fetched times (lastFetchedPath).
	pageLastFetched
)

// cachePolicy turns a pageCache into response headers.
type cachePolicy struct {
	currentSeason string
	// purged reports that the server invalidates the edge cache by tag when
	// a sync changes data.
	purged bool
	// mount is the path a reverse proxy forwards unchanged (withBasePath).
	mount string
}

// edgeCacheControl returns the edge policy for kind, or "" when the edge must
// not keep it.
func (p cachePolicy) edgeCacheControl(kind pageCache) string {
	switch {
	case (kind == pageLive || kind == pageDeployment) && p.purged:
		return edgeCachePurgedCurrentPage
	case kind == pageLive || kind == pageDeployment:
		return edgeCacheCurrentPage
	case kind == pagePastSeason && p.purged:
		return edgeCachePurgedPastSeasonPage
	case kind == pagePastSeason:
		return edgeCachePastSeasonPage
	case kind == pageExplore && p.purged:
		return edgeCachePurgedExplorePage
	case kind == pageExplore:
		return edgeCacheExplorePage
	case kind == pageLastFetched:
		return edgeCacheLastFetched
	case kind == pageNotFound && p.purged:
		return edgeCachePurgedNotFound
	case kind == pageNotFound:
		return edgeCacheNotFound
	default:
		return ""
	}
}

// cacheTags lists the edge cache tags whose invalidation marks a page of this
// kind stale.
// Cloudflare strips the header before the response reaches visitors.
func cacheTags(kind pageCache) string {
	switch kind {
	case pageLive, pageLastFetched:
		return edgecache.TagPage + "," + edgecache.TagLive
	case pagePastSeason, pageDeployment:
		return edgecache.TagPage
	case pageExplore:
		return edgecache.TagExplore
	case pageNotFound:
		return edgecache.TagPage + "," + edgecache.TagLive + "," + edgecache.TagExplore
	default:
		return ""
	}
}

// setHeaders gives a response the Cache-Control, edge policy and Cache-Tag for
// kind. The sitemap, which isn't HTML, uses it to choose its kind itself.
func (p cachePolicy) setHeaders(header http.Header, kind pageCache) {
	edge := p.edgeCacheControl(kind)
	if edge == "" {
		header.Set("Cache-Control", cacheControlNoStore)
		return
	}
	header.Set("Cache-Control", cacheControlPage)
	p.setEdgeHeaders(header, kind)
}

// setEdgeHeaders gives a response the edge policy and Cache-Tag for kind and
// leaves Cache-Control to its handler: the static and Explore data handlers
// have browsers revalidate a file requested without its content hash, while
// the edge keeps it until the next invalidation.
func (p cachePolicy) setEdgeHeaders(header http.Header, kind pageCache) {
	edge := p.edgeCacheControl(kind)
	if edge == "" {
		return
	}
	header.Set(edgeCacheControlHeader, edge)
	if tags := cacheTags(kind); tags != "" {
		header.Set("Cache-Tag", tags)
	}
}

type degradedContextKey struct{}

// markDegraded records that the response to ctx's request leaves out something
// after a failed forecast or cache read, or shows data the cache has since
// replaced, so shared caches keep it only briefly. Call it wherever such a
// failure is absorbed into a successful page. Outside a request it does
// nothing.
func markDegraded(ctx context.Context) {
	if degraded, ok := ctx.Value(degradedContextKey{}).(*atomic.Bool); ok {
		degraded.Store(true)
	}
}

// trackDegraded returns a child context with its own degraded flag and a check
// that reports whether markDegraded was called on it, propagating that
// degradation to ctx as well.
func trackDegraded(ctx context.Context) (context.Context, func() bool) {
	degraded := new(atomic.Bool)
	return context.WithValue(ctx, degradedContextKey{}, degraded), func() bool {
		if degraded.Load() {
			markDegraded(ctx)
			return true
		}
		return false
	}
}

// withCacheHeaders gives each response a Cache-Control header, plus the edge
// policy and Cache-Tag where it may be cached, unless its handler already chose a Cache-Control, as
// the static and Explore data handlers do for their versioned URLs.
func withCacheHeaders(policy cachePolicy, next http.Handler) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		degraded := new(atomic.Bool)
		writer := &cacheHeaderWriter{ResponseWriter: w, request: r, policy: policy, degraded: degraded}
		serveCopy(next, writer, r, r.WithContext(context.WithValue(r.Context(), degradedContextKey{}, degraded)))
	})
}

type cacheHeaderWriter struct {
	http.ResponseWriter
	request     *http.Request
	policy      cachePolicy
	degraded    *atomic.Bool
	wroteHeader bool
}

func (w *cacheHeaderWriter) WriteHeader(status int) {
	if !w.wroteHeader {
		w.wroteHeader = true
		header := w.Header()
		if header.Get("Cache-Control") == "" {
			kind := pageCacheFor(w.request, w.policy.mount, status, header.Get("Content-Type"), w.policy.currentSeason)
			w.policy.setHeaders(header, kind)
			if kind != pageNotCached && w.degraded.Load() {
				header.Set(edgeCacheControlHeader, edgeCacheDegradedPage)
			}
		}
	}
	w.ResponseWriter.WriteHeader(status)
}

func (w *cacheHeaderWriter) Write(body []byte) (int, error) {
	if !w.wroteHeader {
		if w.Header().Get("Content-Type") == "" {
			w.Header().Set("Content-Type", http.DetectContentType(body))
		}
		w.WriteHeader(http.StatusOK)
	}
	return w.ResponseWriter.Write(body)
}

// Unwrap lets http.ResponseController reach the underlying writer.
func (w *cacheHeaderWriter) Unwrap() http.ResponseWriter {
	return w.ResponseWriter
}

func pageCacheFor(r *http.Request, mount string, status int, contentType, currentSeason string) pageCache {
	if r.Method != http.MethodGet && r.Method != http.MethodHead {
		return pageNotCached
	}
	routePath, ok := trimMountPath(mount, r.URL.Path)
	if !ok {
		return pageNotCached
	}
	switch {
	case status == http.StatusNotFound:
		return pageNotFound
	case routePath == lastFetchedPath && (status == http.StatusOK || status == http.StatusNotModified):
		return pageLastFetched
	case status == http.StatusOK && (strings.HasPrefix(contentType, "text/html") || routePath == exploreVersionsPath):
	// The page cache's answer to a revalidation of an unchanged page keeps
	// the page's policy, so the edge keeps its copy as long again.
	case status == http.StatusNotModified:
	case isCachedRedirect(status, routePath):
	default:
		return pageNotCached
	}
	if isExplorePath(routePath) {
		return pageExplore
	}
	if season, ok := pathSeason(routePath); ok && isPastSeason(season, currentSeason) {
		return pagePastSeason
	}
	return pageLive
}

// isCachedRedirect reports whether a redirect from routePath depends only on
// the data, so a data invalidation clears it: the site root and /seasons
// (the current season changes with the playoff handoff) and an Explore page
// (a renamed team's former slug).
func isCachedRedirect(status int, routePath string) bool {
	if status != http.StatusSeeOther && status != http.StatusMovedPermanently && status != http.StatusFound {
		return false
	}
	return routePath == "/" || routePath == "/seasons" || isExplorePath(routePath)
}

// isExplorePath reports whether requestPath, the route under any mount path,
// is an Explore page, /explore or a path under it.
func isExplorePath(requestPath string) bool {
	return requestPath == "/explore" || strings.HasPrefix(requestPath, "/explore/")
}

// pathSeason returns the season in a /seasons/{season}/... route.
func pathSeason(requestPath string) (string, bool) {
	rest, ok := strings.CutPrefix(requestPath, "/seasons/")
	if !ok {
		return "", false
	}
	season, _, _ := strings.Cut(rest, "/")
	return season, season != ""
}

// isPastSeason reports whether season is a four-digit year before the current
// season's.
func isPastSeason(season, currentSeason string) bool {
	if len(season) != 4 || len(currentSeason) != 4 {
		return false
	}
	for _, digit := range season + currentSeason {
		if digit < '0' || digit > '9' {
			return false
		}
	}
	return season < currentSeason
}

// Degraded reports whether a response's headers mark it as a stand-in for a
// page the server could render better later (markDegraded), which must not be
// published. Only a response read directly from the server says so: Cloudflare
// strips the header.
func Degraded(header http.Header) bool {
	return header.Get(edgeCacheControlHeader) == edgeCacheDegradedPage
}
