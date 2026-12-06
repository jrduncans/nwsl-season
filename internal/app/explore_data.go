package app

import (
	"crypto/sha256"
	"encoding/hex"
	"net/http"
	"strings"

	"github.com/jrduncans/nwsl-season/internal/history"
	"github.com/jrduncans/nwsl-season/internal/telemetry"
)

// Explore's browser payloads are the same whatever the page's path names,
// so the page links them instead of embedding them. explore.js fetches them
// from /explore/data/{part}.{version}.json, where part is "shared" or a basis
// key, with "-no-benchmarks" after a basis key for the payload without
// forecast benchmarks. Each link carries its part's content version in the
// file name, so a browser or proxy may keep a versioned response for good. See docs/explore-guide.md "Browser payloads".

// exploreDataPath is the route's path, before the part name.
const exploreDataPath = "/explore/data/"

// exploreSharedData is every payload that carries both bases or none.
type exploreSharedData struct {
	H2H         exploreHeadToHeadPayload  `json:"h2h"`
	TeamSeasons exploreTeamSeasonsPayload `json:"teamSeasons"`
	Thresholds  []exploreThresholdRecord  `json:"thresholds"`
	Parity      []exploreParityRecord     `json:"parity"`
	// Views is the view registry (explore_views.go).
	Views []exploreViewGroup `json:"views"`
	// Teams maps each team ID to its slug in team views' paths
	// (explore_team_paths.go).
	Teams map[string]string `json:"teams"`
	// TitleSuffix and MaxTitleLength let explore.js build a team page's
	// <title> as documentTitle does.
	TitleSuffix    string `json:"titleSuffix"`
	MaxTitleLength int    `json:"maxTitleLength"`
}

// exploreDataRequest selects a payload instead of the page. Part is "" for
// the page. SkipForecast builds the payload a SkipsForecast view links, with
// no forecast benchmarks. Version is the version the client asked for, and
// File is the requested file's name without it.
type exploreDataRequest struct {
	Part, Version, File string
	SkipForecast        bool
}

// noBenchmarksSuffix follows a basis key in the file name of the payload
// without forecast benchmarks.
const noBenchmarksSuffix = "-no-benchmarks"

// parseExploreDataFile reads a payload file name, such as
// "all-no-benchmarks.0123456789ab.json" or "shared.json". It reports false
// for a name that is not one of the payloads.
func parseExploreDataFile(name string) (request exploreDataRequest, ok bool) {
	file, version := splitVersionedName(name)
	part, isJSON := strings.CutSuffix(file, ".json")
	if !isJSON {
		return exploreDataRequest{}, false
	}
	base, skip := strings.CutSuffix(part, noBenchmarksSuffix)
	switch {
	case base == "shared" && !skip,
		base == basisKey(history.AllShots), base == basisKey(history.NonPenalty):
		return exploreDataRequest{Part: base, Version: version, File: file, SkipForecast: skip}, true
	}
	return exploreDataRequest{}, false
}

// exploreDataPart is one encoded payload and its content version.
type exploreDataPart struct {
	body    []byte
	version string
}

func encodeExploreData(value any) (exploreDataPart, error) {
	body, err := payload(value).MarshalJSON()
	if err != nil {
		return exploreDataPart{}, err
	}
	sum := sha256.Sum256(body)
	return exploreDataPart{body: body, version: hex.EncodeToString(sum[:6])}, nil
}

// exploreDataLinks are the page's versioned payload links, relative to the
// page: the shared part, the all-shots part and the non-penalty part.
type exploreDataLinks struct {
	Shared, Basis, Other string
}

// exploreDataURL links one part from the page at fromPath.
func exploreDataURL(fromPath, part string, skipForecast bool, version string) string {
	if skipForecast {
		part += noBenchmarksSuffix
	}
	return relativeURL(fromPath, exploreDataPath+versionedName(part+".json", version))
}

// preloader is a page that names fetches for the browser to start while it
// parses the page.
type preloader interface{ preloadLinks() []string }

// preloads is the page's preload links, for the head template.
func preloads(page any) []string {
	if p, ok := page.(preloader); ok {
		return p.preloadLinks()
	}
	return nil
}

// preloadLinks are the payloads the page draws its charts from.
func (p explorePage) preloadLinks() []string {
	if p.Data.Shared == "" {
		return nil
	}
	return []string{p.Data.Shared, p.Data.Basis}
}

// exploreData serves one Explore payload. It builds the payload the page
// would link, so a current link's version matches and the response may be
// kept for good. Any other version gets the current payload, revalidated on
// every use.
func (a *application) exploreData(w http.ResponseWriter, r *http.Request) {
	request, ok := parseExploreDataFile(r.PathValue("part"))
	if !ok {
		http.NotFound(w, r)
		return
	}
	snapshot, err := a.exploreSnapshot(r.Context())
	if err != nil {
		if r.Context().Err() != nil {
			// The client went away while waiting; the build carries on. A
			// canceled context logs at DEBUG.
			recordPageLoadError(r, err, telemetry.ErrorTypeCanceled)
			return
		}
		status, message, cause := exploreSnapshotFailure(err)
		recordPageLoadError(r, cause, telemetry.ErrorTypeOther)
		http.Error(w, message, status)
		return
	}
	// Build from the default view. The payloads don't depend on the path
	// (TestExploreDataMatchesPage).
	page := r.Clone(r.Context())
	page.URL.Path = "/explore"
	page.URL.RawQuery = ""
	a.renderExplore(w, page, snapshot, exploreSelection{View: exploreViewGroups[0].Views[0].Key}, request)
}

// writeExploreData writes a payload with its cache policy: for good when the
// client asked for its version; revalidated against it by browsers when the
// client named no version, while the edge keeps it like an Explore page until
// the next nwsl-explore invalidation; and a short-lived redirect to the current version otherwise (a
// page cached before a sync links the version it replaced).
func writeExploreData(w http.ResponseWriter, r *http.Request, policy cachePolicy, request exploreDataRequest, part exploreDataPart) {
	etag := `"` + part.version + `"`
	switch request.Version {
	case part.version:
		w.Header().Set("Cache-Control", "public, max-age=31536000, immutable")
	case "":
		w.Header().Set("Cache-Control", "no-cache")
		policy.setEdgeHeaders(w.Header(), pageExplore)
	default:
		w.Header().Set("Cache-Control", cacheControlPage)
		w.Header().Set(edgeCacheControlHeader, edgeCacheRedirect)
		w.Header().Set("Cache-Tag", cacheTags(pageExplore))
		redirectRelative(w, versionedName(request.File, part.version), http.StatusTemporaryRedirect)
		return
	}
	w.Header().Set("ETag", etag)
	if r.Header.Get("If-None-Match") == etag {
		w.WriteHeader(http.StatusNotModified)
		return
	}
	w.Header().Set("Content-Type", "application/json")
	_, _ = w.Write(part.body)
}

// exploreBasisPayload is the basis-specific payload for one basis.
func exploreBasisPayload(basis history.ScoringBasis, summaries []history.SeasonScoring, teams exploreTeamsView) exploreBasisData {
	return exploreBasisData{
		DefaultTeamSeason: teams.DefaultTeamSeason,
		ChartData:         exploreChartRecords(summaries),
		TeamSeasons:       teams.TeamSeasons,
		HistoryContext:    exploreHistoryContextData(teams.TeamSeasons, basis),
		HomeAdvantage:     exploreHomeAdvantageRecords(history.HomeAdvantage(summaries)),
	}
}
