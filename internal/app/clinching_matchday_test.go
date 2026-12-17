package app

import (
	"fmt"
	"math/rand/v2"
	"strings"
	"testing"

	"github.com/jrduncans/nwsl-season/internal/cache"
)

// A flat list must hold in exactly the results the original conditions allow.
func TestFlatRequirementsAreExact(t *testing.T) {
	t.Parallel()
	random := rand.New(rand.NewPCG(1, 2)) // #nosec G404 -- repeatable test data.
	games, ids := map[string]cache.Game{}, []string{}
	for i := range 5 {
		id := fmt.Sprintf("game-%d", i)
		ids = append(ids, id)
		games[id] = cache.Game{ASAID: id, HomeTeamID: "busy", AwayTeamID: id, KickoffUTC: fmt.Sprintf("2026-10-1%dT00:00:00Z", i)}
	}
	flat := 0
	for range 4000 {
		paths := make([][]scenarioRequirement, 1+random.IntN(4))
		for i := range paths {
			for _, id := range ids[:1+random.IntN(5)] {
				if random.IntN(2) == 0 {
					paths[i] = append(paths[i], scenarioRequirement{GameID: id, Mask: uint8(1 + random.IntN(6))}) // #nosec G115 -- at most 6.
				}
			}
			if random.IntN(5) == 0 {
				paths[i] = append(paths[i], scenarioRequirement{GameID: ids[0], SecondGameID: ids[1], TeamID: "busy", Points: 1 + random.IntN(4)})
			}
		}
		need, list, ok := flatRequirements(paths, fixturePaths(paths, games), games)
		if !ok {
			continue
		}
		flat++
		results := map[string]int{}
		var visit func(int)
		visit = func(i int) {
			if i < len(ids) {
				for outcome := range 3 {
					results[ids[i]] = outcome
					visit(i + 1)
				}
				return
			}
			allowed := false
			for _, path := range paths {
				all := true
				for _, r := range path {
					all = all && requirementMatches(r, results, games)
				}
				allowed = allowed || all
			}
			held := 0
			for _, r := range list {
				if requirementMatches(r, results, games) {
					held++
				}
			}
			if allowed != (held >= need) {
				t.Fatalf("%v: at least %d of %v is wrong for %v", paths, need, list, results)
			}
		}
		visit(0)
	}
	if flat < 1000 {
		t.Fatalf("only %d cases had one list", flat)
	}
}

func TestMatchdayWordsKeepEveryCondition(t *testing.T) {
	t.Parallel()
	games, labels := map[string]cache.Game{}, map[string]string{}
	for i, id := range []string{"a", "b", "c", "d", "e"} {
		home := strings.ToUpper(id)
		games[id] = cache.Game{ASAID: id, HomeTeamID: home, AwayTeamID: home + "x", KickoffUTC: fmt.Sprintf("2026-10-1%dT00:00:00Z", i)}
		labels[home], labels[home+"x"] = home, home+"x"
	}
	r := func(id string, mask uint8) scenarioRequirement { return scenarioRequirement{GameID: id, Mask: mask} }
	words := matchdayWords{labels: labels, games: games}
	var show func(string, []clinchingCondition) string
	show = func(label string, list []clinchingCondition) string {
		out := []string{}
		for _, c := range list {
			text := partsText(c.Parts)
			if len(c.Of) > 0 {
				text += " + " + show(c.Label, c.Of)
			}
			out = append(out, text)
		}
		return label + "[" + strings.Join(out, "; ") + "]"
	}
	for name, test := range map[string]struct {
		paths [][]scenarioRequirement
		want  string
	}{
		"overlapping any of": {[][]scenarioRequirement{{r("a", maskHomeWin)}, {r("a", maskDraw|maskAwayWin), r("b", maskHomeWin)}}, "any of[A wins vs Ax; B wins vs Bx]"},
		"two of three":       {[][]scenarioRequirement{{r("a", 1), r("b", 1)}, {r("a", 1), r("c", 1)}, {r("b", 1), r("c", 1)}}, "at least 2 of[A wins vs Ax; B wins vs Bx; C wins vs Cx]"},
		"one nested pair":    {[][]scenarioRequirement{{r("a", 1), r("b", 1)}, {r("a", 1), r("c", 1), r("d", 1)}}, "all of[A wins vs Ax;  + Any of[B wins vs Bx; C wins vs Cx and D wins vs Dx]]"},
		"counted inside": {[][]scenarioRequirement{{r("e", 1), r("a", 1), r("b", 1)}, {r("e", 1), r("a", 1), r("c", 1)}, {r("e", 1), r("b", 1), r("c", 1)}, {r("d", 1)}},
			"any of[E wins vs Ex + at least 2 of[A wins vs Ax; B wins vs Bx; C wins vs Cx]; D wins vs Dx]"},
	} {
		label, list := words.list(factorRequirements(test.paths, 2))
		if got := show(label, list); got != test.want {
			t.Errorf("%s: %s, want %s", name, got, test.want)
		}
	}
}

// A row with too many combinations to list still names every match in them.
func TestMatchdayRowNamesTheMatchesItDependsOn(t *testing.T) {
	t.Parallel()
	games, labels := map[string]cache.Game{}, map[string]string{}
	for i, id := range []string{"c", "a", "b"} {
		home := strings.ToUpper(id)
		games[id] = cache.Game{ASAID: id, HomeTeamID: home, AwayTeamID: home + "x", KickoffUTC: fmt.Sprintf("2026-10-1%dT00:00:00Z", i)}
		labels[home], labels[home+"x"] = home, home+"x"
	}
	// "A and B, or B and C" is neither a count nor a list of single results.
	paths := [][]scenarioRequirement{{{GameID: "a", Mask: 1}, {GameID: "b", Mask: 1}}, {{GameID: "b", Mask: 1}, {GameID: "c", Mask: 1}}}
	rows := matchdayRows(clinchingRowView{Groups: []clinchingGroupView{{SummaryOverflow: true, paths: paths}}}, labels, games)
	if len(rows) != 1 || rows[0].Result != "Depends on 3 other matches" || len(rows[0].Needs) != 1 {
		t.Fatalf("rows = %+v", rows)
	}
	if got, want := partsText(rows[0].Needs[0].Parts), "C vs Cx, A vs Ax, B vs Bx"; got != want {
		t.Errorf("matches = %q, want %q", got, want)
	}
}
