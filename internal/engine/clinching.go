package engine

import "context"

// Result is how a match ended.
type Result string

const (
	HomeWin Result = "home_win"
	Draw    Result = "draw"
	AwayWin Result = "away_win"
)

// Match is one match of a season. Teams are numbered from 0.
type Match struct {
	Home int `json:"home"`
	Away int `json:"away"`
	// Result is empty for a match still to play.
	Result Result `json:"result,omitempty"`
}

// Request asks about one team.
type Request struct {
	Teams int `json:"teams"`
	// Matches is every match of the season, in kickoff order.
	Matches []Match `json:"matches"`
	Team    int     `json:"team"`
	// Places has the place threshold of each season outcome to answer for.
	Places []int `json:"places"`
	// Eliminations has the ones to find elimination scenarios for too.
	Eliminations []int `json:"eliminations,omitempty"`
	// Matchday has the positions in Matches of the next matchday's unplayed
	// matches. Scenarios list results in this order.
	Matchday []int `json:"matchday,omitempty"`
}

// Work is how much a call did.
type Work struct {
	// Steps is what the engine limits, for each season outcome.
	Steps uint64 `json:"steps"`
	// Questions were asked about groups of rivals; Remembered counts the
	// subsidiary ones that an earlier answer settled.
	Questions  uint64 `json:"questions"`
	Remembered uint64 `json:"remembered"`
	// Visited counts sets of matchday results, partly or fully decided, and
	// VisitedComplete the fully decided ones.
	Visited         uint64 `json:"visited"`
	VisitedComplete uint64 `json:"visited_complete"`
}

// Standing says whether a team has clinched.
type Standing string

const (
	Clinched Standing = "clinched"
	// NotClinched means enough rivals can still finish on more points.
	NotClinched Standing = "not_clinched"
	// LeftToTiebreak means enough rivals can finish level, but not all ahead.
	LeftToTiebreak Standing = "tiebreak"
)

// Status is a team's position for each place threshold asked about, in order.
type Status struct {
	Outcomes []StatusOutcome `json:"outcomes"`
	Work     Work            `json:"work"`
}

type StatusOutcome struct {
	Places int      `json:"places"`
	Status Standing `json:"status"`
	// If the team loses every remaining match, Ahead rivals are already sure to
	// have more points and WithinReach could each reach as many.
	Ahead       int `json:"ahead"`
	WithinReach int `json:"within_reach"`
	// WithoutHelp is set only for a team that has not clinched.
	WithoutHelp *WithoutHelp `json:"without_help"`
}

// WithoutHelp says what winning its own next matches does for a team, whatever
// else happens.
type WithoutHelp struct {
	Kind WithoutHelpKind `json:"kind"`
	// Wins is how many of them clinch, when Kind is WinsClinch.
	Wins int `json:"wins"`
}

type WithoutHelpKind string

const (
	WinsClinch WithoutHelpKind = "wins"
	// WinsNotEnough means that even winning all of them doesn't clinch.
	WinsNotEnough WithoutHelpKind = "impossible"
	// WinsTiebreak means that winning all of them leaves it to a tiebreak.
	WinsTiebreak WithoutHelpKind = "tiebreak"
)

// Matchday is what a matchday can settle for a team, for each place threshold
// asked about, in order.
type Matchday struct {
	Outcomes []MatchdayOutcome `json:"outcomes"`
	Work     Work              `json:"work"`
}

type MatchdayOutcome struct {
	Places int `json:"places"`
	// Already says what was settled before the matchday; the rest is then
	// empty. Elimination is reported only where the request asked for it.
	AlreadyClinched   bool `json:"already_clinched"`
	AlreadyEliminated bool `json:"already_eliminated"`
	// Clinches and Eliminates have every widest scenario: none can allow one
	// more result and still settle the outcome.
	Clinches   []Scenario `json:"clinches"`
	Eliminates []Scenario `json:"eliminates"`
	// ClinchingResults counts the combinations of results that clinch, and
	// TiebreakResults those that leave it to a tiebreak.
	ClinchingResults uint64 `json:"clinching_results"`
	TiebreakResults  uint64 `json:"tiebreak_results"`
	// Stopped means the step limit came first, so only Already is known.
	Stopped bool `json:"stopped"`
}

// Scenario has the results it allows in each matchday match.
type Scenario []Allowed

// Allowed is a set of results: AllowsHomeWin, AllowsDraw and AllowsAwayWin.
type Allowed int

const (
	AllowsHomeWin Allowed = 1 << iota
	AllowsDraw
	AllowsAwayWin
	AllowsAny = AllowsHomeWin | AllowsDraw | AllowsAwayWin
)

// ClinchingStatus answers whether a team has clinched, and how many wins of its
// own would do it whatever else happens.
func ClinchingStatus(ctx context.Context, request Request) (Status, error) {
	return call[Status](ctx, "clinching_status", request)
}

// ClinchingMatchday answers what the next matchday can settle for a team.
func ClinchingMatchday(ctx context.Context, request Request) (Matchday, error) {
	return call[Matchday](ctx, "clinching_matchday", request)
}
