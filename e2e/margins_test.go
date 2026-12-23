//go:build e2e

package e2e

import (
	"strings"
	"testing"

	playwright "github.com/mxschmitt/playwright-go"
)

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

// The two panels must preserve all chronological slots, their x coordinates,
// year labels, a common rounded scale and both selected-basis measures.
func assertMarginPanels(t *testing.T, page playwright.Page, first, second string) {
	t.Helper()
	var agrees bool
	evalJSON(t, page, `(names)=>{
 const [a,b]=names.map(name=>Chart.getChart(document.querySelector('[data-chart="'+name+'"]')));
 return a.config.type==='bar' && b.config.type==='bar' && a.scales.y.min===b.scales.y.min && a.scales.y.max===b.scales.y.max && a.scales.y.min===-a.scales.y.max &&
 JSON.stringify(a.yearLabels)===JSON.stringify(b.yearLabels) &&
 a.data.datasets[0].data.every((value,i)=>value===NWSLMargins.goalMargin(a.meetings[i])) &&
 b.data.datasets[0].data.every((value,i)=>value===NWSLMargins.xgMargin(b.meetings[i])) &&
 a.getDatasetMeta(0).data.every((bar,i)=>Math.abs(bar.x-b.getDatasetMeta(0).data[i].x)<.1);
 }`, []string{first, second}, &agrees)
	if !agrees {
		t.Fatal("Margins panels must share a scale and chronological slots with correct values")
	}
}

// assertPointsChart checks the plotted population and tiles against the
// oriented per-match inputs, including missing slots and venue encodings.
func assertPointsChart(t *testing.T, page playwright.Page, selector, tiles string) {
	t.Helper()
	var agrees bool
	evalJSON(t, page, `({selector, tiles}) => {
 const c=Chart.getChart(document.querySelector(selector)), rows=c.meetings;
 const close=(a,b)=>Math.abs(a-b)<1e-8;
 if(c.scales.y.min!==-3||c.scales.y.max!==3||c.data.datasets.length!==1||c.config.type!=='bar') return false;
 if(c.scales.y.ticks.map(t=>t.label).join(' ')!=='−3 −2 −1 0 +1 +2 +3') return false;
 if(!rows.every((r,i)=>r.xpoints==null?c.data.datasets[0].data[i]===null:close(c.data.datasets[0].data[i],r.points-r.xpoints))) return false;
 if(!rows.every((r,i)=>r.venue==='Home'?c.getDatasetMeta(0).data[i].options.backgroundColor==='#1F6FA8':c.getDatasetMeta(0).data[i].options.backgroundColor instanceof CanvasPattern)) return false;
 const nodes=[...document.querySelectorAll(tiles+' [data-points-tile]')], first=nodes[0].getBoundingClientRect();
 return nodes.length===3&&nodes.every(tile=>{
 const r=tile.getBoundingClientRect(), meetings=rows.filter(row=>tile.dataset.pointsTile==='All'||row.venue===tile.dataset.pointsTile), n=meetings.length;
 const covered=meetings.filter(row=>row.xpoints!=null), actual=meetings.reduce((s,r)=>s+r.points,0), expected=covered.reduce((s,r)=>s+r.xpoints,0);
 return Math.abs(r.top-first.top)<1&&Math.abs(r.width-first.width)<1&&tile.scrollWidth<=tile.clientWidth&&(n&&covered.length<n?tile.textContent.includes(covered.length+' of '+n):!tile.querySelector('.note'))&&tile.querySelector('strong').textContent.trim()===(n?actual+' vs '+(covered.length===n?expected.toFixed(2)+' xPoints':'xPoints incomplete'):'No meetings');
 });
 }`, map[string]any{"selector": selector, "tiles": tiles}, &agrees)
	if !agrees {
		t.Fatal("points bars and venue totals must agree with complete inputs on a fixed ±3 axis")
	}
	assertNoHorizontalOverflow(t, page)
	canvas := page.Locator(selector)
	if err := canvas.Focus(); err != nil {
		t.Fatal(err)
	}
	if err := canvas.Press("Home"); err != nil {
		t.Fatal(err)
	}
	var status string
	evalJSON(t, page, `()=>document.querySelector('[data-chart-status]').textContent`, nil, &status)
	for _, part := range []string{"Points:", "xPoints:", "Points − xPoints:", " · "} {
		if !strings.Contains(status, part) {
			t.Fatalf("keyboard description %q lacks %s", status, part)
		}
	}
	if err := canvas.Press("End"); err != nil {
		t.Fatal(err)
	}
	if err := canvas.Press("Escape"); err != nil {
		t.Fatal(err)
	}
}
