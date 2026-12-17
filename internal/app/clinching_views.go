package app

import (
	"fmt"
	"strings"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/clinching"
	"github.com/jrduncans/nwsl-season/internal/scenarios"
)

func joinConditions(v []string) string {
	if len(v) == 0 {
		return ""
	}
	if len(v) == 1 {
		return v[0]
	}
	if len(v) == 2 {
		return v[0] + " and " + v[1]
	}
	return strings.Join(v[:len(v)-1], ", ") + ", and " + v[len(v)-1]
}
func noHelpText(path clinching.NoHelpPath, team, achievement string) string {
	switch path.State {
	case clinching.NoHelpGuaranteed:
		wins := len(path.FixtureIDs)
		if wins == 0 {
			return ""
		}
		if wins == 1 {
			return fmt.Sprintf("%s can clinch %s with a win.", team, achievement)
		}
		return fmt.Sprintf("%s can clinch %s with %d wins.", team, achievement, wins)
	case clinching.NoHelpImpossible:
		return "Requires results elsewhere."
	case clinching.NoHelpUnresolved:
		return ""
	default:
		return ""
	}
}

func partsText(parts []scenarioRequirementPart) string {
	var out strings.Builder
	for i, p := range parts {
		if i > 0 && !p.NoSpaceBefore {
			out.WriteByte(' ')
		}
		if p.Team != nil {
			out.WriteString(p.Team.Code)
		} else {
			out.WriteString(p.Text)
		}
	}
	return out.String()
}

func teamPart(id string, teams map[string]string) scenarioRequirementPart {
	return scenarioRequirementPart{Team: &scenarioTeamToken{Code: teams[id], LogoURL: clubLogoURL(id)}}
}

func absInt(n int) int {
	if n < 0 {
		return -n
	}
	return n
}

// rivalFixtureParts keeps fixture identity from IDs, including repeated
// opponents. Punctuation follows the list "(vs A, at B)".
func rivalFixtureParts(ids []string, rival string, teams map[string]string, games map[string]cache.Game) []scenarioRequirementPart {
	parts := []scenarioRequirementPart{}
	for _, id := range fixtureIDsInKickoffOrder(ids, games) {
		game, ok := games[id]
		if !ok {
			continue
		}
		opponent, venue := "", ""
		switch rival {
		case game.HomeTeamID:
			opponent, venue = game.AwayTeamID, "vs"
		case game.AwayTeamID:
			opponent, venue = game.HomeTeamID, "at"
		default:
			continue
		}
		parts = append(parts, scenarioRequirementPart{Text: venue}, scenarioRequirementPart{Team: &scenarioTeamToken{Code: teams[opponent], LogoURL: clubLogoURL(opponent)}})
	}
	count := len(parts) / 2
	for i := range count {
		switch {
		case i == 0 && len(ids) > 1:
			parts[0].Text = "(" + parts[0].Text
		case i > 0:
			parts[i*2].Text = ", " + parts[i*2].Text
			parts[i*2].NoSpaceBefore = true
		}
	}
	if count > 0 && len(ids) > 1 {
		parts = append(parts, scenarioRequirementPart{Text: ")", NoSpaceBefore: true})
	}
	return parts
}

func pointsText(points int) string {
	if points == 1 {
		return "1 point"
	}
	return fmt.Sprintf("%d points", points)
}

func allMatches(n int) string {
	if n == 2 {
		return "both matches"
	}
	return fmt.Sprintf("all %d matches", n)
}

func conditionText(c scenarios.FixtureCondition, teams map[string]string, games map[string]cache.Game) string {
	g := games[c.GameID]
	home, away := teams[g.HomeTeamID], teams[g.AwayTeamID]
	os := map[clinching.Outcome]bool{}
	for _, o := range c.AllowedOutcomes {
		os[o] = true
	}
	if os[clinching.HomeWin] && os[clinching.Draw] && len(os) == 2 {
		return home + " wins or draws vs " + away
	}
	if os[clinching.Draw] && os[clinching.AwayWin] && len(os) == 2 {
		return away + " wins or draws at " + home
	}
	if os[clinching.HomeWin] && os[clinching.AwayWin] && len(os) == 2 {
		return home + " does not draw vs " + away
	}
	if os[clinching.HomeWin] {
		return home + " wins vs " + away
	}
	if os[clinching.AwayWin] {
		return away + " wins at " + home
	}
	return home + " draws vs " + away
}
