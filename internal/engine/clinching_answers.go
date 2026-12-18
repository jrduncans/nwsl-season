package engine

import "context"

// AnswerMatch is one match of a season for ClinchingAnswers. Teams are
// numbered from 0 in team-ID order.
type AnswerMatch struct {
	Home    int     `json:"home"`
	Away    int     `json:"away"`
	Score   *[2]int `json:"score,omitempty"`
	Assumed Result  `json:"assumed,omitempty"`
}

// ScoreRecord bounds the scorelines an answer plans for.
type ScoreRecord struct {
	Margin int `json:"margin,omitempty"`
	Goals  int `json:"goals,omitempty"`
}

// FinishShare is the share of simulated seasons in which the target finished
// in Place (zero outside the playoffs) against Opponent with Own as its results
// in its un-assumed remaining matches, in the request's match order.
type FinishShare struct {
	Place    int      `json:"place"`
	Opponent *int     `json:"opponent,omitempty"`
	Own      []Result `json:"own,omitempty"`
	Share    float64  `json:"share"`
}

// AnswersRequest asks what one team needs from the rest of the season.
type AnswersRequest struct {
	Teams        int            `json:"teams"`
	Matches      []AnswerMatch  `json:"matches"`
	Team         int            `json:"team"`
	Achievements []int          `json:"achievements,omitempty"`
	Places       int            `json:"places,omitempty"`
	Record       ScoreRecord    `json:"record,omitzero"`
	Complete     bool           `json:"complete,omitempty"`
	Finishes     *[]FinishShare `json:"finishes,omitempty"`
}

// Answers is everything a team's clinching page says about its results.
type Answers struct {
	Team     int            `json:"team"`
	Games    []int          `json:"games"`
	Lines    []LineAnswer   `json:"lines"`
	Finishes []FinishAnswer `json:"finishes"`
}

type LineAnswer struct {
	TopK   int         `json:"top_k"`
	State  string      `json:"state"`
	Chance *float64    `json:"chance"`
	Rows   []AnswerRow `json:"rows"`
	Misses []AnswerRow `json:"misses"`
}

type FinishAnswer struct {
	Place     int             `json:"place"`
	Chance    *float64        `json:"chance"`
	Opponents []OpponentShare `json:"opponents"`
	Rows      []AnswerRow     `json:"rows"`
	Rare      []AnswerRow     `json:"rare"`
}

type OpponentShare struct {
	Team  int     `json:"team"`
	Share float64 `json:"share"`
}

type AnswerRow struct {
	Own    [][]Result `json:"own"`
	Chance *float64   `json:"chance"`
	Answer Answer     `json:"answer"`
}

type Answer struct {
	Kind    string            `json:"kind"`
	Need    int               `json:"need"`
	Rivals  []RivalLimit      `json:"rivals"`
	Matter  int               `json:"matter"`
	Assumed []AssumedTiebreak `json:"assumed"`
}

type RivalLimit struct {
	Rival    int       `json:"rival"`
	Games    []int     `json:"games"`
	Ahead    bool      `json:"ahead"`
	Points   int       `json:"points"`
	Tiebreak *Tiebreak `json:"tiebreak"`
}

type AssumedTiebreak struct {
	Rival     int      `json:"rival"`
	Games     []int    `json:"games"`
	Points    int      `json:"points"`
	TeamAhead bool     `json:"team_ahead"`
	Past      bool     `json:"past"`
	Tiebreak  Tiebreak `json:"tiebreak"`
}

type SingleMatch struct {
	Shared bool `json:"shared"`
	Own    int  `json:"own"`
	Rival  int  `json:"rival"`
}

type Tiebreak struct {
	Gain                int          `json:"gain"`
	TeamGoalDifference  int          `json:"team_goal_difference"`
	RivalGoalDifference int          `json:"rival_goal_difference"`
	TeamGoals           int          `json:"team_goals"`
	RivalGoals          int          `json:"rival_goals"`
	Rule                string       `json:"rule"`
	Undecided           bool         `json:"undecided"`
	HeadToHead          int          `json:"head_to_head"`
	GoalsOnly           bool         `json:"goals_only"`
	FewestGoals         int          `json:"fewest_goals"`
	Single              *SingleMatch `json:"single"`
}

// ClinchingAnswers works out what one team needs for each season outcome and
// exact finish, exact over every combination of remaining results.
func ClinchingAnswers(ctx context.Context, request AnswersRequest) (Answers, error) {
	return call[Answers](ctx, "clinching_answers", request)
}
