// Home advantage.
import {linkTo, picks, update} from './address.js';
import {T} from './basis.js';
import {canvasFont, charts, color, commonOptions, goalsColor, keyboardAccess, seasonMarks, xgColor} from './charts.js';
import {steppedAxis} from './geometry.js';
import {root} from './loaded.js';
import {signed} from './numbers.js';
import {homeRecords} from './payloads.js';

// Home advantage: one panel per measure, sharing a season axis. Every mark is
// home minus away per played match, so zero means the sides did equally well.
let homeYears, homeByYear;
function indexHomeRecords() {
  homeYears = homeRecords.length
    ? Array.from({length: Number(homeRecords.at(-1).season) - Number(homeRecords[0].season) + 1}, (_, index) => String(Number(homeRecords[0].season) + index))
    : [];
  homeByYear = new Map(homeRecords.map(row => [row.season, row]));
}
const homeZeroLabel = {
  id: 'homeZeroLabel',
  afterDatasetsDraw(chart) {
    const {ctx, chartArea, scales} = chart;
    const y = scales.y.getPixelForValue(0);
    if (y < chartArea.top || y > chartArea.bottom) return;
    ctx.save();
    ctx.font = canvasFont('xs');
    ctx.textAlign = 'left';
    ctx.textBaseline = 'bottom';
    ctx.lineJoin = 'round';
    ctx.lineWidth = 4;
    ctx.strokeStyle = color('--paper');
    ctx.fillStyle = color('--muted');
    const label = 'Zero: home and away equal';
    const x = chartArea.left + 6, top = y - 4 < chartArea.top + 14 ? y + 16 : y - 4;
    ctx.strokeText(label, x, top);
    ctx.fillText(label, x, top);
    ctx.restore();
  },
};
function homeYAxis(keys, title) {
  const values = homeRecords.flatMap(row => keys.map(key => row[key])).filter(value => value != null);
  const low = Math.min(0, ...values), high = Math.max(0, ...values);
  const pad = Math.max(.05, (high - low) * .15);
  const axis = steppedAxis(low < 0 ? low - pad : 0, high > 0 ? high + pad : 0);
  return {
    min: axis.min, max: axis.max,
    afterBuildTicks: scale => { scale.ticks = axis.ticks.map(value => ({value})); },
    afterFit: scale => { scale.width = 76; },
    grid: {color: context => context.tick.value === 0 ? color('--muted') : color('--line'), lineWidth: context => context.tick.value === 0 ? 2 : 1},
    border: {display: false},
    ticks: {autoSkip: false, callback: value => signed(value)},
    title: {display: true, text: title},
  };
}
function createHomePanel(canvas, series, title) {
  const options = commonOptions();
  options.scales = {
    x: {grid: {display: false}, ticks: {maxRotation: 0, autoSkip: true, autoSkipPadding: 20, maxTicksLimit: 11}},
    y: homeYAxis(series.map(item => item.key), title),
  };
  options.layout = {padding: {top: 8}};
  options.plugins.tooltip.callbacks = {
    title: items => {
      const item = items[0];
      return item ? `${item.label}${homeByYear.get(item.label)?.active ? ' (in progress)' : ''}` : '';
    },
    label: item => `${item.dataset.label}: ${signed(item.parsed.y)} per match`,
    afterLabel: item => {
      const row = homeByYear.get(item.label);
      return `${row.played} played · home W–D–L ${row.homeWins}–${row.draws}–${row.awayWins}`;
    },
  };
  const active = index => homeByYear.get(homeYears[index])?.active;
  const chart = new Chart(canvas, {
    type: 'line', options, plugins: [homeZeroLabel],
    data: {labels: homeYears, datasets: series.map(item => ({
      label: item.label, key: item.key, data: homeYears.map(year => homeByYear.get(year)?.[item.key] ?? null),
      borderColor: item.color, backgroundColor: item.color, pointStyle: item.pointStyle,
      ...seasonMarks(item.color, active),
      spanGaps: false, borderWidth: 2.5, pointRadius: 5, pointHitRadius: 4,
      pointHoverRadius: 8, pointHoverBorderWidth: 2,
    }))},
  });
  keyboardAccess(chart, mark => {
    const year = chart.data.labels[mark.index], row = homeByYear.get(year);
    const dataset = chart.data.datasets[mark.datasetIndex];
    return `${year}${row.active ? ' (in progress)' : ''}, ${dataset.label}: ${signed(dataset.data[mark.index])} per match, home minus away, ${row.played} played`;
  });
  return chart;
}
function showHomeAdvantage(params) {
  indexHomeRecords();
  const panels = [
    ['home-goals', 'homeGoals', [
      {key: 'goals', label: T('Goals'), color: goalsColor, pointStyle: 'circle'},
      {key: 'xg', label: T('xG'), color: xgColor, pointStyle: 'rectRot'},
    ], T('Goals, home − away per match')],
    ['home-points', 'homePoints', [
      {key: 'points', label: 'Points', color: goalsColor, pointStyle: 'circle'},
      {key: 'xpoints', label: 'xPoints', color: xgColor, pointStyle: 'rectRot'},
    ], 'Points, home − away per match'],
  ];
  panels.forEach(([name, key, series, title]) => {
    const canvas = root.querySelector(`[data-chart="${name}"]`);
    if (!canvas) return;
    const chart = charts[key] || (charts[key] = createHomePanel(canvas, series, title));
    chart.resize(); chart.update('none');
  });
  sortHomeTable(params);
}
function sortHomeTable(params) {
  const body = root.querySelector('[data-home-rows]');
  if (!body) return;
  // A sort restored from history shows its table open.
  if (params.has('home-sort')) root.querySelector('[data-home-values]').open = true;
  const links = [...root.querySelectorAll('[data-home-sort]')];
  const column = Math.max(0, links.findIndex(link => link.dataset.homeSort === params.get('home-sort')));
  const direction = params.get('home-order') === 'asc' ? 'asc' : 'desc';
  const rows = [...body.rows];
  rows.sort((a, b) => {
    const x = a.cells[column].dataset.value, y = b.cells[column].dataset.value;
    if (x === '' || y === '') return (x === '') - (y === '');
    return (Number(x) - Number(y)) * (direction === 'asc' ? 1 : -1)
      || Number(b.cells[0].dataset.value) - Number(a.cells[0].dataset.value);
  });
  body.append(...rows);
  links.forEach((link, index) => {
    const selected = index === column;
    link.parentElement.setAttribute('aria-sort', selected ? (direction === 'asc' ? 'ascending' : 'descending') : 'none');
    const selection = new URLSearchParams(params);
    selection.set('view', 'home-advantage');
    selection.set('home-sort', link.dataset.homeSort);
    selection.set('home-order', selected && direction === 'desc' ? 'asc' : 'desc');
    linkTo(link, selection);
  });
}

export const view = {
  key: 'home-advantage',
  draw: showHomeAdvantage,
  links: [
    ['[data-home-sort]', link => update({view: 'home-advantage', ...picks(link, ['home-sort', 'home-order'])})],
  ],
};
