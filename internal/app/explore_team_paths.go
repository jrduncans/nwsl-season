package app

import (
	"fmt"
	"maps"
	"net/url"
	"slices"
	"strings"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/history"
)

// exploreTeamSlug names a team in the Team profile views' paths, as in
// /explore/season-by-season/portland-thorns. A slug belongs to one ASA team ID,
// never to a club across IDs. Former keeps a renamed team's old slugs working:
// they redirect to Slug, which is the canonical one.
type exploreTeamSlug struct {
	Slug   string
	Former []string
}

// exploreTeamSlugs fixes each known team's slug, so a team ASA renames keeps
// its pages until someone chooses a new slug here and moves the old one to
// Former. A team missing here, such as a new expansion club, takes a slug
// derived from its newest name (deriveExploreTeamSlug).
var exploreTeamSlugs = map[string]exploreTeamSlug{
	"kRQa8JOqKZ": {Slug: "angel-city"},
	"315VnJ759x": {Slug: "bay-fc"},
	"4wM4Ezg5jB": {Slug: "boston-breakers"},
	"odMX2OJqYL": {Slug: "boston-legacy"},
	"KPqjw8PQ6v": {Slug: "chicago-stars"},
	"2lqRn34qr0": {Slug: "denver-summit"},
	"kRQaWa15KZ": {Slug: "fc-kansas-city"},
	"4JMAk47qKg": {Slug: "houston-dash"},
	"4wM4rZdqjB": {Slug: "kansas-city-current"},
	"raMyrr25d2": {Slug: "gotham-fc"},
	"zeQZeazqKw": {Slug: "north-carolina-courage"},
	"XVqKeVKM01": {Slug: "orlando-pride"},
	"Pk5LeeNqOW": {Slug: "portland-thorns"},
	"eV5DR6YQKn": {Slug: "racing-louisville"},
	"7VqG1lYMvW": {Slug: "san-diego-wave"},
	"7vQ7BBzqD1": {Slug: "seattle-reign"},
	"eV5D2w9QKn": {Slug: "utah-royals"},
	"aDQ0lzvQEv": {Slug: "washington-spirit"},
	"xW5pwDBMg1": {Slug: "western-new-york-flash"},
}

// exploreTeamPaths maps the archive's teams to and from their slugs.
type exploreTeamPaths struct {
	slugs  map[string]string // team ID → canonical slug
	ids    map[string]string // canonical slug → team ID
	former map[string]string // former slug → team ID
}

// newExploreTeamPaths assigns a slug to every team in the archive.
func newExploreTeamPaths(archive []cache.HistoricalSeason) exploreTeamPaths {
	names := map[string]string{}
	newest := map[string]string{}
	for _, season := range archive {
		// A team missing from the season's team list is named by its ID, as
		// Explore names it.
		for _, game := range season.Data.Games {
			for _, id := range []string{game.HomeTeamID, game.AwayTeamID} {
				if _, named := names[id]; !named && id != "" {
					names[id] = id
				}
			}
		}
		for _, team := range season.Data.Teams {
			if season.Entry.Season >= newest[team.ID] {
				names[team.ID], newest[team.ID] = displayName(team), season.Entry.Season
			}
		}
	}
	paths := exploreTeamPaths{slugs: map[string]string{}, ids: map[string]string{}, former: map[string]string{}}
	for id, slug := range exploreTeamSlugs {
		paths.slugs[id], paths.ids[slug.Slug] = slug.Slug, id
		for _, former := range slug.Former {
			paths.former[former] = id
		}
	}
	// Sorted, so colliding derived slugs number the same way on every request.
	for _, id := range slices.Sorted(maps.Keys(names)) {
		if _, fixed := paths.slugs[id]; fixed {
			continue
		}
		base := deriveExploreTeamSlug(names[id])
		slug := base
		for n := 2; paths.taken(slug); n++ {
			slug = fmt.Sprintf("%s-%d", base, n)
		}
		paths.slugs[id], paths.ids[slug] = slug, id
	}
	return paths
}

func (p exploreTeamPaths) taken(slug string) bool {
	_, current := p.ids[slug]
	_, former := p.former[slug]
	return current || former
}

