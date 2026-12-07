// Package competition owns immutable season-format configuration.
package competition

import (
	"fmt"
	"strconv"
	"strings"
)

type AchievementID string

const (
	AchievementShield      AchievementID = "shield"
	AchievementPlayoffBye  AchievementID = "playoff_bye"
	AchievementHomePlayoff AchievementID = "home_playoff"
	AchievementPlayoffs    AchievementID = "playoffs"
)

// Phrase names the outcome inside a sentence, such as "clinched a playoff
// spot". An unknown outcome falls back to its ID.
func (id AchievementID) Phrase() string {
	switch id {
	case AchievementShield:
		return "the Shield"
	case AchievementPlayoffBye:
		return "a playoff bye"
	case AchievementHomePlayoff:
		return "a home playoff game"
	case AchievementPlayoffs:
		return "a playoff spot"
	}
	return "the " + strings.ToLower(string(id))
}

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

// historicalRegularSeason is one finished regular season's verified format:
// its published schedule size and the place threshold for each season outcome
// (the Shield, a playoff bye, a home playoff game and the playoffs). The
// neutral, predetermined Championship site never counts toward the home
// playoff game. Sources are in docs/competitions-guide.md.
type historicalRegularSeason struct {
	season              string
	teams, gamesPerTeam int
	achievements        []Achievement
}

var (
	// Top four qualify; the top two seeds host the semifinals.
	fourTeamPlayoffs = []Achievement{shieldOutcome(), homePlayoffOutcome(2), playoffsOutcome(4)}
	// Top six qualify; the top two seeds skip the quarterfinals and host the
	// semifinals, and seeds three and four host the quarterfinals.
	sixTeamPlayoffs = []Achievement{shieldOutcome(), playoffByeOutcome(2), homePlayoffOutcome(4), playoffsOutcome(6)}
	// Top eight qualify; the top four seeds host the quarterfinals.
	eightTeamPlayoffs = []Achievement{shieldOutcome(), homePlayoffOutcome(4), playoffsOutcome(8)}
)

// historicalRegularSeasons lists every finished regular season the catalog
// serves, in order. Adding a season is one entry here.
var historicalRegularSeasons = []historicalRegularSeason{
	{"2016", 10, 20, fourTeamPlayoffs},
	{"2017", 10, 24, fourTeamPlayoffs},
	{"2018", 9, 24, fourTeamPlayoffs},
	{"2019", 9, 24, fourTeamPlayoffs},
	{"2021", 10, 24, sixTeamPlayoffs},
	{"2022", 12, 22, sixTeamPlayoffs},
	{"2023", 12, 22, sixTeamPlayoffs},
	{"2024", 14, 26, eightTeamPlayoffs},
	{"2025", 14, 26, eightTeamPlayoffs},
}

func (h historicalRegularSeason) inventory() *InventoryExpectation {
	return &InventoryExpectation{Teams: h.teams, GamesPerTeam: h.gamesPerTeam, Games: h.teams * h.gamesPerTeam / 2}
}

func (h historicalRegularSeason) rules() *Rules {
	return &Rules{Season: h.season, Stage: "Regular Season", Version: h.season + "-regular-v1", ExpectedTeams: h.teams, GamesPerTeam: h.gamesPerTeam,
		Achievements: append([]Achievement(nil), h.achievements...)}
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

// Places is the place threshold for an outcome, or 0 when the rules have none.
func (r *Rules) Places(id AchievementID) int {
	if achievement, found := r.Achievement(id); found {
		return achievement.TopK
	}
	return 0
}

// PlayoffPlaces is the playoffs place threshold, or 0 without one.
func (r *Rules) PlayoffPlaces() int { return r.Places(AchievementPlayoffs) }

// Achievement returns the rules' outcome with id.
func (r *Rules) Achievement(id AchievementID) (Achievement, bool) {
	if r == nil {
		return Achievement{}, false
	}
	for _, achievement := range r.Achievements {
		if achievement.ID == id {
			return achievement, true
		}
	}
	return Achievement{}, false
}
