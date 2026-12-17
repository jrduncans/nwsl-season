package engine

import (
	"context"
	"encoding/json"
	"errors"
	"os"
	"reflect"
	"strings"
	"sync"
	"testing"
)

// league has four teams with one match each on the matchday and one after it.
// Team 0 can't be caught by more than one rival once it wins twice.
func league() Request {
	return Request{
		Teams: 4, Matches: []Match{
			{Home: 0, Away: 1, Result: HomeWin}, {Home: 2, Away: 3, Result: Draw},
			{Home: 0, Away: 2}, {Home: 1, Away: 3}, {Home: 0, Away: 3}, {Home: 1, Away: 2},
		},
		Team: 0, Places: []int{1, 2}, Eliminations: []int{1}, Matchday: []int{2, 3},
	}
}

func TestClinchingAnswers(t *testing.T) {
	status, err := ClinchingStatus(context.Background(), league())
	if err != nil {
		t.Fatal(err)
	}
	want := []StatusOutcome{
		{Places: 1, Status: NotClinched, Ahead: 2, WithinReach: 3, WithoutHelp: &WithoutHelp{Kind: WinsClinch, Wins: 2}},
		{Places: 2, Status: NotClinched, Ahead: 2, WithinReach: 3, WithoutHelp: &WithoutHelp{Kind: WinsClinch, Wins: 1}},
	}
	if !reflect.DeepEqual(status.Outcomes, want) {
		t.Errorf("status = %+v", status.Outcomes)
	}
	matchday, err := ClinchingMatchday(context.Background(), league())
	if err != nil {
		t.Fatal(err)
	}
	second := matchday.Outcomes[1]
	if len(second.Clinches) != 1 || !reflect.DeepEqual(second.Clinches[0], Scenario{AllowsHomeWin, AllowsAny}) || second.ClinchingResults != 3 {
		t.Errorf("top 2 = %+v", second)
	}
	if status.Work.Questions == 0 || matchday.Work.Visited == 0 || matchday.Work.Steps == 0 {
		t.Errorf("work = %+v and %+v", status.Work, matchday.Work)
	}
}

func TestBadRequestsAreErrors(t *testing.T) {
	for name, test := range map[string]struct {
		change func(*Request)
		want   string
	}{
		"team out of range":   {func(r *Request) { r.Team = 4 }, "team 4 of 4"},
		"too many teams":      {func(r *Request) { r.Teams = 1000 }, "1000 teams"},
		"negative number":     {func(r *Request) { r.Team = -1 }, "invalid value"},
		"unknown result":      {func(r *Request) { r.Matches[0].Result = "abandoned" }, "unknown variant"},
		"plays itself":        {func(r *Request) { r.Matches[0].Away = 0 }, "match 0 has teams 0 and 0"},
		"no such place":       {func(r *Request) { r.Places = []int{0} }, "place threshold 0"},
		"played matchday":     {func(r *Request) { r.Matchday = []int{0} }, "not pending"},
		"repeated matchday":   {func(r *Request) { r.Matchday = []int{2, 2} }, "repeated"},
		"too many matches":    {func(r *Request) { r.Matches = append(r.Matches, make41(r.Matches[2])...) }, "over 40 matches"},
		"outside the matches": {func(r *Request) { r.Matchday = []int{99} }, "not pending"},
	} {
		t.Run(name, func(t *testing.T) {
			request := league()
			test.change(&request)
			_, err := ClinchingMatchday(context.Background(), request)
			if err == nil || !strings.Contains(err.Error(), test.want) {
				t.Errorf("error = %v, want %q", err, test.want)
			}
		})
	}
	if _, err := call[Status](context.Background(), "clinching_status", "not a request"); err == nil {
		t.Error("accepted a string")
	}
}

func make41(m Match) []Match {
	matches := make([]Match, 41)
	for i := range matches {
		matches[i] = m
	}
	return matches
}

// A panic ends only its own instance, and says what went wrong.
func TestPanicIsAnError(t *testing.T) {
	program, err := compiled()
	if err != nil {
		t.Fatal(err)
	}
	instance, err := program.runtime.InstantiateModule(context.Background(), program.compiled, anonymous())
	if err != nil {
		t.Fatal(err)
	}
	defer instance.Close(context.Background())
	// No array can be this long, which panics in Rust.
	_, err = invoke(context.Background(), instance, "alloc", 0xFFFFFFFF)
	if err == nil || !strings.Contains(err.Error(), "capacity overflow") {
		t.Errorf("error = %v", err)
	}
	if _, err := ClinchingStatus(context.Background(), league()); err != nil {
		t.Errorf("the next call failed: %v", err)
	}
}

