package clinching

import (
	"context"
	"fmt"

	"github.com/jrduncans/nwsl-season/internal/competition"
	"github.com/jrduncans/nwsl-season/internal/engine"
	"github.com/jrduncans/nwsl-season/internal/fixtures"
	"github.com/jrduncans/nwsl-season/internal/standings"
)

// Season is a checked season, with its teams and matches numbered for the
// engine.
type Season struct {
	teams    []standings.Team
	games    []standings.Game // in the order of matches
	matches  []engine.Match
	teamAt   map[string]int
	matchAt  map[string]int
	finished bool
}

// NewSeason checks a season. order has the IDs of its unplayed matches, in
// kickoff order.
func NewSeason(teams []standings.Team, games []standings.Game, order []string) (*Season, error) {
	s := &Season{teams: teams, teamAt: map[string]int{}, matchAt: map[string]int{}, finished: len(order) == 0}
	for i, team := range teams {
		if _, repeated := s.teamAt[team.ID]; repeated || team.ID == "" {
			return nil, fmt.Errorf("duplicate or empty team ID %q", team.ID)
		}
		s.teamAt[team.ID] = i
	}
	unplayed := map[string]standings.Game{}
	for _, game := range games {
		switch game.Status {
		case standings.CompletedStatus:
			if game.HomeScore == nil || game.AwayScore == nil {
				return nil, fmt.Errorf("completed match %q lacks a score", game.ID)
			}
			result := engine.Draw
			if *game.HomeScore > *game.AwayScore {
				result = engine.HomeWin
			} else if *game.HomeScore < *game.AwayScore {
				result = engine.AwayWin
			}
			if err := s.add(game, result); err != nil {
				return nil, err
			}
		case fixtures.PreMatchStatus:
			if game.HomeScore != nil || game.AwayScore != nil {
				return nil, fmt.Errorf("unplayed match %q has a score", game.ID)
			}
			if _, repeated := unplayed[game.ID]; repeated {
				return nil, fmt.Errorf("duplicate match ID %q", game.ID)
			}
			unplayed[game.ID] = game
		default:
			return nil, fmt.Errorf("match %q has unsafe status %q", game.ID, game.Status)
		}
	}
	if len(order) != len(unplayed) {
		return nil, fmt.Errorf("kickoff order has %d matches; %d are unplayed", len(order), len(unplayed))
	}
	for _, id := range order {
		game, ok := unplayed[id]
		if !ok {
			return nil, fmt.Errorf("kickoff order has match %q, which is not unplayed", id)
		}
		if err := s.add(game, ""); err != nil {
			return nil, err
		}
	}
	return s, nil
}

func (s *Season) add(game standings.Game, result engine.Result) error {
	home, homeOK := s.teamAt[game.HomeTeamID]
	away, awayOK := s.teamAt[game.AwayTeamID]
	if !homeOK || !awayOK || home == away {
		return fmt.Errorf("match %q has unknown teams", game.ID)
	}
	if _, repeated := s.matchAt[game.ID]; repeated || game.ID == "" {
		return fmt.Errorf("duplicate or empty match ID %q", game.ID)
	}
	s.matchAt[game.ID] = len(s.matches)
	s.matches = append(s.matches, engine.Match{Home: home, Away: away, Result: result})
	s.games = append(s.games, game)
	return nil
}

// TeamIDs returns the season's teams in the order NewSeason had them.
func (s *Season) TeamIDs() []string {
	ids := make([]string, len(s.teams))
	for i, team := range s.teams {
		ids[i] = team.ID
	}
	return ids
}

// Request returns a request to the engine about one team, for these season
// outcomes in order.
func (s *Season) Request(teamID string, achievements []competition.Achievement) (engine.Request, error) {
	team, ok := s.teamAt[teamID]
	if !ok {
		return engine.Request{}, fmt.Errorf("team %q not found", teamID)
	}
	places := make([]int, len(achievements))
	for i, achievement := range achievements {
		if achievement.ID == "" {
			return engine.Request{}, fmt.Errorf("season outcome ID is required")
		}
		places[i] = achievement.TopK
	}
	return engine.Request{Teams: len(s.teams), Matches: s.matches, Team: team, Places: places}, nil
}

// Positions returns where the engine's matches have these match IDs.
func (s *Season) Positions(ids []string) ([]int, error) {
	out := make([]int, len(ids))
	for i, id := range ids {
		at, ok := s.matchAt[id]
		if !ok {
			return nil, fmt.Errorf("match %q not found", id)
		}
		out[i] = at
	}
	return out, nil
}

