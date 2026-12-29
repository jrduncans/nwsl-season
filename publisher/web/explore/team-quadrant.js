// Compare teams: scored against allowed.
import {T, teamMeasures} from './basis.js';
import {canvasFont, chartFont, charts, clearsPins, color, commonOptions, fitScatterPoints, goalsColor, keyboardAccess, scatterLayout, xgColor} from './charts.js';
import {teamName} from './elements.js';
import {plotDomain} from './geometry.js';
import {root} from './loaded.js';
import {fixed} from './numbers.js';
import {drawScatterLogos} from './team-scatter.js';
import {sortedTeams} from './team-values.js';

export const quadrantLogoToggle = root.querySelector('[data-team-quadrant-logos]');
function quadrantPoint(row, expected, units) {
  const values = units === 'total' ? row.totals : row.values;
  const key = expected ? 'expected' : 'actual';
  if (values[0][key] === null || values[1][key] === null) return null;
  return {x: values[1][key], y: values[0][key]};
}
function quadrantAverage(rows, expected, units) {
  // Rates weight by appearances; totals compare the mean team total.
  const covered = rows.filter(row => quadrantPoint(row, expected, units) !== null);
  const denominator = covered.reduce((sum, row) => sum + (units === 'total' ? 1 : row.played), 0);
  if (!denominator) return null;
  return covered.reduce((sum, row) => {
    const point = quadrantPoint(row, expected, 'total');
    return {x: sum.x + point.x / denominator, y: sum.y + point.y / denominator};
  }, {x: 0, y: 0});
}
function quadrantDescription(chart, index) {
  const row = chart.teamRows[index], suffix = chart.teamUnits === 'total' ? ' total' : ' per match';
  return [false, true].map(expected => {
    const point = quadrantPoint(row, expected, chart.teamUnits), label = expected ? T('xG') : T('Goals');
    return point ? `${label} scored: ${fixed(point.y)} · allowed: ${fixed(point.x)}${suffix}` : T('xG unavailable (incomplete coverage)');
  }).concat(`${row.played} played${chart.quadrantActive ? ' · In progress' : ''}`);
}
function clearQuadrantSelection(chart, update = true) {
  if (!chart) return;
  chart.quadrantPinnedIndexes = [];
  root.querySelector('[data-team-quadrant-selection]').hidden = true;
  root.querySelector('[data-team-quadrant-selection-teams]').replaceChildren();
  if (update) chart.update('none');
}
clearsPins(() => clearQuadrantSelection(charts.teamQuadrant, Boolean(charts.teamQuadrant?.quadrantPinnedIndexes?.length)));
function createTeamQuadrant(canvas) {
  const options = commonOptions();
  options.layout = scatterLayout(34, 34);
  options.interaction.mode = 'point';
  options.onClick = (_, elements, chart) => {
    const indexes = [...new Set(elements.map(element => element.index))];
    clearQuadrantSelection(chart, false);
    chart.quadrantPinnedIndexes = indexes;
    root.querySelector('[data-team-quadrant-selection]').hidden = !indexes.length;
    root.querySelector('[data-team-quadrant-selection-teams]').replaceChildren(...indexes.map(index => {
      const card = document.createElement('article'); card.className = 'explore-scatter-selection-team';
      const heading = document.createElement('h4'); heading.append(teamName(chart.teamRows[index])); card.append(heading);
      quadrantDescription(chart, index).forEach(line => { const p = document.createElement('p'); p.textContent = line; card.append(p); });
      return card;
    }));
    chart.update('none');
  };
  options.scales = Object.fromEntries(['x', 'y'].map(axis => [axis, {
    type: 'linear', reverse: axis === 'x', grid: {color: color('--line')}, border: {display: false},
    ticks: {includeBounds: false, maxTicksLimit: 5}, title: {display: true, text: ''},
    // The y labels reserve room for a per-match rate like "1.5", so the
    // plot does not shift when Values switches to whole-number totals.
    ...(axis === 'y' && {afterFit: scale => {
      const ctx = scale.ctx;
      ctx.save();
      ctx.font = Chart.helpers.toFont(scale.options.ticks.font).string;
      const widest = Math.max(0, ...scale.ticks.map(tick => ctx.measureText(String(tick.label)).width));
      scale.width += Math.max(0, ctx.measureText('0.0').width - widest);
      ctx.restore();
    }}),
  }]));
  options.plugins.tooltip.filter = (_, index) => index < 2;
  options.plugins.tooltip.callbacks = {
    title: () => '',
    label: item => [`${item.chart.teamRows[item.dataIndex].name} · ${item.dataset.label}`, ...quadrantDescription(item.chart, item.dataIndex)],
    footer: items => {
      const count = items[0]?.chart.getActiveElements().length || 0;
      return count > items.length ? '+ More overlapping points; click for all details or use arrow keys' : '';
    },
  };
  options.plugins.datalabels = {
    align: 'top', offset: 8, clamp: true, color: color('--ink'), backgroundColor: color('--panel'),
    borderRadius: 3, padding: 3, font: chartFont('xs'),
    display: context => context.active || (!context.chart.scatterShowLogos && context.chart.quadrantPinnedIndexes?.includes(context.dataIndex)) ? 'auto' : false,
    formatter: (_, context) => context.chart.teamRows?.[context.dataIndex]?.name || '',
  };
  const chart = new Chart(canvas, {
    type: 'scatter', options, data: {labels: [], datasets: [
      {label: T('Goals'), pointStyle: 'circle', backgroundColor: goalsColor},
      {label: T('xG'), pointStyle: 'rectRot', backgroundColor: xgColor},
    ].map(series => ({...series, data: [], borderColor: color('--panel'), borderWidth: 1.5,
      pointRadius: context => context.chart.scatterPointRadius || 6, pointHitRadius: 4,
      pointHoverRadius: context => (context.chart.scatterPointRadius || 6) + 3,
      pointHoverBorderColor: color('--gold'), pointHoverBorderWidth: 2}))},
    plugins: [{id: 'teamQuadrants', afterLayout: fitScatterPoints, beforeDatasetsDraw(chart) {
      const average = chart.quadrantAverage;
      if (!average) return;
      const {left, right, top, bottom} = chart.chartArea;
      const x = chart.scales.x.getPixelForValue(average.x), y = chart.scales.y.getPixelForValue(average.y), ctx = chart.ctx;
      ctx.save();
      ctx.fillStyle = color('--quadrant-actual'); ctx.fillRect(x, top, right - x, y - top);
      ctx.fillStyle = color('--quadrant-expected'); ctx.fillRect(left, y, x - left, bottom - y);
      ctx.strokeStyle = color('--muted'); ctx.lineWidth = 1.25; ctx.setLineDash([5, 5]);
      ctx.beginPath(); ctx.moveTo(x, top); ctx.lineTo(x, bottom); ctx.moveTo(left, y); ctx.lineTo(right, y); ctx.stroke();
      ctx.setLineDash([]); ctx.fillStyle = color('--muted'); ctx.font = canvasFont('xs');
      for (const [align, px, allowance] of [['left', left + 6, 'More allowed'], ['right', right - 6, 'Fewer allowed']]) {
        ctx.textAlign = align;
        // On narrow plots, the direction note and axis titles already explain
        // the upper corners; leave the centered Goals/xG key unobstructed.
        if (chart.width >= 480) {
          ctx.fillText('More scored', px, top - 22); ctx.fillText(allowance, px, top - 8);
        }
        ctx.fillText('Fewer scored', px, chart.height - 22); ctx.fillText(allowance, px, chart.height - 8);
      }
      if (chart.isDatasetVisible(0) && chart.isDatasetVisible(1)) {
        chart.teamRows.forEach((_, index) => {
          const actual = chart.getDatasetMeta(0).data[index], expected = chart.getDatasetMeta(1).data[index];
          if (!actual || !expected || actual.skip || expected.skip) return;
          const selected = chart.quadrantPinnedIndexes?.includes(index) || chart.getActiveElements().some(mark => mark.index === index);
          ctx.strokeStyle = selected ? color('--gold') : color('--muted'); ctx.globalAlpha = selected ? 1 : .4; ctx.lineWidth = selected ? 2.5 : 1;
          ctx.beginPath(); ctx.moveTo(expected.x, expected.y); ctx.lineTo(actual.x, actual.y); ctx.stroke();
        });
      }
      ctx.restore();
    }, afterDatasetsDraw: drawScatterLogos}, ChartDataLabels],
  });
  chart.quadrantPinnedIndexes = [];
  chart.scatterShowLogos = quadrantLogoToggle.checked;
  keyboardAccess(chart, mark => `${chart.teamRows[mark.index].name} · ${chart.data.datasets[mark.datasetIndex].label}. ${quadrantDescription(chart, mark.index).join('. ')}`);
  return chart;
}
export function showTeamQuadrant(season, units, mode) {
  const rows = sortedTeams(season.teams, teamMeasures.for, 'name', 'asc', units);
  const expectedOnly = mode === 'xg';
  const points = rows.flatMap(row => [
    ...(expectedOnly ? [] : [quadrantPoint(row, false, units)]),
    ...(mode === 'goals' ? [] : [quadrantPoint(row, true, units)]),
  ].filter(Boolean));
  const empty = points.length === 0;
  for (const selector of ['chart-wrap', 'legend', 'logo-control', 'hint']) root.querySelector(`[data-team-quadrant-${selector}]`).hidden = empty;
  root.querySelector('[data-team-quadrant-empty]').hidden = !empty;
  root.querySelector('[data-team-quadrant-average]').hidden = empty;
  root.querySelector('[data-quadrant-goals-key]').hidden = expectedOnly;
  root.querySelector('[data-quadrant-xg-key]').hidden = mode === 'goals';
  root.querySelector('[data-quadrant-connection-key]').hidden = mode !== 'both';
  const missing = rows.filter(row => quadrantPoint(row, true, units) === null).map(row => row.name);
  const note = root.querySelector('[data-team-quadrant-missing]');
  note.hidden = mode === 'goals' || !missing.length;
  note.textContent = T(`Incomplete xG for ${missing.join(', ')}; ${expectedOnly ? 'these teams have no xG point' : 'their goals remain visible, without an xG point or connecting line'}.`);
  if (empty) return;
  const canvas = root.querySelector('[data-chart="team-quadrant"]');
  const chart = charts.teamQuadrant || (charts.teamQuadrant = createTeamQuadrant(canvas));
  clearQuadrantSelection(chart, false);
  chart.teamRows = rows; chart.teamUnits = units; chart.quadrantActive = season.active;
  chart.quadrantAverage = quadrantAverage(rows, expectedOnly, units);
  chart.data.labels = rows.map(row => row.name);
  chart.data.datasets.forEach((series, index) => {
    // Scatter object parsing requires an object even for an unavailable mark.
    series.data = rows.map(row => quadrantPoint(row, index === 1, units) ?? {x: null, y: null});
    chart.setDatasetVisibility(index, index === 0 ? !expectedOnly : mode !== 'goals');
  });
  const average = chart.quadrantAverage, suffix = units === 'total' ? 'in total' : 'per match';
  const domain = plotDomain([...points.flatMap(point => [point.x, point.y]), average.x, average.y]);
  for (const axis of ['x', 'y']) {
    chart.options.scales[axis].min = domain.min;
    chart.options.scales[axis].max = domain.max;
  }
  const label = T(expectedOnly ? 'xG' : mode === 'both' ? 'Goals / xG' : 'Goals');
  chart.options.scales.x.title.text = `${label} allowed ${suffix} · fewer →`;
  chart.options.scales.y.title.text = `${label} scored ${suffix} · more →`;
  root.querySelector('[data-team-quadrant-average]').textContent =
    T(`Dashed lines: ${expectedOnly ? 'covered teams’ xG' : 'league goals'} average — ${fixed(average.y)} scored, ${fixed(average.x)} allowed ${suffix}. ` +
    (units === 'total' ? 'Average team totals; teams may have played different numbers of matches.' : 'Weighted by played matches.') +
    (mode === 'both' ? ' Both series use the goals average as a shared reference.' : ''));
  canvas.setAttribute('aria-label', T(`${season.season} regular season${season.active ? ' (in progress)' : ''}: ${label} scored versus allowed ${suffix}. Up means more scored; right means fewer allowed. Dashed lines show ${expectedOnly ? 'covered teams’ xG' : 'league goals'} averages.`));
  chart.resize(); chart.update('none');
}
quadrantLogoToggle.addEventListener('change', () => {
  if (!charts.teamQuadrant) return;
  charts.teamQuadrant.scatterShowLogos = quadrantLogoToggle.checked;
  charts.teamQuadrant.update('none');
});
root.querySelector('[data-team-quadrant-clear]').addEventListener('click', () => clearQuadrantSelection(charts.teamQuadrant));
