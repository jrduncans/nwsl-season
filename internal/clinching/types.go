// Package clinching says which season outcomes a team has settled, asking the
// season engine while matches remain.
package clinching

import (
	"github.com/jrduncans/nwsl-season/internal/competition"
)

type Outcome string

const (
	HomeWin Outcome = "home_win"
	Draw    Outcome = "draw"
	AwayWin Outcome = "away_win"
)

type Status string

const (
	Clinched    Status = "clinched"
	NotClinched Status = "not_clinched"
	Unresolved  Status = "unresolved"
)

type ProofMethod string

const (
	ProofCheapBound            ProofMethod = "cheap_bound"
	ProofPointsOptimization    ProofMethod = "points_optimization"
	ProofAccessibleTiebreak    ProofMethod = "accessible_tiebreak"
	ProofMissingDisciplinary   ProofMethod = "missing_disciplinary_rule"
	ProofUnprovedScoreTiebreak ProofMethod = "unproved_score_tiebreak"
	ProofIncompleteSchedule    ProofMethod = "incomplete_schedule"
	// ProofComputeBudget is only in batches stored before the season engine,
	// when the calculation had a time limit.
	ProofComputeBudget ProofMethod = "compute_budget"
)

type CountEvidence struct {
	Value int    `json:"value"`
	Kind  string `json:"kind"`
}
type NoHelpState string

const (
	NoHelpNotApplicable NoHelpState = "not_applicable"
	NoHelpGuaranteed    NoHelpState = "guaranteed"
	NoHelpImpossible    NoHelpState = "impossible"
	NoHelpUnresolved    NoHelpState = "unresolved"
)

type NoHelpPath struct {
	State      NoHelpState `json:"state"`
	FixtureIDs []string    `json:"fixture_ids"`
	Reason     string      `json:"reason"`
}
type AchievementResult struct {
	TeamID        string
	Achievement   competition.AchievementID
	TopK          int
	Status        Status
	Method        ProofMethod
	Reason        string
	StrictlyAhead CountEvidence
	AtLeastLevel  CountEvidence
	NoHelp        NoHelpPath
}

func validStatus(s Status) bool { return s == Clinched || s == NotClinched || s == Unresolved }
func validMethod(m ProofMethod) bool {
	switch m {
	case ProofCheapBound, ProofPointsOptimization, ProofAccessibleTiebreak, ProofMissingDisciplinary, ProofUnprovedScoreTiebreak, ProofIncompleteSchedule:
		return true
	}
	return false
}
func validEvidence(e CountEvidence) bool {
	return e.Value >= 0 && (e.Kind == "exact" || e.Kind == "lower_bound" || e.Kind == "upper_bound")
}

func ValidStatus(s Status) bool          { return validStatus(s) }
func ValidMethod(m ProofMethod) bool     { return validMethod(m) }
func ValidEvidence(e CountEvidence) bool { return validEvidence(e) }
