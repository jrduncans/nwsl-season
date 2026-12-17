package app

import (
	"reflect"
	"slices"
	"testing"

	"github.com/jrduncans/nwsl-season/internal/cache"
)

func TestClinchingFixturePresentationOrder(t *testing.T) {
	teams := map[string]string{"uta": "UTA", "njy": "NJY", "sea": "SEA"}
	games := map[string]cache.Game{
		"z-first":  {HomeTeamID: "njy", AwayTeamID: "uta", KickoffUTC: "2026-10-25T19:00:00Z"},
		"a-second": {HomeTeamID: "uta", AwayTeamID: "sea", KickoffUTC: "2026-11-01 19:00:00 UTC"},
	}
	ids := []string{"a-second", "z-first"}
	if got := partsText(rivalFixtureParts(ids, "uta", teams, games)); got != "(at NJY, vs SEA)" {
		t.Fatal(got)
	}
	r := scenarioRequirement{GameID: ids[0], SecondGameID: ids[1], TeamID: "uta", Points: 4}
	if got := partsText(requirementParts(r, "uta", teams, games)); got != requirementText(r, "uta", teams, games) {
		t.Fatal(got)
	}
	if !slices.Equal(ids, []string{"a-second", "z-first"}) {
		t.Fatal("mutated stored IDs")
	}
	// Different outcomes must follow the fixture they describe, including when
	// an away win precedes a home draw.
	rs := []scenarioRequirement{{GameID: ids[0], Mask: maskDraw}, {GameID: ids[1], Mask: maskAwayWin}}
	original := slices.Clone(rs)
	got := requirementsInKickoffOrder(rs, games)
	if got[0].GameID != "z-first" || got[0].Mask != maskAwayWin || got[1].GameID != "a-second" || got[1].Mask != maskDraw {
		t.Fatalf("fixture/outcome association changed: %+v", got)
	}
	if !reflect.DeepEqual(rs, original) {
		t.Fatal("mutated stored requirements")
	}
	heading := partsText(ownHeadingParts(clinchingGroupView{Own: rs[:2]}, "uta", teams, games))
	if heading != "Win at NJY and draw vs SEA" {
		t.Fatal(heading)
	}
}

func TestClinchingFixtureOrderFallback(t *testing.T) {
	for _, kickoff := range []string{"", "invalid", "2026-10-25T19:00:00Z"} {
		games := map[string]cache.Game{"b": {KickoffUTC: kickoff}, "a": {KickoffUTC: kickoff}}
		if got := fixtureIDsInKickoffOrder([]string{"b", "a"}, games); !slices.Equal(got, []string{"a", "b"}) {
			t.Fatal(got)
		}
	}
	games := map[string]cache.Game{"a": {KickoffUTC: "2026-10-25T19:00:00Z"}, "b": {KickoffUTC: "2026-10-25 19:00:00 UTC"}}
	if got := fixtureIDsInKickoffOrder([]string{"b", "a"}, games); !slices.Equal(got, []string{"a", "b"}) {
		t.Fatal(got)
	}
}
