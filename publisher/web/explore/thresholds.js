// Playoff and Shield thresholds by season.
import {linkTo, picks, update} from './address.js';
import {charts, color, commonOptions, keyboardAccess} from './charts.js';
import {root} from './loaded.js';
import {thresholdRecords} from './payloads.js';

// Source-verified historical cutoffs. The same unrounded values drive the
// chart, native details and exact table; missing years never bridge lines.
const thresholdBySeason = new Map(thresholdRecords.map(row => [row.season, row]));
const thresholdYears = thresholdRecords.length
  ? Array.from({length: Number(thresholdRecords.at(-1).season) - Number(thresholdRecords[0].season) + 1}, (_, i) => String(Number(thresholdRecords[0].season) + i)) : [];
let thresholdSelected = root.dataset.defaultThresholdSeason;
function thresholdDescription(year) {
  const row = thresholdBySeason.get(year);
  return `${year}. ${row.values.map(value => value.ppg == null ? `${value.label}: ${value.reason}`
    : `${value.label}: ${value.cutoff.name}, place ${value.cutoff.place}, ${value.cutoff.officialPoints} points / ${value.cutoff.officialPlayed} matches, ${value.ppg.toFixed(3)} PPG. Next: ${value.next.name}, place ${value.next.place}, ${value.next.officialPoints} points / ${value.next.officialPlayed} matches, ${value.nextPPG.toFixed(3)} PPG${value.tied ? '. Equal-points tie across the boundary' : ''}`).join('. ')}`;
}
function selectThresholdSeason(year) {
  if (thresholdBySeason.has(year)) update({view: 'thresholds', 'threshold-season': year});
}
function createThresholds(canvas) {
  const options = commonOptions();
  options.interaction = {mode: 'index', axis: 'x', intersect: false};
  options.scales = {
    x: {grid: {display: false}, ticks: {maxRotation: 0, autoSkip: true, autoSkipPadding: 20, maxTicksLimit: 11}},
    y: {min: 0, max: 3, grid: {color: color('--line')}, border: {display: false}, ticks: {stepSize: .5}, title: {display: true, text: 'Points per game'}},
  };
  // Every coincident series remains in the tooltip; the selected season's
  // native details always preserve every boundary and adjacent identity.
  options.plugins.tooltip.filter = item => item.parsed.y != null;
  options.plugins.tooltip.callbacks = {
    title: items => {
      const year = items[0]?.label || '';
      const row = thresholdBySeason.get(year);
      return row ? `${year} · ${row.playoffs} playoff places · ${row.bye ? `${row.bye} byes` : 'No byes'}` : year;
    },
    label: item => {
      const value = thresholdBySeason.get(item.label).values[item.datasetIndex];
      return `${item.dataset.hoverLabel}: ${value.cutoff.name} · ${value.ppg.toFixed(3)} PPG`;
    },
  };
  options.onClick = (_, elements, chart) => { if (elements.length) selectThresholdSeason(chart.data.labels[elements[0].index]); };
  options.onHover = (event, elements) => { event.native.target.style.cursor = elements.length ? 'pointer' : ''; };
  const styles = [
    {color: color('--series-1'), pointStyle: 'circle', borderDash: []},
    {color: color('--series-2'), pointStyle: 'rect', borderDash: [8, 4]},
    {color: color('--series-3'), pointStyle: 'rectRot', borderDash: [2, 4]},
    {color: color('--series-4'), pointStyle: 'cross', borderDash: [8, 3, 2, 3]},
  ];
  const chart = new Chart(canvas, {type: 'line', options, data: {
    labels: thresholdYears,
    datasets: styles.map((style, index) => ({
      label: thresholdRecords[0].values[index].label,
      hoverLabel: ['Shield', 'Home game', 'Bye', 'Playoffs'][index],
      data: thresholdYears.map(year => thresholdBySeason.get(year)?.values[index].ppg ?? null),
      pointStyle: style.pointStyle, borderDash: style.borderDash, borderColor: style.color,
      backgroundColor: style.color, pointBackgroundColor: color('--panel'),
      spanGaps: false, borderWidth: 2.5, pointBorderWidth: 2,
      pointRadius: context => thresholdYears[context.dataIndex] === thresholdSelected ? 8 : 5,
      pointHitRadius: 6, pointHoverRadius: 8,
    })),
  }});
  chart.keyboardByIndex = true;
  keyboardAccess(chart, mark => thresholdDescription(chart.data.labels[mark.index]));
  canvas.addEventListener('keydown', event => {
    const mark = chart.getActiveElements()[0];
    if (event.key === 'Enter' && mark) { event.preventDefault(); selectThresholdSeason(chart.data.labels[mark.index]); }
  });
  return chart;
}
function showThresholds(params) {
  const requested = params.get('threshold-season');
  thresholdSelected = thresholdBySeason.has(requested) ? requested : root.dataset.defaultThresholdSeason;
  root.querySelectorAll('[data-threshold-detail]').forEach(panel => { panel.hidden = panel.dataset.thresholdDetail !== thresholdSelected; });
  const seasonSelect = root.querySelector('[data-threshold-season]');
  if (seasonSelect) seasonSelect.value = thresholdSelected;
  root.querySelectorAll('[data-threshold-year]').forEach(link => {
    if (link.dataset.thresholdYear === thresholdSelected) link.setAttribute('aria-current', 'true'); else link.removeAttribute('aria-current');
    const selection = new URLSearchParams(params);
    selection.set('view', 'thresholds'); selection.set('threshold-season', link.dataset.thresholdYear);
    linkTo(link, selection);
  });
  const outcomeKeys = ['shield', 'home', 'bye', 'playoffs'];
  const outcome = outcomeKeys.includes(params.get('threshold-outcome')) ? params.get('threshold-outcome') : 'playoffs';
  const sortKeys = ['season', 'team', 'points', 'played', 'ppg'];
  const sort = sortKeys.includes(params.get('threshold-sort')) ? params.get('threshold-sort') : 'season';
  const order = params.get('threshold-order') === 'asc' ? 'asc' : 'desc';
  const controls = root.querySelector('[data-threshold-controls]');
  controls.elements['threshold-season'].value = thresholdSelected;
  controls.elements['threshold-outcome'].value = outcome;
  controls.elements['threshold-sort'].value = sort;
  controls.elements['threshold-order'].value = order;
  const body = root.querySelector('[data-threshold-table-rows]');
  const rows = [...body.children];
  rows.sort((a, b) => {
    const comparison = sort === 'team' ? a.dataset.team.localeCompare(b.dataset.team)
      : Number(a.dataset[sort]) - Number(b.dataset[sort]);
    return comparison ? comparison * (order === 'asc' ? 1 : -1) : Number(b.dataset.season) - Number(a.dataset.season);
  });
  rows.forEach(row => { row.hidden = row.dataset.outcome !== outcome; });
  body.replaceChildren(...rows);
  root.querySelector('[data-threshold-table-empty]').hidden = rows.some(row => !row.hidden);
  root.querySelector('[data-threshold-table-label]').textContent = {shield: 'Shield', home: 'home playoff game', bye: 'playoff bye', playoffs: 'playoff'}[outcome];
  root.querySelectorAll('[data-threshold-sort]').forEach(link => {
    const key = link.dataset.thresholdSort, selected = key === sort;
    link.parentElement.setAttribute('aria-sort', selected ? (order === 'asc' ? 'ascending' : 'descending') : 'none');
    const selection = new URLSearchParams(params);
    selection.set('view', 'thresholds'); selection.set('threshold-season', thresholdSelected);
    selection.set('threshold-outcome', outcome); selection.set('threshold-sort', key);
    selection.set('threshold-order', selected ? (order === 'asc' ? 'desc' : 'asc') : key === 'team' ? 'asc' : 'desc');
    linkTo(link, selection);
  });
  if (params.has('threshold-outcome') || params.has('threshold-sort')) root.querySelector('[data-threshold-table]').open = true;
  const canvas = root.querySelector('[data-chart="thresholds"]');
  if (!thresholdRecords.length) return;
  const chart = charts.thresholds || (charts.thresholds = createThresholds(canvas));
  chart.resize(); chart.update('none');
}
const thresholdControls = root.querySelector('[data-threshold-controls]');
const changeThresholdOutcome = () => update({view: 'thresholds', 'threshold-outcome': thresholdControls.elements['threshold-outcome'].value});
thresholdControls.addEventListener('change', changeThresholdOutcome);
thresholdControls.addEventListener('submit', event => { event.preventDefault(); changeThresholdOutcome(); });
const thresholdSeasonControls = root.querySelector('[data-threshold-season-controls]');
if (thresholdSeasonControls) {
  const select = thresholdSeasonControls.elements.namedItem('threshold-season');
  select.addEventListener('change', () => selectThresholdSeason(select.value));
  thresholdSeasonControls.addEventListener('submit', event => { event.preventDefault(); selectThresholdSeason(select.value); });
}

export const view = {
  key: 'thresholds',
  draw: showThresholds,
  links: [
    ['[data-panel="thresholds"] a[data-threshold-year], [data-panel="thresholds"] a[data-threshold-sort]', link => update({view: 'thresholds',
      ...picks(link, link.hasAttribute('data-threshold-sort') ? ['threshold-outcome', 'threshold-sort', 'threshold-order'] : ['threshold-season'])})],
  ],
};
