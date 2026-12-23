//go:build e2e

package e2e

import (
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
