package app

import (
	"encoding/json"
	"net/http"
	"slices"
	"strings"

	"github.com/jrduncans/nwsl-season/internal/history"
	"github.com/jrduncans/nwsl-season/internal/telemetry"
)

// Explore's browser payloads are the same for every page, and change with
// any result, so no page embeds or names them: it would change too. A page
// links exploreVersionsPath, the one small file that names the current data
// files, and explore-start.js fetches them from
// /explore/data/{part}.{version}.json, where part is "shared", a basis key or
// "views". The version is of the content, so a browser or proxy may keep a
// versioned response for good. See docs/explore-guide.md "Browser payloads".

// exploreDataPath is the route's path, before the part name.
const exploreDataPath = "/explore/data/"

// exploreVersionsPath names each part's current file, relative to itself.
const exploreVersionsPath = exploreDataPath + "current.json"

// The parts besides the basis keys. Views is every view's default render,
// for the views a page doesn't hold.
const (
	exploreSharedPart = "shared"
	exploreViewsPart  = "views"
	// exploreVersions asks renderExplore for exploreVersionsPath.
	exploreVersions = "current"
)

// exploreDataParts lists every part.
func exploreDataParts() []string {
	return []string{exploreSharedPart, basisKey(history.AllShots), basisKey(history.NonPenalty), exploreViewsPart}
}

