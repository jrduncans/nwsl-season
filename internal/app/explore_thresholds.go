package app

import (
	"fmt"
	"slices"
	"strings"

	"github.com/jrduncans/nwsl-season/internal/history"
)

type exploreThresholdView struct {
	ThresholdRows       []exploreThresholdRow
	ThresholdTableRows  []exploreThresholdTableRow
	ThresholdOutcome    string
	ThresholdSort       string
	ThresholdOrder      string
	ThresholdTableEmpty bool
	ThresholdHeaders    []exploreThresholdHeader
	ThresholdData       []exploreThresholdRecord
	ThresholdSelected   string
	ThresholdDefault    string
}
type exploreThresholdTableRow struct {
	history.Threshold
	Season  string
	Outcome string
	Hidden  bool
}
type exploreThresholdHeader struct {
	Key   string
	Label string
	Sort  string
}
type exploreThresholdRow struct {
	history.SeasonThresholds
	Selected    bool
	RecordNotes []history.ThresholdFinish
}
type exploreThresholdRecord struct {
	Season   string              `json:"season"`
	Playoffs int                 `json:"playoffs"`
	Home     int                 `json:"home"`
	Bye      int                 `json:"bye"`
	Round    string              `json:"round"`
	Values   []history.Threshold `json:"values"`
}

// exploreThresholdRecords is the thresholds payload, which no selection
// changes.
func exploreThresholdRecords(outcomes []history.SeasonThresholds) []exploreThresholdRecord {
	var records []exploreThresholdRecord
	for _, season := range outcomes {
		records = append(records, exploreThresholdRecord{
			Season: season.Season, Playoffs: season.Playoffs, Home: season.Home, Bye: season.Bye, Round: season.Round, Values: season.Values,
		})
	}
	return records
}

// exploreThresholdsFrom is Shield and playoff thresholds' default view from
// already computed outcomes: the newest season, and the Playoffs table
// newest first.
func exploreThresholdsFrom(requestPath string, outcomes []history.SeasonThresholds) exploreThresholdView {
	page := exploreThresholdView{ThresholdOutcome: "playoffs", ThresholdSort: "season", ThresholdOrder: "desc", ThresholdTableEmpty: true}
	if len(outcomes) > 0 {
		page.ThresholdDefault = outcomes[len(outcomes)-1].Season
	}
	page.ThresholdSelected = page.ThresholdDefault
	for _, season := range outcomes {
		season.OrderSource = relativeURL(requestPath, season.OrderSource)
		season.FormatSource = relativeURL(requestPath, season.FormatSource)
		var notes []history.ThresholdFinish
		for _, value := range season.Values {
			if value.PPG == nil {
				continue
			}
			for _, finish := range []history.ThresholdFinish{value.Cutoff, value.Next} {
				if (finish.OfficialPoints != finish.Earned || finish.OfficialPlayed != finish.Played) && !slices.ContainsFunc(notes, func(f history.ThresholdFinish) bool { return f.ID == finish.ID }) {
					notes = append(notes, finish)
				}
			}
		}
		page.ThresholdRows = append(page.ThresholdRows, exploreThresholdRow{SeasonThresholds: season, Selected: season.Season == page.ThresholdSelected, RecordNotes: notes})
	}
	page.ThresholdData = exploreThresholdRecords(outcomes)
	outcomeKeys := []string{"shield", "home", "bye", "playoffs"}
	for i, key := range []string{"season", "team", "points", "played", "ppg"} {
		aria := "none"
		if key == page.ThresholdSort {
			aria = "descending"
		}
		page.ThresholdHeaders = append(page.ThresholdHeaders, exploreThresholdHeader{Key: key, Label: []string{"Year", "Team", "Points", "Matches", "PPG"}[i], Sort: aria})
	}
	for _, row := range page.ThresholdRows {
		for i, value := range row.Values {
			if value.PPG == nil {
				continue
			}
			if outcomeKeys[i] == page.ThresholdOutcome {
				page.ThresholdTableEmpty = false
			}
			page.ThresholdTableRows = append(page.ThresholdTableRows, exploreThresholdTableRow{
				Threshold: value, Season: row.Season, Outcome: outcomeKeys[i], Hidden: outcomeKeys[i] != page.ThresholdOutcome,
			})
		}
	}
	// Newest season first.
	slices.SortStableFunc(page.ThresholdTableRows, func(a, b exploreThresholdTableRow) int { return strings.Compare(b.Season, a.Season) })
	return page
}

func (exploreThresholdView) ThresholdPPG(value *float64) string {
	if value == nil {
		return "Unavailable"
	}
	return decimalText(*value, 3)
}

// ThresholdFinish formats a team's finish as "Team · 4th · 40 pts · 1.54".
func (exploreThresholdView) ThresholdFinish(finish history.ThresholdFinish, ppg *float64) string {
	if ppg == nil {
		return "Unavailable"
	}
	return fmt.Sprintf("%s · %s · %d pts · %.2f", finish.Name, ordinalRank(finish.Place), finish.OfficialPoints, *ppg)
}

// ThresholdOutcomeControl picks the outcome the All seasons table lists.
func (page exploreThresholdView) ThresholdOutcomeControl() exploreSegmentGroup {
	return exploreSegmentGroup{Legend: "Outcome", Name: "threshold-outcome", Subject: true, Inline: true, Options: exploreSegments(page.ThresholdOutcome,
		exploreSegment{Value: "shield", Label: "Shield"}, exploreSegment{Value: "home", Label: "Home playoff game"},
		exploreSegment{Value: "bye", Label: "Playoff bye"}, exploreSegment{Value: "playoffs", Label: "Playoffs"})}
}

// explorePlayoffLines maps each season with a settled Playoffs threshold to
// its playoff line teams. The threshold follows the recorded qualifiers,
// official records and resolved ties, so a points tie at the line still has
// one.
func explorePlayoffLines(thresholds []exploreThresholdRecord) map[string]explorePlayoffLineTeams {
	lines := make(map[string]explorePlayoffLineTeams)
	for _, record := range thresholds {
		for _, value := range record.Values {
			if value.Label == history.PlayoffsThreshold && value.PPG != nil {
				lines[record.Season] = explorePlayoffLineTeams{Places: record.Playoffs, LastIn: value.Cutoff.ID, FirstOut: value.Next.ID}
			}
		}
	}
	return lines
}
