// Package competition owns immutable season-format configuration.
package competition

import (
	"fmt"
	"strconv"
)

type AchievementID string

const (
	AchievementShield      AchievementID = "shield"
	AchievementPlayoffBye  AchievementID = "playoff_bye"
	AchievementHomePlayoff AchievementID = "home_playoff"
	AchievementPlayoffs    AchievementID = "playoffs"
)

type Achievement struct {
	ID    AchievementID
	Label string
	TopK  int
}
type Rules struct {
	Season        string
	Stage         string
	Version       string
	ExpectedTeams int
	GamesPerTeam  int
	Achievements  []Achievement
}

// Each season outcome with its place threshold.
func shieldOutcome() Achievement { return Achievement{AchievementShield, "Shield", 1} }
func playoffByeOutcome(topK int) Achievement {
	return Achievement{AchievementPlayoffBye, "Playoff bye", topK}
}
func homePlayoffOutcome(topK int) Achievement {
	return Achievement{AchievementHomePlayoff, "Home playoff game", topK}
}
func playoffsOutcome(topK int) Achievement { return Achievement{AchievementPlayoffs, "Playoffs", topK} }

var regular2026 = Rules{Season: "2026", Stage: "Regular Season", Version: "2026-regular-v2", ExpectedTeams: 16, GamesPerTeam: 30,
	Achievements: []Achievement{shieldOutcome(), homePlayoffOutcome(4), playoffsOutcome(8)}}

// historicalRegularRules records each finished regular season's published
// format: the place threshold for each season outcome (the Shield, a playoff
// bye, a home playoff game and the playoffs). The neutral, predetermined
// Championship site never counts toward the home playoff game. Team and game counts come from the verified
// inventory. Sources are in docs/competitions-guide.md.
func historicalRegularRules(season string) *Rules {
	inventory := HistoricalRegularSeasonInventory(season)
	if inventory == nil {
		return nil
	}
	var achievements []Achievement
	switch season {
	case "2016", "2017", "2018", "2019":
		// Top four qualify; the top two seeds host the semifinals.
		achievements = []Achievement{shieldOutcome(), homePlayoffOutcome(2), playoffsOutcome(4)}
	case "2021", "2022", "2023":
		// Top six qualify; the top two seeds skip the quarterfinals and host
		// the semifinals, and seeds three and four host the quarterfinals.
		achievements = []Achievement{shieldOutcome(), playoffByeOutcome(2), homePlayoffOutcome(4), playoffsOutcome(6)}
	case "2024", "2025":
		// Top eight qualify; the top four seeds host the quarterfinals.
		achievements = []Achievement{shieldOutcome(), homePlayoffOutcome(4), playoffsOutcome(8)}
	default:
		return nil
	}
	return &Rules{Season: season, Stage: "Regular Season", Version: season + "-regular-v1", ExpectedTeams: inventory.Teams, GamesPerTeam: inventory.GamesPerTeam, Achievements: achievements}
}

func (r Rules) Validate() error {
	if r.Season == "" || r.Stage == "" || r.Version == "" || r.ExpectedTeams < 1 || r.GamesPerTeam < 1 {
		return fmt.Errorf("invalid competition rules")
	}
	seenID, seenK := map[AchievementID]bool{}, map[int]bool{}
	last := 0
	for _, a := range r.Achievements {
		if a.ID == "" || a.Label == "" || a.TopK < 1 || a.TopK > r.ExpectedTeams || seenID[a.ID] || seenK[a.TopK] || a.TopK <= last {
			return fmt.Errorf("invalid achievement %q", a.ID)
		}
		seenID[a.ID], seenK[a.TopK], last = true, true, a.TopK
	}
	if len(r.Achievements) == 0 {
		return fmt.Errorf("competition rules have no achievements")
	}
	return nil
}

func (r Rules) Copy() Rules { r.Achievements = append([]Achievement(nil), r.Achievements...); return r }
func ForSeason(season, stage string) (Rules, bool) {
	entry, ok := Lookup(season, stage)
	if ok && entry.Rules != nil {
		return entry.Rules.Copy(), true
	}
	return Rules{}, false
}

// ClinchingRules returns the rules for a stage that computes qualification and
// clinching scenarios. Finished seasons have verified rules but no clinching,
// so they return false.
func ClinchingRules(season, stage string) (Rules, bool) {
	entry, ok := Lookup(season, stage)
	if !ok || entry.Rules == nil || !entry.Supports(CapabilityQualification) || !entry.Supports(CapabilityScenarios) {
		return Rules{}, false
	}
	return entry.Rules.Copy(), true
}

// PreviousRegularSeasons returns the most recent NWSL regular seasons before
// season. The 2020 tournament year had no regular season and is skipped.
func PreviousRegularSeasons(season string, count int) ([]string, error) {
	year, err := strconv.Atoi(season)
	if err != nil || year < 2013 || count < 0 {
		return nil, fmt.Errorf("invalid regular season history request")
	}
	values := make([]string, 0, count)
	for candidate := year - 1; len(values) < count; candidate-- {
		if candidate < 2013 {
			return nil, fmt.Errorf("not enough prior regular seasons before %s", season)
		}
		if candidate == 2020 {
			continue
		}
		values = append(values, strconv.Itoa(candidate))
	}
	return values, nil
}

// PlayoffPlaces is the playoffs place threshold, or 0 without one.
func (r *Rules) PlayoffPlaces() int {
	if r == nil {
		return 0
	}
	for _, achievement := range r.Achievements {
		if achievement.ID == AchievementPlayoffs {
			return achievement.TopK
		}
	}
	return 0
}
