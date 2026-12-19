package app

import (
	"fmt"
	"net/http"
	"slices"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/clinching"
	"github.com/jrduncans/nwsl-season/internal/competition"
	"github.com/jrduncans/nwsl-season/internal/forecast"
	"github.com/jrduncans/nwsl-season/internal/forecaststate"
	"github.com/jrduncans/nwsl-season/internal/simulation"
)

// clinchingModes switches between this matchday's scenarios and how a team can
// finish. teamPath is the team whose finishes it opens.
func clinchingModes(selected, matchdayPath, teamPath string) *exploreSegmentGroup {
	return &exploreSegmentGroup{Legend: "Scenarios", Name: "view", Subject: true, Unlabeled: true, Options: exploreSegments(selected,
		exploreSegment{Value: clinchingViewNextMatchday, Label: "This matchday", Path: matchdayPath},
		exploreSegment{Value: clinchingViewTeam, Label: "Team finishes", Path: teamPath})}
}

// clinchingTeamOutlook renders a team's page before its full scenarios exist:
// the chance of each season outcome, and how many wins clinch it.
func (a *application) clinchingTeamOutlook(w http.ResponseWriter, r *http.Request, slug string, view clinchingPage, rules competition.Rules, data cache.SeasonData, statuses map[string]cache.QualificationStatus, labels map[string]string, games map[string]cache.Game) {
	if scenarioAPIRequest(r) {
		// Assumed results need the full scenarios.
		a.notFound(w, r)
		return
	}
	id, team, ok := a.openClinchingTeam(w, r, slug, &view, data)
	if !ok {
		return
	}
	team.Eliminated = len(view.Contenders) > 0 && !slices.ContainsFunc(view.Contenders, func(o clinchingTeamOption) bool { return o.Team.ID == id })
	positions := []float64{}
	if a.forecasts != nil {
		// Forecast Lab's own baseline, so the two pages agree.
		state := forecaststate.State{ModelID: forecast.Default().Model.Info().ID, Fixed: map[string]simulation.Outcome{}}
		results, err := a.forecasts.results(withForecastTrigger(r.Context(), "http"), a.forecastTasks(data, state, playoffPlaces(rules), nil))
		if err != nil {
			markDegraded(r.Context())
		} else {
			team.Model = results[0].Model.Name
			for _, row := range results[0].Teams {
				if row.Team.ID == id {
					positions = row.PositionProbability
				}
			}
		}
	}
	for _, achievement := range rules.Achievements {
		line := clinchingLineView{Title: clinchingLineTitle(achievement.ID), Phrase: achievement.ID.Phrase()}
		status := statuses[id+"\x00"+string(achievement.ID)]
		taken := 0
		for _, other := range statuses {
			if other.Achievement == achievement.ID && other.Status == clinching.Clinched {
				taken++
			}
		}
		switch {
		case status.Status == clinching.Clinched:
			line.Clinched, line.Settled = true, clinchedSentence(team.Team.Name, achievement.ID)
		case taken >= achievement.TopK:
			line.Settled = impossibleSentence(team.Team.Name, achievement.ID)
		default:
			if len(positions) >= achievement.TopK {
				chance := 0.0
				for _, share := range positions[:achievement.TopK] {
					chance += share
				}
				line.Chance = chanceText(&chance)
			}
			switch wins := len(status.NoHelp.FixtureIDs); {
			case status.NoHelp.State == clinching.NoHelpGuaranteed && wins > 0:
				line.Wins = &clinchingRowView{NoHelpFixtureCount: wins, NoHelpFixtureParts: rivalFixtureParts(status.NoHelp.FixtureIDs, id, labels, games)}
			case status.NoHelp.State == clinching.NoHelpImpossible:
				line.Settled = "Can’t clinch by winning alone."
			default:
				line.Settled = "The wins needed aren’t available right now."
			}
		}
		team.Lines = append(team.Lines, line)
	}
	a.render(w, r, "clinchingTeamOutlook", &view)
}

// clinchingLineTitle names a season outcome as a heading.
func clinchingLineTitle(id competition.AchievementID) string {
	switch id {
	case competition.AchievementShield:
		return "Shield"
	case competition.AchievementPlayoffBye:
		return "Playoff bye"
	case competition.AchievementHomePlayoff:
		return "Home playoff game"
	case competition.AchievementPlayoffs:
		return "Playoffs"
	}
	return capitalize(string(id))
}

func clinchedSentence(name string, id competition.AchievementID) string {
	return fmt.Sprintf("%s has clinched %s.", name, id.Phrase())
}

func impossibleSentence(name string, id competition.AchievementID) string {
	verb := "get"
	switch id {
	case competition.AchievementPlayoffs:
		verb = "make"
	case competition.AchievementShield:
		verb = "win"
	}
	return fmt.Sprintf("%s can’t %s %s.", name, verb, eliminationAchievementPhrase(id))
}

// chanceText is a chance for something the exact answer says is possible but
// not certain, empty without a forecast.
func chanceText(chance *float64) string {
	if chance == nil {
		return ""
	}
	return likelihoodText(max(*chance, 1e-9), false)
}
