package app

import (
	"reflect"
	"testing"
)

func TestExplorePointsTiles(t *testing.T) {
	t.Parallel()
	xp := func(v float64) *float64 { return &v }
	matches := []exploreMatchRecord{
		{ID: "a", Venue: "Home", Values: [4]exploreTeamValues{3: {Actual: 3, Expected: xp(.4)}}},
		{ID: "b", Venue: "Away", Values: [4]exploreTeamValues{3: {Actual: 1, Expected: xp(2.6)}}},
		{ID: "c", Venue: "Home", Values: [4]exploreTeamValues{3: {Actual: 0, Expected: xp(1)}}},
	}
	tiles := explorePointsTiles(matches, "match")
	want := []explorePointsTile{
		{Label: "All", Actual: "4", Expected: "4.00 xPoints", Gap: "0.00 above expected"},
		{Label: "Home", Actual: "3", Expected: "1.40 xPoints", Gap: "1.60 above expected"},
		{Label: "Away", Actual: "1", Expected: "2.60 xPoints", Gap: "1.60 below expected"},
	}
	if !reflect.DeepEqual(tiles, want) {
		t.Fatalf("tiles = %+v", tiles)
	}
	matches[0].Values[3].Expected = nil
	tiles = explorePointsTiles(matches, "match")
	if tiles[0].Expected != "xPoints incomplete" || tiles[0].Gap != "xPoints incomplete" || tiles[0].Coverage != "2 of 3 matches" || tiles[1].Expected != "xPoints incomplete" || tiles[2] != want[2] {
		t.Fatalf("incomplete tiles: %+v", tiles)
	}
}

func TestExplorePointsEmptyVenue(t *testing.T) {
	t.Parallel()
	for _, unit := range []string{"match", "meeting"} {
		tiles := explorePointsTiles([]exploreMatchRecord{{Venue: "Home"}}, unit)
		want := "No matches"
		if unit == "meeting" {
			want = "No meetings"
		}
		if tiles[2].Actual != want || tiles[2].Expected != "" || tiles[2].Gap != "" || tiles[2].Coverage != "" {
			t.Fatalf("empty venue: %+v", tiles[2])
		}
	}
}
