package engine

import (
	"context"
	"reflect"
	"strings"
	"testing"
)

// playoffs has four teams, all in the playoffs, whose better seed always wins.
func playoffs() ForecastRequest {
	advance := [][]float64{{0, 1, 1, 1}, {0, 0, 1, 1}, {0, 0, 0, 1}, {0, 0, 0, 0}}
	return ForecastRequest{
		Teams: 4, Matches: []ForecastMatch{{Home: 0, Away: 1, Score: &[2]int{1, 0}}},
		PlayoffPlaces: 4, Iterations: 10, Seed: 1,
		Bracket: &ForecastBracket{
			Rounds: 2, Advance: advance,
			Slots: []ForecastSlot{
				{Round: 0, Sides: ForecastSides{Seeds: &[2]int{1, 4}}},
				{Round: 0, Sides: ForecastSides{Seeds: &[2]int{2, 3}}},
				{Round: 1, Sides: ForecastSides{Winners: &[2]int{0, 1}}},
			},
			Progress: &ForecastProgress{Seeds: []int{0, 1, 2, 3}},
		},
	}
}

func TestSeasonForecast(t *testing.T) {
	request := playoffs()
	winner := 3
	request.Bracket.Progress.Matches = []ForecastPlayoffMatch{{Slot: 0, Home: 0, Away: 3, Winner: &winner}}
	forecast, err := SeasonForecast(context.Background(), request)
	if err != nil {
		t.Fatal(err)
	}
	if got := forecast.Teams[1].Champion; got != 1 {
		t.Errorf("the best team left wins %g of the time", got)
	}
	round := 0
	if got, want := forecast.Teams[0].Settled, (&ForecastRun{Reached: []int{0}, Lost: &round}); !reflect.DeepEqual(got, want) {
		t.Errorf("the loser's playoffs = %+v", got)
	}
	if got, want := forecast.Teams[3].Settled, (&ForecastRun{Contending: true, Reached: []int{0, 1}}); !reflect.DeepEqual(got, want) {
		t.Errorf("the winner's playoffs = %+v", got)
	}
}

func TestBadForecastRequestsAreErrors(t *testing.T) {
	winner := 0
	for name, test := range map[string]struct {
		change func(*ForecastRequest)
		want   string
	}{
		"too many teams":      {func(r *ForecastRequest) { r.Teams = 1000 }, "1000 teams"},
		"endless":             {func(r *ForecastRequest) { r.Iterations = 1e9 }, "1000000000 iterations"},
		"no iterations":       {func(r *ForecastRequest) { r.Iterations = 0 }, "0 iterations"},
		"plays itself":        {func(r *ForecastRequest) { r.Matches[0].Away = 0 }, "match 0 has teams 0 and 0"},
		"negative score":      {func(r *ForecastRequest) { r.Matches[0].Score[0] = -1 }, "the score -1-0"},
		"neither played nor":  {func(r *ForecastRequest) { r.Matches[0].Score = nil }, "needs either a score or expected goals"},
		"assumed though over": {func(r *ForecastRequest) { r.Matches[0].Assumed = Draw }, "needs either a score or expected goals"},
		"impossible goals":    {func(r *ForecastRequest) { r.Matches[0] = ForecastMatch{Away: 1, Expected: &[2]float64{-1, 1}} }, "expects [-1.0, 1.0] goals"},
		"impossible result": {func(r *ForecastRequest) {
			r.Matches[0] = ForecastMatch{Away: 1, Expected: &[2]float64{0, 1}, Assumed: HomeWin}
		}, "can't have its assumed result"},
		"no places":            {func(r *ForecastRequest) { r.PlayoffPlaces = 0 }, "0 playoff places"},
		"places off the slots": {func(r *ForecastRequest) { r.PlayoffPlaces = 2 }, "3 playoff matches for 2 teams"},
		"seed plays twice":     {func(r *ForecastRequest) { r.Bracket.Slots[1].Sides.Seeds = &[2]int{1, 3} }, "playoff match 1 doesn't fit"},
		"waits for itself":     {func(r *ForecastRequest) { r.Bracket.Slots[2].Sides.Winners = &[2]int{0, 2} }, "playoff match 2 doesn't fit"},
		"no chances":           {func(r *ForecastRequest) { r.Bracket.Advance = nil }, "a chance to advance"},
		"impossible chance":    {func(r *ForecastRequest) { r.Bracket.Advance[0][1] = 1.5 }, "a chance to advance"},
		"repeated seed":        {func(r *ForecastRequest) { r.Bracket.Progress.Seeds[1] = 0 }, "4 different seeds"},
		"season not over":      {func(r *ForecastRequest) { r.Matches[0] = ForecastMatch{Away: 1, Expected: &[2]float64{1, 1}} }, "before the regular season is over"},
		"wrong teams": {func(r *ForecastRequest) {
			r.Bracket.Progress.Matches = []ForecastPlayoffMatch{{Slot: 0, Home: 0, Away: 1}}
		}, "playoff match 0 disagrees"},
		"final too early": {func(r *ForecastRequest) {
			r.Bracket.Progress.Matches = []ForecastPlayoffMatch{{Slot: 2, Home: 0, Away: 1}}
		}, "playoff match 2 disagrees"},
		"assumed though settled": {func(r *ForecastRequest) {
			match := ForecastPlayoffMatch{Slot: 0, Home: 0, Away: 3, Winner: &winner}
			r.Bracket.Progress.Matches = []ForecastPlayoffMatch{match}
			r.Bracket.Progress.Assumed = []ForecastPlayoffMatch{match}
		}, "playoff match 0 is out of date"},
		"seed pair repeated": {func(r *ForecastRequest) { r.SeedPairs = [][2]int{{1, 4}, {1, 3}} }, "seed pair 1 and 3"},
	} {
		t.Run(name, func(t *testing.T) {
			request := playoffs()
			test.change(&request)
			_, err := SeasonForecast(context.Background(), request)
			if err == nil || !strings.Contains(err.Error(), test.want) {
				t.Errorf("error = %v, want %q", err, test.want)
			}
		})
	}
}

func TestCheckSeasonForecastNeedsNoChances(t *testing.T) {
	request := playoffs()
	request.Bracket.Advance = nil
	if err := CheckSeasonForecast(context.Background(), request); err != nil {
		t.Error(err)
	}
	request.Bracket.Progress.Seeds = []int{0, 1}
	if err := CheckSeasonForecast(context.Background(), request); err == nil {
		t.Error("accepted half the playoff field")
	}
}