// exploreSharedData is every payload that carries both bases or none.
type exploreSharedData struct {
	H2H         exploreHeadToHeadPayload  `json:"h2h"`
	TeamSeasons exploreTeamSeasonsPayload `json:"teamSeasons"`
	Thresholds  []exploreThresholdRecord  `json:"thresholds"`
	Parity      []exploreParityRecord     `json:"parity"`
	// Defaults are the selections a page without them in its path shows.
	Defaults exploreDefaults `json:"defaults"`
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

// exploreDefaults are named as explore.js keeps them in the root's dataset.
// The default season of teams depends on the basis (exploreBasisData).
type exploreDefaults struct {
	ThresholdSeason string `json:"defaultThresholdSeason"`
	ParitySeason    string `json:"defaultParitySeason"`
	HistoryTeam     string `json:"defaultHistoryTeam"`
}

// exploreDataRequest selects a data file instead of the page. Part is "" for
// the page. Version is the version the client asked for, and File is the
// requested file's name without it.
type exploreDataRequest struct {
	Part, Version, File string
}

// parseExploreDataFile reads a payload file name, such as
// "all.0123456789ab.json" or "shared.json". It reports false for a name that
// is not one of the payloads.
func parseExploreDataFile(name string) (request exploreDataRequest, ok bool) {
	file, version := splitVersionedName(name)
	part, isJSON := strings.CutSuffix(file, ".json")
	if !isJSON || !slices.Contains(exploreDataParts(), part) {
		return exploreDataRequest{}, false
	}
	return exploreDataRequest{Part: part, Version: version, File: file}, true
}

// versionedData is one encoded data file and its content version.
type versionedData struct {
	body    []byte
	version string
}

func encodeExploreData(value any) (versionedData, error) {
	body, err := payload(value).MarshalJSON()
	if err != nil {
		return versionedData{}, err
	}
	return versionedData{body: body, version: contentVersion(body)}, nil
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

// preloadLinks is the file that leads to the page's data.
func (p explorePage) preloadLinks() []string { return []string{p.VersionsPath} }

// exploreData serves one Explore payload. A request for its current version
// may be kept for good. Any other version gets the current payload,
// revalidated on every use.
func (a *application) exploreData(w http.ResponseWriter, r *http.Request) {
	request, ok := parseExploreDataFile(r.PathValue("part"))
	if !ok {
		http.NotFound(w, r)
		return
	}
	a.serveExploreData(w, r, request)
}

// exploreCurrentVersions serves exploreVersionsPath.
func (a *application) exploreCurrentVersions(w http.ResponseWriter, r *http.Request) {
	a.serveExploreData(w, r, exploreDataRequest{Part: exploreVersions})
}

func (a *application) serveExploreData(w http.ResponseWriter, r *http.Request, request exploreDataRequest) {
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
	// Build from the default view, as the payloads belong to no page.
	page := r.Clone(r.Context())
	page.URL.Path = "/explore"
	page.URL.RawQuery = ""
	a.renderExplore(w, page, snapshot, exploreSelection{View: exploreViewGroups[0].Views[0].Key}, request)
}

// writeExploreData writes the requested part, or with exploreVersions every
// part's current file name. page is the default page's data on all shots, and
// otherTeams its teams on the other basis. The snapshot keeps each encoding.
// Only an active season's forecast benchmarks can change without a new
// snapshot, so they name the variant.
func (a *application) writeExploreData(w http.ResponseWriter, r *http.Request, snapshot *exploreSnapshot, page explorePage, otherTeams exploreTeamsView, data exploreDataRequest) {
	teams := page.exploreTeamsView
	basis, otherBasis := page.Basis, otherBasisOf(page.Basis)
	values := map[string]struct {
		variant string
		value   func() (any, error)
	}{
		exploreSharedPart: {"", func() (any, error) {
			return exploreSharedData{
				H2H: page.H2HData, TeamSeasons: page.TeamSeasonsData, Thresholds: page.ThresholdData, Parity: page.ParityData,
				Defaults: exploreDefaults{ThresholdSeason: page.ThresholdDefault, ParitySeason: page.ParityDefaultSeason, HistoryTeam: page.HistoryDefaultTeam},
				Views:    exploreViewGroups, Teams: page.teamPaths.slugs, TitleSuffix: titleSuffix, MaxTitleLength: maxTitleLength,
			}, nil
		}},
		basisKey(basis): {exploreForecastVariant(teams), func() (any, error) {
			return exploreBasisPayload(basis, snapshot.summaries.on(basis), teams), nil
		}},
		basisKey(otherBasis): {exploreForecastVariant(otherTeams), func() (any, error) {
			return exploreBasisPayload(otherBasis, snapshot.summaries.on(otherBasis), otherTeams), nil
		}},
		exploreViewsPart: {exploreForecastVariant(teams), func() (any, error) {
			page.allViews = true
			var body strings.Builder
			if err := a.pages.ExecuteTemplate(&body, "explorePanels", &page); err != nil {
				return nil, err
			}
			return body.String(), nil
		}},
	}
	encode := func(part string) (versionedData, error) {
		source := values[part]
		return snapshot.part(exploreDataPartKey{part: part, variant: source.variant}, func() (versionedData, error) {
			value, err := source.value()
			if err != nil {
				return versionedData{}, err
			}
			return encodeExploreData(value)
		})
	}
	fail := func(err error) {
		recordPageLoadError(r, err, telemetry.ErrorTypeOther)
		http.Error(w, serverErrorMessage, http.StatusInternalServerError)
	}
	if data.Part != exploreVersions {
		part, err := encode(data.Part)
		if err != nil {
			fail(err)
			return
		}
		writeVersionedData(w, r, a.cachePolicy(), pageExplore, data.File, data.Version, part)
		return
	}
	files := make(map[string]string, len(values))
	for _, name := range exploreDataParts() {
		part, err := encode(name)
		if err != nil {
			fail(err)
			return
		}
		files[name] = versionedName(name+".json", part.version)
	}
	body, err := json.Marshal(files)
	if err != nil {
		fail(err)
		return
	}
	w.Header().Set("Content-Type", "application/json")
	_, _ = w.Write(body)
}

// writeVersionedData writes a data file a page links by its content version,
// with its cache policy: for good when the client asked for this version;
// revalidated by browsers when it named none, while the edge keeps it like a
// page of this kind until the next invalidation; and a short-lived redirect to
// the current version otherwise (a page cached before a sync links the version
// it replaced). file is the requested name without a version.
func writeVersionedData(w http.ResponseWriter, r *http.Request, policy cachePolicy, kind pageCache, file, requested string, part versionedData) {
	etag := `"` + part.version + `"`
	switch requested {
	case part.version:
		w.Header().Set("Cache-Control", "public, max-age=31536000, immutable")
	case "":
		w.Header().Set("Cache-Control", "no-cache")
		policy.setEdgeHeaders(w.Header(), kind)
	default:
		w.Header().Set("Cache-Control", cacheControlPage)
		w.Header().Set(edgeCacheControlHeader, edgeCacheRedirect)
		w.Header().Set("Cache-Tag", cacheTags(kind))
		redirectRelative(w, versionedName(file, part.version), http.StatusTemporaryRedirect)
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
