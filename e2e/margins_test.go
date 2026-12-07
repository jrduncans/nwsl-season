//go:build e2e

package e2e

import (
	"reflect"
	"testing"

	playwright "github.com/mxschmitt/playwright-go"

	"github.com/jrduncans/nwsl-season/internal/apptest"
)

// TestExploreMarginTilesKeepMissingSplitAcrossBases checks that margin tiles
// without a penalty split are unchanged by a round trip through the other
// basis, recomputed from the same fixtures without a fetch.
// TestExploreMatchesLastGoRender pins every margin tile set's three tiles
// (all, home, away), lines and accessible record.
func TestExploreMarginTilesKeepMissingSplitAcrossBases(t *testing.T) {
	t.Parallel()
	for _, tc := range []struct{ name, path, tiles string }{
		{"h2h goal gaps", "explore/head-to-head#opponent=" + seattleH2H + "&h2h-series=both&penalties=exclude", "[data-h2h-comparison]"},
		{"h2h record", "explore/head-to-head#opponent=" + seattleH2H + "&penalties=exclude", "[data-h2h-record]"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			t.Parallel()
			archive := apptest.CacheScenario(t, apptest.ScenarioTeamHistory)
			withoutPenaltySplit(archive)
			page := explorePage(t, exploreBaseArchive(t, archive), Mobile, tc.path)
			var want, got any
			evalJSON(t, page, exploreTilesState, tc.tiles, &want)
			defer expectInPlace(t, page, "both bases of missing-split tiles")()
			setPenalties(t, page, "[data-h2h-penalties]", false)
			setPenalties(t, page, "[data-h2h-penalties]", true)
			evalJSON(t, page, exploreTilesState, tc.tiles, &got)
			if !reflect.DeepEqual(got, want) {
				t.Fatalf("basis toggle changed tiles: %+v != %+v", got, want)
			}
		})
	}
}

func TestExploreMarginNumbersUseExplicitCoverage(t *testing.T) {
	t.Parallel()
	page := explorePage(t, exploreBase(t, apptest.ScenarioSeasonTrend), Desktop, "explore/match-by-match")
	var totals []struct {
		Label                                                        string
		Played, Wins, Draws, Losses, Points, GoalsCovered, XGCovered int
		GoalsFor, GoalsAgainst, XGFor, XGAgainst                     float64
	}
	evalJSON(t, page, `()=>NWSLMargins.summarize([
 {venue:'Home',goalsCovered:true,values:[{actual:2,expected:1.25},{actual:0,expected:.5},{},{actual:3}]},
 {venue:'Away',goalsCovered:true,values:[{actual:0,expected:null},{actual:1,expected:null},{},{actual:0}]},
 {venue:'Home',goalsCovered:false,values:[{actual:4,expected:.5},{actual:0,expected:.75},{},{actual:3}]}
 ])`, nil, &totals)
	all := totals[0]
	if len(totals) != 3 || all.Played != 3 || all.Wins != 2 || all.Losses != 1 || all.Points != 6 || all.GoalsCovered != 2 || all.XGCovered != 2 || all.GoalsFor != 2 || all.GoalsAgainst != 1 || all.XGFor != 1.75 || all.XGAgainst != 1.25 {
		t.Fatalf("browser numeric totals: %+v", totals)
	}
}

func assertGoalGapPanels(t *testing.T, page playwright.Page, names []string) {
	t.Helper()
	var valid bool
	evalJSON(t, page, `(names)=>{
 const charts=names.map(name=>Chart.getChart(document.querySelector('[data-chart="'+name+'"]')));
 if(charts.some(c=>!c)) return false;
 const [a,b]=charts;
 return a.scales.y.min===b.scales.y.min && a.scales.y.max===b.scales.y.max && a.scales.y.min===-a.scales.y.max &&
 charts.every((c,side)=>c.data.datasets[0].data.every((v,i)=>{
  const r=c.meetings[i], actual=r.goalsCovered?r.values[side].actual:null, expected=r.values[side].expected;
  return actual===null||expected===null ? v===null : Math.abs(v-(actual-expected))<1e-9;
 })) && JSON.stringify(a.yearLabels)===JSON.stringify(b.yearLabels);
 }`, names, &valid)
	if !valid {
		t.Fatal("goal gap panels differ in values, axis or slots")
	}
	assertNoHorizontalOverflow(t, page)
}

func TestExploreGoalGapDisplayPrecision(t *testing.T) {
	t.Parallel()
	page := geometryPage(t)
	var valid bool
	evalJSON(t, page, `() => {
 const basis = {nonPenalty:false, xgLabel:'xG'};
 const cases = [[0,'matched expected'],[-1e-10,'matched expected'],[1e-10,'matched expected'],[-.0049,'matched expected'],[.0049,'matched expected'],[-.0051,'0.01 below'],[.0051,'0.01 above']];
 if (!cases.every(([gap,want]) => {
  const row = {venue:'Home', goalsCovered:true, values:[{actual:1,expected:1-gap},{actual:1,expected:1-gap},{},{actual:1}]};
  const tile = NWSLMargins.formatGoalGap(NWSLMargins.summarize([row])[0],basis,'match');
  return tile.sides.length===2 && tile.sides.every(side => side.gap===want);
 })) return false;
 return ['match','meeting'].every(unit => NWSLMargins.summarize([]).every(total => {
  const tile = NWSLMargins.formatGoalGap(total,basis,unit);
  return tile.empty===(unit==='match'?'No matches':'No meetings') && tile.sides.length===0 && tile.coverage==='' && tile.splitCoverage==='';
 }));
 }`, nil, &valid)
	if !valid {
		t.Fatal("near-zero or empty-venue display regression")
	}
}
