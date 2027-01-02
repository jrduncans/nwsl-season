// Compare teams: what each team did with its passes against its xG, and the ranking by it.
import {T, teamMeasures} from './basis.js';
import {chartFont, charts, clearsPins, color, commonOptions, fitScatterPoints, keyboardAccess, scatterLayout, xgColor} from './charts.js';
import {newElement, teamName} from './elements.js';
import {plotDomain} from './geometry.js';
import {root} from './loaded.js';
import {fixed, percent} from './numbers.js';
import {passMeasures} from './passing.js';
import {drawScatterLogos} from './team-scatter.js';
import {sortedTeams} from './team-values.js';

export const passesLogoToggle = root.querySelector('[data-team-passes-logos]');
const selection = root.querySelector('[data-team-passes-selection]');
const selectionTeams = root.querySelector('[data-team-passes-selection-teams]');
/** As many passes as the opponents. */
const HALF = 50;
const valueText = (row, {field}) => row[field] === null ? 'Unavailable' : percent(row[field]);
const xgText = (row, measure) => {
  const value = row.values[measure.index].expected;
  return value === null ? 'Unavailable' : fixed(value);
};
function describe(chart, index) {
  const row = chart.teamRows[index];
  return [
    `${chart.passMeasure.actual}: ${valueText(row, chart.passMeasure)}`,
    ...[teamMeasures.for, teamMeasures.against].map(measure => `${measure.expected}: ${xgText(row, measure)} per match`),
    `${row.played} played${chart.seasonActive ? ' · In progress' : ''}`,
  ];
}
function clearSelection(chart, update = true) {
  if (!chart) return;
  chart.passesPinnedIndexes = [];
  selection.hidden = true;
  selectionTeams.replaceChildren();
  if (update) chart.update('none');
}
clearsPins(() => clearSelection(charts.teamPasses, Boolean(charts.teamPasses?.passesPinnedIndexes?.length)));
function createTeamPasses(canvas) {
  const options = commonOptions();
  options.layout = scatterLayout();
  options.interaction.mode = 'point';
  options.onClick = (_, elements, chart) => {
    const indexes = elements.map(element => element.index);
    chart.passesPinnedIndexes = indexes;
    selection.hidden = !indexes.length;
    selectionTeams.replaceChildren(...indexes.map(index => {
      const card = newElement('article', undefined, 'explore-scatter-selection-team');
      const heading = newElement('h4'); heading.append(teamName(chart.teamRows[index]));
      card.append(heading, ...describe(chart, index).map(line => newElement('p', line)));
      return card;
    }));
    chart.update('none');
  };
  const axis = {type: 'linear', grid: {color: color('--line')}, border: {display: false}, title: {display: true, text: ''}};
  options.scales = {
    x: {...axis, ticks: {includeBounds: false, maxTicksLimit: 7, callback: value => `${value}%`}},
    y: {...axis, ticks: {includeBounds: false, maxTicksLimit: 6}},
  };
  options.plugins.tooltip.filter = (_, index) => index < 3;
  options.plugins.tooltip.callbacks = {
    title: () => '',
    label: item => [item.chart.teamRows[item.dataIndex].name, ...describe(item.chart, item.dataIndex)],
    footer: items => {
      const count = items[0]?.chart.getActiveElements().length || 0;
      return count > items.length ? `+${count - items.length} more; see the table below the plot` : '';
    },
  };
  options.plugins.datalabels = {
    align: 'top', offset: 8, clamp: true, color: color('--ink'), backgroundColor: color('--panel'),
    borderRadius: 3, padding: 3, font: chartFont('xs'),
    display: context => context.active || (!context.chart.scatterShowLogos && context.chart.passesPinnedIndexes?.includes(context.dataIndex)) ? 'auto' : false,
    formatter: (_, context) => context.chart.teamRows?.[context.dataIndex]?.name || '',
  };
  const isPinned = context => context.chart.passesPinnedIndexes?.includes(context.dataIndex);
  const radius = context => (context.chart.scatterPointRadius || 6) + (isPinned(context) ? 3 : 0);
  const chart = new Chart(canvas, {
    type: 'scatter', options,
    data: {labels: [], datasets: [{
      label: 'Teams', data: [], pointStyle: 'rectRot', backgroundColor: xgColor,
      borderColor: context => color(isPinned(context) ? '--gold' : '--panel'),
      borderWidth: context => isPinned(context) ? 2 : 1.5,
      pointRadius: radius, pointHitRadius: 4, pointHoverRadius: context => (context.chart.scatterPointRadius || 6) + 3,
      pointHoverBorderColor: color('--gold'), pointHoverBorderWidth: 2,
    }]},
    plugins: [{id: 'teamPasses', afterLayout: fitScatterPoints, beforeDatasetsDraw(chart) {
      const {left, right, top, bottom} = chart.chartArea, ctx = chart.ctx;
      const x = chart.scales.x.getPixelForValue(chart.middle), y = chart.scales.y.getPixelForValue(chart.averageXG);
      ctx.save(); ctx.strokeStyle = color('--muted'); ctx.lineWidth = 1.25; ctx.setLineDash([5, 5]);
      ctx.beginPath(); ctx.moveTo(x, top); ctx.lineTo(x, bottom); ctx.moveTo(left, y); ctx.lineTo(right, y); ctx.stroke();
      ctx.restore();
    }, afterDatasetsDraw: drawScatterLogos}, ChartDataLabels],
  });
  chart.passesPinnedIndexes = [];
  chart.scatterShowLogos = passesLogoToggle.checked;
  keyboardAccess(chart, mark => `${chart.teamRows[mark.index].name}. ${describe(chart, mark.index).join('. ')}`);
  return chart;
}
function showRanking(rows, measure) {
  root.querySelector('[data-team-passes-rows]').replaceChildren(...rows.map(row => {
    // The same rank as in Rankings.
    const {rank} = row.rankings[0].find(({label}) => label === measure.actual);
    return tableRow(row, [rank, ...Object.values(passMeasures).map(shown => valueText(row, shown)),
      ...[teamMeasures.for, teamMeasures.against].map(xg => xgText(row, xg))]);
  }));
  root.querySelector('[data-team-passes-order]').textContent = `Ranked by ${measure.actual.toLowerCase()}, highest first.`;
  root.querySelector('[data-team-passes-third-rows]').replaceChildren(...rows.map(row => {
    const all = (row.thirds || []).reduce((sum, third) => sum + third.tried, 0);
    const text = (part, whole) => whole ? percent(100 * part / whole) : 'Unavailable';
    const thirds = row.thirds || Array(3).fill({tried: 0, completed: 0});
    return tableRow(row, [...thirds.map(({tried}) => text(tried, all)), ...thirds.map(({tried, completed}) => text(completed, tried))]);
  }));
}
function tableRow(row, values) {
  const line = newElement('tr'), name = newElement('th');
  name.scope = 'row'; name.append(teamName(row));
  line.append(name, ...values.map(value => newElement('td', value)));
  return line;
}
/** Where the line across the shares is, and what it marks. */
function middleOf(measure, rows) {
  if (measure !== passMeasures.completion) return {middle: HALF, mark: `half of the ${measure === passMeasures.share ? '' : 'final-third '}passes`};
  const [tried, completed] = ['tried', 'completed'].map(count => rows.flatMap(row => row.thirds).reduce((sum, third) => sum + third[count], 0));
  const middle = 100 * completed / tried;
  return {middle, mark: `the league’s pass completion, ${percent(middle)}`};
}
/** `shown` is one of the passMeasures. */
export function showTeamPasses(season, shown, against) {
  const allowed = against === 'allowed', measure = allowed ? teamMeasures.against : teamMeasures.for;
  const ranked = sortedTeams(season.teams, measure, shown.key, 'desc');
  showRanking(ranked, shown);
  const has = row => row[shown.field] !== null && row.values[measure.index].expected !== null;
  const rows = ranked.filter(has), missing = ranked.filter(row => !has(row)).map(row => row.name);
  const xg = T('xG'), empty = rows.length === 0;
  root.querySelector('[data-team-passes-results]').hidden = empty;
  passesLogoToggle.closest('label').hidden = empty;
  const emptyNote = root.querySelector('[data-team-passes-empty]');
  emptyNote.hidden = !empty;
  emptyNote.textContent = `No teams have complete passes and ${xg} for this season yet.`;
  const missingNote = root.querySelector('[data-team-passes-missing]');
  missingNote.hidden = empty || !missing.length;
  missingNote.textContent = `Incomplete passes or ${xg} for ${missing.join(', ')}; these teams have no point.`;
  const note = root.querySelector('[data-team-passes-note]');
  note.textContent = shown.note;
  if (empty) return;
  const played = rows.reduce((sum, row) => sum + row.played, 0);
  const average = rows.reduce((sum, row) => sum + row.totals[measure.index].expected, 0) / played;
  const {middle, mark} = middleOf(shown, rows), more = shown === passMeasures.completion ? 'higher' : 'more';
  const right = shown === passMeasures.completion ? 'more passes completed' : 'a larger share';
  note.textContent = `${shown.note} Right means ${right}; up means ${allowed ? `less ${xg} allowed` : `more ${xg}`}. ` +
    `Dashed lines mark ${mark}, and the average ${measure.expected}, ${fixed(average)} per match.`;
  const canvas = root.querySelector('[data-chart="team-passes"]');
  const chart = charts.teamPasses || (charts.teamPasses = createTeamPasses(canvas));
  clearSelection(chart, false);
  chart.teamRows = rows; chart.seasonActive = season.active; chart.averageXG = average; chart.middle = middle; chart.passMeasure = shown;
  chart.data.labels = rows.map(row => row.name);
  chart.data.datasets[0].data = rows.map(row => ({x: row[shown.field], y: row.values[measure.index].expected}));
  const {x, y} = chart.options.scales;
  Object.assign(x, plotDomain([...rows.map(row => row[shown.field]), middle]));
  // Up is better, as in Scored vs allowed.
  Object.assign(y, plotDomain([...rows.map(row => row.values[measure.index].expected), average]), {reverse: allowed});
  x.title.text = `${shown.actual} · ${more} →`;
  y.title.text = `${measure.expected} per match · ${allowed ? 'less' : 'more'} →`;
  canvas.setAttribute('aria-label', `${season.season} regular season${season.active ? ' (in progress)' : ''}: each team’s ${shown.actual.toLowerCase()} and ${measure.expected} per match. Right means ${right}; up means ${allowed ? 'less' : 'more'} ${measure.expected}.`);
  chart.resize(); chart.update('none');
}
passesLogoToggle.addEventListener('change', () => {
  if (!charts.teamPasses) return;
  charts.teamPasses.scatterShowLogos = passesLogoToggle.checked;
  charts.teamPasses.update('none');
});
root.querySelector('[data-team-passes-clear]').addEventListener('click', () => clearSelection(charts.teamPasses));
