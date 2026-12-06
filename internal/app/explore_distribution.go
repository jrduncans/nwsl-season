package app

import (
	"fmt"
	"sort"

	"github.com/jrduncans/nwsl-season/internal/history"
)

type exploreDistributionView struct {
	DistributionRows                    []exploreDistributionSeason
	DistributionColumns                 []exploreTeamColumn
	DistributionSort, DistributionOrder string
	DistributionBin                     string
}

// exploreDistribution is Goal distribution's default view on one basis.
func exploreDistribution(basis history.ScoringBasis, distributions []exploreDistributionSeason) exploreDistributionView {
	page := exploreDistributionView{DistributionSort: "season", DistributionOrder: "desc", DistributionBin: "all"}
	columns := []exploreTeamColumn{
		{Key: "season", Label: "Season", Description: "season"},
		{Key: "matches", Label: "Matches", Description: "matches played"},
	}
	for index, label := range []string{"0 goals", "1 goal", "2 goals", "3 goals", "4+ goals"} {
		columns = append(columns, basisColumn(basis, fmt.Sprintf("bin-%d", index), label, "share of matches with "+label))
	}
	for _, distribution := range distributions {
		if distribution.GoalsEligible {
			page.DistributionRows = append(page.DistributionRows, distribution)
		}
	}
	sortExploreDistributions(page.DistributionRows, page.DistributionSort, page.DistributionOrder)
	for _, column := range columns {
		column.Sort = "none"
		if column.Key == page.DistributionSort {
			column.Sort = "descending"
		}
		page.DistributionColumns = append(page.DistributionColumns, column)
	}
	return page
}

func sortExploreDistributions(rows []exploreDistributionSeason, column, order string) {
	sort.SliceStable(rows, func(i, j int) bool {
		a, b := rows[i], rows[j]
		compare := 0
		switch column {
		case "season":
			if a.Season < b.Season {
				compare = -1
			} else if a.Season > b.Season {
				compare = 1
			}
		case "matches":
			compare = a.Total - b.Total
		default:
			index := int(column[len(column)-1] - '0')
			compare = a.Segments[index].Count*b.Total - b.Segments[index].Count*a.Total
		}
		if compare != 0 {
			if order == "asc" {
				return compare < 0
			}
			return compare > 0
		}
		return a.Season > b.Season
	})
}

// DistributionBinControl picks every goal total or one total's trend.
func (page exploreDistributionView) DistributionBinControl() exploreSegmentGroup {
	return exploreSegmentGroup{Legend: "Goals per match", Name: "distribution-bin", Form: "distribution-controls", Options: exploreSegments(page.DistributionBin,
		exploreSegment{Value: "all", Label: "All"}, exploreSegment{Value: "0", Label: "0"}, exploreSegment{Value: "1", Label: "1"},
		exploreSegment{Value: "2", Label: "2"}, exploreSegment{Value: "3", Label: "3"}, exploreSegment{Value: "4", Label: "4+"})}
}
