package simulation

import "encoding/json"

// Postseason is certified final seeding plus source-backed bracket progress.
// A nonempty Unavailable withholds all championship odds, preserving the table.
// Eliminated then lists qualifiers whose recorded playoff losses still prove a
// zero chance. Missing slots are unpublished matches, never completed results.
type Postseason struct {
	Seeds            map[int]string
	Slots            map[string]PostseasonMatch
	Scenarios        map[string]PostseasonMatch
	Unavailable      string
	Eliminated       []string
	EliminatedRounds map[string]string
	SourceIdentity   string
}

// PostseasonMatch records an identified source match. Winner is empty only
// for a validated, unplayed fixture. Kickoffs do not adjust playoff strengths.
// Hosted reports that Home plays the designated-site final at its own
// stadium, so that final gets the venue effect instead of being neutral.
type PostseasonMatch struct {
	Home, Away, Winner string
	Hosted             bool `json:",omitempty"`
}

// Material is a canonical representation for cache identity and random seeds.
// Visitor-chosen scenario winners are excluded so every playoff scenario plays
// the same random brackets as the baseline, matching regular-season fixed
// results.
func (p *Postseason) Material() []byte {
	if p == nil {
		return nil
	}
	baseline := *p
	baseline.Scenarios = nil
	value, _ := json.Marshal(&baseline) // String-keyed maps and strings cannot fail.
	return value
}