// Statuses says whether a team has clinched each season outcome and, where it
// hasn't, what winning its own matches would do. While matches remain the
// answer rests on points alone, so a place that could come down to a tiebreak
// stays unresolved; a finished season uses the official table.
func (s *Season) Statuses(ctx context.Context, teamID string, achievements []competition.Achievement) ([]AchievementResult, engine.Work, error) {
	request, err := s.Request(teamID, achievements)
	if err != nil {
		return nil, engine.Work{}, err
	}
	out := make([]AchievementResult, len(achievements))
	for i, achievement := range achievements {
		out[i] = AchievementResult{TeamID: teamID, Achievement: achievement.ID, TopK: achievement.TopK, NoHelp: NoHelpPath{State: NoHelpNotApplicable, FixtureIDs: []string{}}}
	}
	if s.finished {
		table := standings.Calculate(s.teams, s.games, standings.OfficialTotalRules())
		for i := range out {
			out[i] = finishCompleted(table, out[i])
			if out[i].Status == NotClinched {
				out[i].NoHelp = s.noHelp(teamID, engine.WithoutHelp{Kind: engine.WinsNotEnough})
			}
		}
		return out, engine.Work{}, nil
	}
	answer, err := engine.ClinchingStatus(ctx, request)
	if err != nil {
		return nil, engine.Work{}, err
	}
	if len(answer.Outcomes) != len(out) {
		return nil, engine.Work{}, fmt.Errorf("engine answered %d of %d season outcomes", len(answer.Outcomes), len(out))
	}
	for i, value := range answer.Outcomes {
		if out[i], err = settle(out[i], value); err != nil {
			return nil, engine.Work{}, err
		}
		if out[i].Status == NotClinched && value.WithoutHelp != nil {
			out[i].NoHelp = s.noHelp(teamID, *value.WithoutHelp)
		}
	}
	return out, answer.Work, nil
}

// settle records the engine's answer with the rival counts that back it.
func settle(result AchievementResult, value engine.StatusOutcome) (AchievementResult, error) {
	const atLeast, atMost = "lower_bound", "upper_bound"
	places := result.TopK
	evidence := func(method ProofMethod, ahead int, aheadKind string, level int, levelKind string) {
		result.Method = method
		result.StrictlyAhead, result.AtLeastLevel = CountEvidence{ahead, aheadKind}, CountEvidence{level, levelKind}
	}
	switch value.Status {
	case engine.NotClinched:
		result.Status = NotClinched
		if value.Ahead >= places {
			evidence(ProofCheapBound, value.Ahead, atLeast, value.Ahead, atLeast)
		} else {
			evidence(ProofPointsOptimization, places, atLeast, places, atLeast)
		}
	case engine.Clinched:
		result.Status = Clinched
		if value.WithinReach < places {
			evidence(ProofCheapBound, value.Ahead, atMost, value.WithinReach, atMost)
		} else {
			evidence(ProofPointsOptimization, places-1, atMost, places-1, atMost)
		}
	case engine.LeftToTiebreak:
		result.Status, result.Reason = Unresolved, reasonTiebreak
		evidence(ProofUnprovedScoreTiebreak, places-1, atMost, places, atLeast)
	default:
		return result, fmt.Errorf("engine answered with status %q", value.Status)
	}
	return result, nil
}

const reasonTiebreak = "a points-level completion requires an unproved score tiebreak"

// noHelp names the matches behind the engine's count of a team's own wins.
func (s *Season) noHelp(teamID string, value engine.WithoutHelp) NoHelpPath {
	switch value.Kind {
	case engine.WinsClinch:
		ids := make([]string, 0, value.Wins)
		for i, game := range s.games {
			if len(ids) < value.Wins && s.matches[i].Result == "" && (game.HomeTeamID == teamID || game.AwayTeamID == teamID) {
				ids = append(ids, game.ID)
			}
		}
		return NoHelpPath{State: NoHelpGuaranteed, FixtureIDs: ids}
	case engine.WinsTiebreak:
		return NoHelpPath{State: NoHelpUnresolved, FixtureIDs: []string{}, Reason: reasonTiebreak}
	default:
		return NoHelpPath{State: NoHelpImpossible, FixtureIDs: []string{}, Reason: "even winning every remaining target fixture does not guarantee the achievement"}
	}
}

// finishCompleted reads a finished season's answer from the standings.
func finishCompleted(table []standings.TableRow, result AchievementResult) AchievementResult {
	targetIndex := -1
	var targetRow standings.TableRow
	for i, row := range table {
		if row.Team.ID == result.TeamID {
			targetIndex = i
			targetRow = row
			break
		}
	}
	if targetIndex < 0 {
		return result
	}

	if !targetRow.TieBreak.Undetermined {
		result.StrictlyAhead = CountEvidence{Value: targetIndex, Kind: "exact"}
		result.AtLeastLevel = CountEvidence{Value: targetIndex, Kind: "exact"}
		if targetIndex >= result.TopK {
			result.Status = NotClinched
		} else {
			result.Status = Clinched
		}
		result.Method = ProofAccessibleTiebreak
		return result
	}

	tied := make(map[string]bool, len(targetRow.TieBreak.TiedTeamIDs))
	for _, id := range targetRow.TieBreak.TiedTeamIDs {
		tied[id] = true
	}
	tied[result.TeamID] = true
	definitelyAhead := 0
	for i := 0; i < targetIndex; i++ {
		if !tied[table[i].Team.ID] {
			definitelyAhead++
		}
	}
	possiblyAhead := definitelyAhead + len(tied) - 1
	result.StrictlyAhead = CountEvidence{Value: definitelyAhead, Kind: "lower_bound"}
	result.AtLeastLevel = CountEvidence{Value: possiblyAhead, Kind: "upper_bound"}
	switch {
	case definitelyAhead >= result.TopK:
		result.Status = NotClinched
		result.Method = ProofAccessibleTiebreak
	case possiblyAhead < result.TopK:
		result.Status = Clinched
		result.Method = ProofAccessibleTiebreak
	default:
		result.Status = Unresolved
		result.Method = ProofMissingDisciplinary
		result.Reason = "least disciplinary points are unavailable"
	}
	return result
}
