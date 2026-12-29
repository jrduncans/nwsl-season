// The goals and xG lines by season, for Scoring trend and Season by season.
import {T} from './basis.js';
import {color, commonOptions, goalsColor, keyboardAccess, seasonMarks, xgColor} from './charts.js';
import {gapExtent} from './geometry.js';
import {fixed, signed} from './numbers.js';

export function trendYAxis(gaps = null) {
  // The hidden bar dataset must not make the goals/xG line modes start at zero.
  const axis = {beginAtZero: false, grace: '10%', grid: {color: color('--line')}, border: {display: false}, ticks: {maxTicksLimit: 6}};
  if (gaps === null) return axis;
  const extent = gapExtent(gaps);
  return {...axis, grace: 0, min: -extent, max: extent,
    grid: {color: context => context.tick.value === 0 ? color('--muted') : color('--line')},
    // The symmetric limits are padding, not meaningful values to label.
    ticks: {maxTicksLimit: 7, includeBounds: false, callback: value => signed(value)},
    title: {display: true, text: T('Goals − xG per match')}};
}
export function setTrendData(chart, rows) {
  const first = Number(rows[0].season), last = Number(rows.at(-1).season);
  const years = Array.from({length: last - first + 1}, (_, i) => String(first + i));
  const byYear = new Map(rows.map(row => [row.season, row]));
  chart.data.labels = years;
  chart.scoringRecords = byYear;
  chart.data.datasets.forEach(series => { series.data = years.map(year => byYear.get(year)?.[series.key] ?? null); });
}
function trendDescription(chart, mark) {
  const year = chart.data.labels[mark.index], series = chart.data.datasets[mark.datasetIndex];
  const row = chart.scoringRecords.get(year);
  const value = series.key === 'gap' ? signed(series.data[mark.index]) : fixed(series.data[mark.index]);
  return `${year}${row.active ? ' (in progress)' : ''}, ${series.label}: ${value} per match, ${row.played} played`;
}
export function createTrend(canvas, rows, plugins, describe = trendDescription) {
  const options = commonOptions();
  options.scales = {
    x: {grid: {display: false}, ticks: {maxRotation: 0, autoSkip: true, autoSkipPadding: 20, maxTicksLimit: 11}},
    y: trendYAxis(),
  };
  options.plugins.tooltip.callbacks = {
    title: items => {
      const item = items[0];
      return item ? `${item.label}${item.chart.scoringRecords.get(item.label)?.active ? ' (in progress)' : ''}` : '';
    },
    label: item => `${item.dataset.label}: ${item.dataset.key === 'gap' ? signed(item.parsed.y) : fixed(item.parsed.y)} per match`,
    afterLabel: item => `${item.chart.scoringRecords.get(item.label).played} played`,
  };
  // Assigned below: the data arrives after construction.
  let chart;
  const active = index => chart?.scoringRecords.get(chart.data.labels[index])?.active;
  chart = new Chart(canvas, {
    type: 'line', options, plugins,
    data: {labels: [], datasets: [
      {label: T('Goals'), key: 'goals', borderColor: goalsColor, backgroundColor: goalsColor, pointStyle: 'circle'},
      {label: T('xG'), key: 'xg', borderColor: xgColor, backgroundColor: xgColor, pointStyle: 'rectRot'},
    ].map(series => ({
      ...series, data: [], ...seasonMarks(series.borderColor, active),
      spanGaps: false, borderWidth: 2.5, pointRadius: 5, pointHitRadius: 4,
      pointHoverRadius: 8, pointHoverBorderWidth: 2,
    }))},
  });
  setTrendData(chart, rows);
  chart.update('none');
  keyboardAccess(chart, mark => describe(chart, mark));
  return chart;
}