func TestMemoryIsLimited(t *testing.T) {
	program, err := compiled()
	if err != nil {
		t.Fatal(err)
	}
	instance, err := program.runtime.InstantiateModule(context.Background(), program.compiled, anonymous())
	if err != nil {
		t.Fatal(err)
	}
	defer instance.Close(context.Background())
	if _, err := invoke(context.Background(), instance, "alloc", 300<<20); err == nil {
		t.Error("allocated more than the limit")
	}
	if size := instance.Memory().Size(); size > 256<<20 {
		t.Errorf("memory grew to %d bytes", size)
	}
}

func TestCancelledCallDoesNotStart(t *testing.T) {
	ctx, cancel := context.WithCancel(context.Background())
	cancel()
	if _, err := ClinchingStatus(ctx, league()); !errors.Is(err, context.Canceled) {
		t.Errorf("error = %v", err)
	}
}

func TestCallsRunSideBySide(t *testing.T) {
	want, err := ClinchingMatchday(context.Background(), league())
	if err != nil {
		t.Fatal(err)
	}
	var group sync.WaitGroup
	for range 16 {
		group.Go(func() {
			got, err := ClinchingMatchday(context.Background(), league())
			if err != nil || !reflect.DeepEqual(got, want) {
				t.Errorf("got %+v, %v", got, err)
			}
		})
	}
	group.Wait()
}

// recording is the 2026 season in testdata/clinching-answers.json. The Rust
// tests check every answer in it; these check that WebAssembly runs them all.
type recording struct {
	Teams   []string
	Matches [][2]int
	Cutoffs []struct {
		Name     string
		Results  string
		Matchday []int
		Answers  []struct {
			Team, Places int
			Status       string
			Clinching    uint64 `json:"clinching_results"`
			Stopped      bool
		}
	}
}

func loadRecording(tb testing.TB) recording {
	tb.Helper()
	encoded, err := os.ReadFile("../../testdata/clinching-answers.json")
	if err != nil {
		tb.Fatal(err)
	}
	var r recording
	if err := json.Unmarshal(encoded, &r); err != nil {
		tb.Fatal(err)
	}
	return r
}

// request asks about a team at a cutoff the way the server does: all three
// 2026 season outcomes at once.
func (r recording) request(cutoff, team int) Request {
	c := r.Cutoffs[cutoff]
	request := Request{Teams: len(r.Teams), Team: team, Places: []int{1, 4, 8}, Eliminations: []int{8}, Matchday: c.Matchday}
	for i, teams := range r.Matches {
		result := map[byte]Result{'h': HomeWin, 'd': Draw, 'a': AwayWin}[c.Results[i]]
		request.Matches = append(request.Matches, Match{Home: teams[0], Away: teams[1], Result: result})
	}
	return request
}

func TestSameAnswersInWebAssembly(t *testing.T) {
	r := loadRecording(t)
	for i, cutoff := range r.Cutoffs {
		t.Run(cutoff.Name, func(t *testing.T) {
			t.Parallel()
			statuses, matchdays := make([]Status, len(r.Teams)), make([]Matchday, len(r.Teams))
			for team := range r.Teams {
				var statusErr, matchdayErr error
				statuses[team], statusErr = ClinchingStatus(context.Background(), r.request(i, team))
				matchdays[team], matchdayErr = ClinchingMatchday(context.Background(), r.request(i, team))
				if err := errors.Join(statusErr, matchdayErr); err != nil {
					t.Fatal(err)
				}
			}
			for at, want := range cutoff.Answers {
				status, matchday := statuses[want.Team].Outcomes[at%3], matchdays[want.Team].Outcomes[at%3]
				wantStatus := strings.Replace(want.Status, "unresolved", string(LeftToTiebreak), 1)
				if status.Places != want.Places || string(status.Status) != wantStatus {
					t.Errorf("status = %+v, want %+v", status, want)
				}
				if matchday.Stopped || !want.Stopped && matchday.ClinchingResults != want.Clinching {
					t.Errorf("matchday = %+v, want %+v", matchday, want)
				}
			}
		})
	}
}

// BenchmarkSeason answers for every team at the 2026 season's hardest cutoff
// for each question.
func BenchmarkSeason(b *testing.B) {
	r := loadRecording(b)
	for name, run := range map[string]func(Request) (Work, error){
		"status after 2": func(request Request) (Work, error) {
			answer, err := ClinchingStatus(context.Background(), request)
			return answer.Work, err
		},
		"matchday after 21": func(request Request) (Work, error) {
			answer, err := ClinchingMatchday(context.Background(), request)
			return answer.Work, err
		},
	} {
		cutoff := map[string]int{"status after 2": 1, "matchday after 21": 20}[name]
		b.Run(name, func(b *testing.B) {
			steps := uint64(0)
			for b.Loop() {
				steps = 0
				for team := range r.Teams {
					work, err := run(r.request(cutoff, team))
					if err != nil {
						b.Fatal(err)
					}
					steps += work.Steps
				}
			}
			b.ReportMetric(float64(steps), "steps")
		})
	}
}
