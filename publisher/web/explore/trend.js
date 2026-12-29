// Scoring trend.
import {update} from './address.js';
import {T} from './basis.js';
import {charts, color, goalsColor, inProgressBarOutline, xgColor} from './charts.js';
import {root} from './loaded.js';
import {records} from './payloads.js';
import {createTrend, trendYAxis} from './trend-lines.js';

// Scoring trend's Show radios join no form (only this script draws the
// chart), so metric reads and sets the checked one. It is absent without
// trend data.
const metricControl = root.querySelector('[data-panel="trend"] [data-segmented="metric"]');
const metric = {
  get value() { return metricControl?.querySelector('input:checked')?.value || 'compare'; },
  set value(value) { const input = metricControl?.querySelector(`input[value="${value}"]`); if (input) input.checked = true; },
};
function createLeagueTrend(canvas) {
  const chart = createTrend(canvas, records, [inProgressBarOutline]);
  const sign = context => context.raw > 0 ? goalsColor : context.raw < 0 ? xgColor : color('--muted');
  const active = context => chart.scoringRecords.get(chart.data.labels[context.dataIndex])?.active;
  chart.data.datasets.push({
    type: 'bar', label: T('Goals − xG'), key: 'gap', hidden: true,
    data: chart.data.labels.map(year => chart.scoringRecords.get(year)?.gap ?? null),
    backgroundColor: context => active(context) ? color('--panel') : sign(context),
    borderColor: sign, borderWidth: 0,
    borderRadius: 2, maxBarThickness: 36, barPercentage: .7, categoryPercentage: .9, minBarLength: 3,
    hoverBorderColor: color('--gold'), hoverBorderWidth: context => active(context) ? 0 : 2,
  });
  chart.update('none');
  return chart;
}
metricControl?.addEventListener('change', () => update({view: 'trend', metric: metric.value}));

function showTrend(params) {
  metric.value = ['goals', 'xg', 'compare', 'gap'].includes(params.get('metric')) ? params.get('metric') : 'compare';
  root.querySelector('#explore-trend-title').textContent = metric.value === 'gap'
    ? T('Goals − xG per match') : T('Goals and chances per match');
  root.querySelectorAll('[data-series]').forEach(series => {
    series.hidden = metric.value === 'gap' || (metric.value !== 'compare' && series.dataset.series !== metric.value);
  });
  const canvas = root.querySelector('[data-chart="trend"]');
  if (!canvas) return;
  const chart = charts.trend || (charts.trend = createLeagueTrend(canvas));
  const gaps = chart.data.datasets[2].data.filter(value => value !== null);
  const gapEmpty = metric.value === 'gap' && gaps.length === 0;
  chart.data.datasets.forEach((series, index) => chart.setDatasetVisibility(index,
    metric.value === 'compare' ? series.key !== 'gap' : series.key === metric.value));
  // Reserve half a category at each edge so the first and last bars are not clipped.
  chart.options.scales.x.offset = metric.value === 'gap';
  chart.options.scales.y = trendYAxis(metric.value === 'gap' ? gaps : null);
  chart.canvas.setAttribute('aria-label', {
    compare: T('Goals and expected goals per regular-season match, by season'),
    goals: T('Goals per regular-season match, by season'),
    xg: T('Expected goals per regular-season match, by season'),
    gap: T('Goals minus expected goals per regular-season match, by season; positive bars are above xG and negative bars are below xG'),
  }[metric.value]);
  root.querySelector('[data-trend-gap-legend]').hidden = metric.value !== 'gap' || gapEmpty;
  root.querySelector('[data-trend-gap-note]').hidden = metric.value !== 'gap' || gapEmpty;
  root.querySelector('[data-trend-gap-empty]').hidden = !gapEmpty;
  root.querySelector('[data-trend-chart-wrap]').hidden = gapEmpty;
  root.querySelector('[data-trend-keyboard-hint]').hidden = gapEmpty;
  chart.resize();
  chart.update('none');
}

export const view = {
  key: 'trend',
  draw: showTrend,
};
