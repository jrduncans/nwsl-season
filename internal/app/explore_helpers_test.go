package app

import (
	"net/url"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/history"
)

// testBasis is the basis a test names with penalties=exclude. Pages always
// render all shots; the browser draws the other basis from its payloads.
func testBasis(query url.Values) history.ScoringBasis {
	if query.Get("penalties") == "exclude" {
		return history.NonPenalty
	}
	return history.AllShots
}

// exploreTeams is Compare teams' default view of the season query names, on
// the basis it names, from summaries without a snapshot. recorded holds each
// season's playoff line teams from recorded qualifiers; see
// explorePlayoffLines.
func exploreTeams(query url.Values, summaries []history.SeasonScoring, archive []cache.HistoricalSeason, recorded map[string]explorePlayoffLineTeams) (exploreTeamsView, error) {
	basis := testBasis(query)
	var base byBasis[exploreTeamSeasonList]
	base.set(basis, exploreTeamSeasonsFor(basis, summaries, archive, recorded))
	return exploreTeamsFrom(exploreSelection{View: "teams", Season: query.Get("season")}, basis, base), nil
}

// exploreThresholds is the thresholds view from summaries, without a
// snapshot.
func exploreThresholds(requestPath string, summaries []history.SeasonScoring, archive []cache.HistoricalSeason) exploreThresholdView {
	return exploreThresholdsFrom(requestPath, history.Thresholds(summaries, archive))
}

// testExploreHeadToHead is Head to head's view of the opponent query names
// from the given summaries and archive, without a full snapshot.
func testExploreHeadToHead(query url.Values, summaries, npSummaries []history.SeasonScoring, archive []cache.HistoricalSeason, selected teamNameView, options []teamNameView) (exploreHeadToHeadView, error) {
	snapshot := &exploreSnapshot{archive: archive, summaries: byBasis[[]history.SeasonScoring]{all: summaries, nonPenalty: npSummaries}, h2h: headToHeadPayload(summaries, npSummaries, archive, options)}
	return exploreHeadToHead(query.Get("opponent"), snapshot, selected, options)
}

// testSeasonTrend is Match by match's default view on the basis query names.
func testSeasonTrend(query url.Values, teams exploreTeamsView, selected teamNameView) (exploreSeasonTrendView, error) {
	return exploreSeasonTrend(testBasis(query), teams, selected), nil
}

// testTeamHistory is Season by season's view of the team query names, on
// the basis it names.
func testTeamHistory(query url.Values, seasons []exploreTeamSeason) (exploreTeamHistoryView, error) {
	return exploreTeamHistory(query.Get("team"), testBasis(query), seasons, seasons)
}
