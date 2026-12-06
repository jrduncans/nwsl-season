package app

import (
	"regexp"
	"strings"

	"github.com/jrduncans/nwsl-season/internal/history"
)

// pointsBasisNote explains that official points and ASA xPoints keep penalties.
const pointsBasisNote = "Points include penalties; ASA publishes no non-penalty xPoints."

// basisPattern matches every label that changes with the basis in one pass, so
// replacement text is never rewritten again. The browser script uses the same
// alternatives.
var basisPattern = regexp.MustCompile(`\b(?:\d\+? goals?|Expected goals|expected goals|xGD|xG|Goal differential|Goal margin|Total goals|Goals)\b`)

func basisReplacement(match string) string {
	switch match {
	case "Expected goals":
		return "Non-penalty expected goals"
	case "expected goals":
		return "non-penalty expected goals"
	case "xGD":
		return "npxGD"
	case "xG":
		return "npxG"
	case "Goal margin":
		return "Non-penalty goal margin"
	case "Goal differential":
		return "Non-penalty goal differential"
	case "Total goals":
		return "Total non-penalty goals"
	case "Goals":
		return "Non-penalty goals"
	}
	// "4+ goals", "1 goal": a count of goals.
	count, word, _ := strings.Cut(match, " ")
	return count + " non-penalty " + word
}

// basisText rewrites a user-visible label for the scoring basis. It is applied
// once to source text and leaves the default basis unchanged. The browser
// script mirrors these rules.
func basisText(basis history.ScoringBasis, text string) string {
	if !basis.ExcludesPenalties() || strings.Contains(text, "npxG") || strings.Contains(text, "on-penalty") {
		return text
	}
	return basisPattern.ReplaceAllStringFunc(text, basisReplacement)
}