// deriveExploreTeamSlug turns a team name into a slug: lowercase ASCII
// letters and digits joined by hyphens, without a trailing "FC".
func deriveExploreTeamSlug(name string) string {
	var words []string
	for word := range strings.FieldsFuncSeq(strings.ToLower(name), func(r rune) bool {
		return (r < 'a' || r > 'z') && (r < '0' || r > '9')
	}) {
		words = append(words, word)
	}
	if len(words) > 1 && words[len(words)-1] == "fc" {
		words = words[:len(words)-1]
	}
	if len(words) == 0 {
		return "team"
	}
	return strings.Join(words, "-")
}

// slug is a team's canonical slug.
func (p exploreTeamPaths) slug(id string) (string, bool) {
	slug, ok := p.slugs[id]
	return slug, ok
}

// resolve finds the team a path segment names. current is false for a former
// slug, which redirects.
func (p exploreTeamPaths) resolve(segment string) (id string, current, ok bool) {
	if id, ok := p.ids[segment]; ok {
		return id, true, true
	}
	if id, ok := p.former[segment]; ok {
		return id, false, true
	}
	return "", false, false
}

// exploreSelectionPath is a selection's page, from the site root: the view's
// path, then a team view's team and Head to head's opponent by slug while
// each has one, then a SeasonSegment view's season. A team without a slug
// (a page that hasn't loaded the archive) ends the path there.
func exploreSelectionPath(selection exploreSelection, paths exploreTeamPaths) string {
	view, _ := exploreViewFor(selection.View)
	var target strings.Builder
	target.WriteString(exploreViewPath(view))
	named := 0
	for _, id := range []string{selection.Team, selection.Opponent}[:view.TeamSegments] {
		slug, ok := paths.slug(id)
		if id == "" || !ok {
			break
		}
		target.WriteString("/" + url.PathEscape(slug))
		named++
	}
	if view.SeasonSegment && selection.Season != "" && named == view.TeamSegments {
		target.WriteString("/" + selection.Season)
	}
	return target.String()
}

// exploreTeamPages lists the team and season pages search engines should
// find: each team view's page for every team in an official team-comparison
// season, Head to head for every pair that has met, in both orders, Compare
// teams for every such season but the newest (bare /explore), and Match by
// match for every team in each of those seasons.
func exploreTeamPages(archive []cache.HistoricalSeason) ([]string, error) {
	summaries, err := history.SummarizeScoringBasis(archive, history.AllShots)
	if err != nil {
		return nil, err
	}
	paths := newExploreTeamPaths(archive)
	var teams []string
	var seasons []history.SeasonScoring
	for _, season := range summaries {
		if !season.TeamComparisonEligible() {
			continue
		}
		seasons = append(seasons, season)
		for _, team := range season.Teams {
			if !slices.Contains(teams, team.TeamID) {
				teams = append(teams, team.TeamID)
			}
		}
	}
	bySlug := func(a, b string) int { return strings.Compare(paths.slugs[a], paths.slugs[b]) }
	slices.SortFunc(teams, bySlug)
	// The newest eligible season is each season view's default, at its
	// seasonless path.
	if len(seasons) > 0 {
		seasons = seasons[:len(seasons)-1]
	}
	var pages []string
	for _, group := range exploreViewGroups {
		for _, view := range group.Views {
			if view.SeasonSegment && view.TeamSegments == 0 {
				for _, season := range seasons {
					pages = append(pages, exploreSelectionPath(exploreSelection{View: view.Key, Season: season.Season}, paths))
				}
			}
			for _, team := range teams {
				switch view.TeamSegments {
				case 1:
					pages = append(pages, exploreSelectionPath(exploreSelection{View: view.Key, Team: team}, paths))
				case 2:
					for _, opponent := range history.HeadToHeadOpponentCounts(summaries, archive, team) {
						pages = append(pages, exploreSelectionPath(exploreSelection{View: view.Key, Team: team, Opponent: opponent.ID}, paths))
					}
				}
			}
			if view.SeasonSegment && view.TeamSegments > 0 {
				for _, season := range seasons {
					played := make([]string, 0, len(season.Teams))
					for _, team := range season.Teams {
						played = append(played, team.TeamID)
					}
					slices.SortFunc(played, bySlug)
					for _, team := range played {
						pages = append(pages, exploreSelectionPath(exploreSelection{View: view.Key, Team: team, Season: season.Season}, paths))
					}
				}
			}
		}
	}
	return pages, nil
}
