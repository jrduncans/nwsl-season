package app

import (
	"fmt"
	"testing"

	"github.com/jrduncans/nwsl-season/internal/history"
)

func TestExploreGoalGapTotalsAreCompletePopulations(t *testing.T) {
	t.Parallel()
	xgFor, xgAgainst := 1.25, .5
	rows := []exploreMatchRecord{{Venue: "Home", GoalsCovered: true, Values: [4]exploreTeamValues{{Actual: 2, Expected: &xgFor}, {Actual: 0, Expected: &xgAgainst}}}}
	tiles := exploreGoalGapTiles(rows, history.AllShots, "meeting")
	if fmt.Sprint(tiles[0].Sides) != "[{Scored 2 vs 1.25 xG 0.75 above} {Allowed 0 vs 0.50 xG 0.50 below}]" || tiles[2].Empty != "No meetings" || tiles[2].Sides != nil {
		t.Fatalf("%+v", tiles)
	}
	rows = append(rows, exploreMatchRecord{Venue: "Away", GoalsCovered: true, Values: [4]exploreTeamValues{{Actual: 3}, {Actual: 1}}})
	tiles = exploreGoalGapTiles(rows, history.AllShots, "meeting")
	if fmt.Sprint(tiles[0].Sides) != "[{Scored 5 xG incomplete} {Allowed 1 xG incomplete}]" || tiles[0].Coverage != "1 of 2 meetings with xG" {
		t.Fatalf("%+v", tiles)
	}
	rows[1].GoalsCovered = false
	tiles = exploreGoalGapTiles(rows, history.NonPenalty, "meeting")
	if fmt.Sprint(tiles[0].Sides[0]) != "{Scored Non-penalty goals incomplete }" || tiles[0].SplitCoverage != "1 of 2 meetings with penalty split" {
		t.Fatalf("%+v", tiles)
	}
	if goalGap(rows[1], exploreScored) != nil || goalGap(rows[1], exploreAllowed) != nil {
		t.Fatal("missing split became a bar")
	}
}

func TestExploreGoalGapDisplayPrecision(t *testing.T) {
	t.Parallel()
	for _, tc := range []struct {
		gap          float64
		want, signed string
	}{
		{0, "matched expected", "0.00"},
		{-1e-10, "matched expected", "0.00"},
		{1e-10, "matched expected", "0.00"},
		{-.0049, "matched expected", "0.00"},
		{.0049, "matched expected", "0.00"},
		{-.0051, "0.01 below", "-0.01"},
		{.0051, "0.01 above", "+0.01"},
	} {
		expected := 1 - tc.gap
		rows := []exploreMatchRecord{{Venue: "Home", GoalsCovered: true, Values: [4]exploreTeamValues{{Actual: 1, Expected: &expected}, {Actual: 1, Expected: &expected}}}}
		tile := exploreGoalGapTiles(rows, history.AllShots, "match")[0]
		if tile.Sides[0].Gap != tc.want || tile.Sides[1].Gap != tc.want || goalGapText(rows[0], exploreScored) != tc.signed || h2hSignedMargin(tc.gap) != tc.signed {
			t.Fatalf("gap %g: %+v, signed %q", tc.gap, tile, h2hSignedMargin(tc.gap))
		}
	}
	for _, unit := range []string{"match", "meeting"} {
		tiles := exploreGoalGapTiles(nil, history.NonPenalty, unit)
		for _, tile := range tiles {
			if tile.Empty == "" || tile.Sides != nil || tile.Coverage != "" || tile.SplitCoverage != "" {
				t.Fatalf("empty %s tile: %+v", unit, tile)
			}
		}
	}
}
