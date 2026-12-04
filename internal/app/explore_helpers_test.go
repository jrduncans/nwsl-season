package app

import (
	"net/url"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/history"
)

// exploreTeams is Compare teams' view of query from summaries on the query's
// basis, without a snapshot. recorded holds each season's playoff line teams
// from recorded qualifiers; see explorePlayoffLines.
func exploreTeams(query url.Values, summaries []history.SeasonScoring, archive []cache.HistoricalSeason, recorded map[string]explorePlayoffLineTeams) (exploreTeamsView, error) {
	basis, err := penaltiesBasis(query)
	if err != nil {
		return exploreTeamsView{}, err
	}
	var base byBasis[exploreTeamSeasonList]
	base.set(basis, exploreTeamSeasonsFor(basis, summaries, archive, recorded))
	return exploreTeamsFrom(query, base)
}

// exploreThresholds is the thresholds view of query from summaries, without
// a snapshot.
func exploreThresholds(requestPath string, query url.Values, summaries []history.SeasonScoring, archive []cache.HistoricalSeason) (exploreThresholdView, error) {
	return exploreThresholdsFrom(requestPath, query, history.Thresholds(summaries, archive))
}

// testExploreHeadToHead is Head to head's view of query from the given
// summaries and archive, without a full snapshot.
func testExploreHeadToHead(query url.Values, summaries, npSummaries []history.SeasonScoring, archive []cache.HistoricalSeason, selected teamNameView, options []teamNameView) (exploreHeadToHeadView, error) {
	snapshot := &exploreSnapshot{archive: archive, summaries: byBasis[[]history.SeasonScoring]{all: summaries, nonPenalty: npSummaries}, h2h: headToHeadPayload(summaries, npSummaries, archive, options)}
	return exploreHeadToHead(query, snapshot, selected, options)
}
