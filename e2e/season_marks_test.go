//go:build e2e

package e2e

import (
	"testing"

	"github.com/jrduncans/nwsl-season/internal/apptest"
)

// TestExploreSeasonChartsMarkTheInProgressSeason checks the one rule for line
// charts with seasons along the x-axis: the in-progress season is hollow with a
// dashed segment into it, and finished seasons are solid.
func TestExploreSeasonChartsMarkTheInProgressSeason(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, apptest.ScenarioTeamHistory)
	for _, view := range []struct{ path, chart string }{
		{"explore/scoring-trend", "trend"},
		{"explore/goal-distribution?distribution-bin=2", "bin-trend"},
		{"explore/home-advantage", "home-goals"},
		{"explore/home-advantage", "home-points"},
		{"explore/season-by-season", "team-history"},
		{"explore/parity", "parity"},
	} {
		t.Run(view.chart, func(t *testing.T) {
			page := explorePage(t, base, Desktop, view.path)
			var marks []struct {
				Year           string
				Hollow, Dashed bool
			}
			evalJSON(t, page, `(name) => {
				const chart = Chart.getChart(document.querySelector('[data-chart="' + name + '"]'));
				const panel = getComputedStyle(document.querySelector('[data-chart="' + name + '"]').closest('[data-panel]')).getPropertyValue('--panel').trim();
				const meta = chart.getDatasetMeta(0);
				return meta.data.flatMap((point, index) => chart.data.datasets[0].data[index] === null ? [] : [{
					Year: chart.data.labels[index],
					Hollow: point.options.backgroundColor === panel,
					Dashed: meta.dataset.segments.some((s) => s.start < index && index <= s.end && s.style?.borderDash?.length > 0),
				}]);
			}`, view.chart, &marks)
			if len(marks) < 2 || marks[len(marks)-1].Year != "2026" {
				t.Fatalf("marks = %+v, want finished seasons then 2026", marks)
			}
			for _, mark := range marks {
				active := mark.Year == "2026"
				if mark.Hollow != active || mark.Dashed != active {
					t.Errorf("%s: hollow %v, dashed %v, want both %v", mark.Year, mark.Hollow, mark.Dashed, active)
				}
			}
		})
	}
}
