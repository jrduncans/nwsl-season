package app

import (
	"cmp"
	"slices"
	"strings"

	"github.com/jrduncans/nwsl-season/internal/scenarios"
)

// clinchingEntryView is everything the front page says about one team: what it
// has clinched and what this matchday can settle.
type clinchingEntryView struct {
	Team teamNameView
	// Clinched is the team's highest clinched outcome, such as "Home playoff
	// game", which implies the lower ones.
	Clinched string
	// Decisions are the team's answers on decision day; on earlier matchdays
	// Clinching holds what the matchday alone can settle.
	Decisions   []clinchingLineView
	Clinching   []clinchingRowView
	Elimination []clinchingRowView
	// NoHelp is what winning its own matches clinches over the rest of the
	// season. It is the whole page until a matchday can settle something;
	// from then on it is on the team's page.
	NoHelp []clinchingRowView
}

// settles reports whether the matchday can settle anything for the team.
func (e clinchingEntryView) settles() bool {
	return len(e.Decisions)+len(e.Clinching)+len(e.Elimination) > 0
}

// setClinchingEntries lists, in table order, each team that has clinched
// something or that can clinch or be eliminated this matchday; the eliminated
// teams follow in one line. Before any team has or can, WinsOnly, it lists what
// each team clinches by winning. clinched has each team's highest clinched
// outcome by team ID.
func (p *clinchingPage) setClinchingEntries(clinched map[string]string, results []scenarios.Result) {
	rows := func(all []clinchingRowView, id string) []clinchingRowView {
		return slices.DeleteFunc(slices.Clone(all), func(row clinchingRowView) bool { return row.Team.ID != id })
	}
	p.Entries, p.EliminatedTeams, p.MatchdayNote = nil, nil, ""
	for _, standing := range p.Standings {
		id := standing.TeamID
		if p.Eliminated[id] {
			p.EliminatedTeams = append(p.EliminatedTeams, standing.Team)
			continue
		}
		entry := clinchingEntryView{Team: standing.Team, Clinched: clinched[id], Clinching: rows(p.Actionable, id), Elimination: rows(p.Elimination, id)}
		if i := slices.IndexFunc(p.DecisionDay, func(d clinchingDecisionView) bool { return d.Team.ID == id }); i >= 0 {
			entry.Decisions = p.DecisionDay[i].Lines
		}
		if p.WinsOnly {
			entry.NoHelp = rows(p.NoHelp, id)
			slices.SortFunc(entry.NoHelp, func(x, y clinchingRowView) int { return cmp.Compare(x.AchievementRank, y.AchievementRank) })
		}
		if !entry.settles() && entry.Clinched == "" && len(entry.NoHelp) == 0 {
			continue
		}
		p.Entries = append(p.Entries, entry)
	}
	// An unfinished search may have missed a way, so then the page doesn't
	// say that there is none.
	unfinished := slices.ContainsFunc(results, func(r scenarios.Result) bool { return r.BudgetLimited() && !r.CanClinch })
	if p.State == "" && !p.WinsOnly && !unfinished && !slices.ContainsFunc(p.Entries, clinchingEntryView.settles) {
		p.MatchdayNote = "No team can clinch or be eliminated this matchday."
	}
}

// clinchingTeamPicker lists the contenders by name. current is the team whose
// page this is, listed even once it is eliminated.
func clinchingTeamPicker(contenders []clinchingTeamOption, current clinchingTeamOption) []clinchingTeamOption {
	teams := slices.Clone(contenders)
	if !slices.ContainsFunc(teams, func(o clinchingTeamOption) bool { return o.Team.ID == current.Team.ID }) {
		teams = append(teams, current)
	}
	for i := range teams {
		teams[i].Selected = teams[i].Team.ID == current.Team.ID
	}
	slices.SortFunc(teams, func(x, y clinchingTeamOption) int { return strings.Compare(x.Team.Name, y.Team.Name) })
	return teams
}
