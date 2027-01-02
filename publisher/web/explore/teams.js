// Compare teams, whose scatter plots are in team-scatter.js, team-quadrant.js, and
// team-passes.js.
import {currentParams, linkTo, picks, update, views} from './address.js';
import {T, nonPenalty, scatterMeaning, setPointsNote, tableMeasures, teamMeasures} from './basis.js';
import {canvasFont, charts, color, commonOptions, goalsColor, keyboardAccess, xgColor} from './charts.js';
import {teamName} from './elements.js';
import {gapExtent} from './geometry.js';
import {root} from './loaded.js';
import {fixed, numberText, signed} from './numbers.js';
import {passMeasures} from './passing.js';
import {teamSeasons} from './payloads.js';
import {passesLogoToggle, showTeamPasses} from './team-passes.js';
import {quadrantLogoToggle, showTeamQuadrant} from './team-quadrant.js';
import {clearScatterSelection, createTeamScatter, scatterLogoToggle} from './team-scatter.js';
import {scatterDomain, sortedTeams, teamDescription, teamMetric, teamSortMetric, teamValue} from './team-values.js';

export const teamDisplays = views.get('teams').displays.map(display => display.key);
// Compare teams' chart card controls submit with the Season form; its
// segmented controls are RadioNodeLists.
const teamsPanel = root.querySelector('[data-panel="teams"]');
const teamControls = root.querySelector('[data-team-controls]');
const teamSeason = root.querySelector('[data-team-season]');
const teamMeasure = teamControls.elements.namedItem('measure');
const teamUnits = teamControls.elements.namedItem('units');
const quadrantData = teamControls.elements.namedItem('quadrant-data');
const passesShow = teamControls.elements.namedItem('passes-show');
const passesData = teamControls.elements.namedItem('passes-data');
export function teamLink(changes) {
  const params = currentParams();
  params.set('view', 'teams');
  Object.entries(changes).forEach(([key, value]) => params.set(key, value));
  return params;
}
function teamYAxis(labels) {
  return {offset: true, grid: {color: color('--line'), drawTicks: false}, border: {display: false}, ticks: {autoSkip: false, display: false}, afterFit: scale => {
    scale.width = root.querySelector(labels).offsetWidth;
  }};
}
function alignTeamLabels(chart, selector) {
  root.querySelector(selector).childNodes.forEach((label, index) => {
    label.style.top = `${chart.scales.y.getPixelForValue(index)}px`;
  });
}
function teamGapXAxis(values, units = 'per-match') {
  const extent = gapExtent(values);
  return {min: -extent, max: extent, position: 'top',
    grid: {color: context => context.tick.value === 0 ? color('--muted') : color('--line')},
    border: {display: false},
    ticks: {includeBounds: false, maxTicksLimit: 7, callback: value => signed(value)},
    title: {display: true, text: units === 'total' ? 'Total actual − expected' : 'Actual − expected per match'}};
}
function createTeams(canvas) {
  const options = commonOptions();
  options.indexAxis = 'y';
  options.scales = {
    x: {beginAtZero: true, position: 'top', grace: '10%', grid: {color: color('--line')}, border: {display: false}, ticks: {maxTicksLimit: 5}, title: {display: true, text: 'Per match'}},
    y: teamYAxis('[data-team-labels]'),
  };
  options.plugins.tooltip.callbacks = {
    title: items => items[0] ? items[0].chart.teamRows[items[0].dataIndex].name : '',
    label: item => teamDescription(item.chart, item.dataIndex),
  };
  const chart = new Chart(canvas, {
    type: 'line', options,
    plugins: [{id: 'teamConnectors', afterLayout(chart) {
      alignTeamLabels(chart, '[data-team-labels]');
    }, beforeDatasetsDraw(chart) {
      const actual = chart.getDatasetMeta(0).data, expected = chart.getDatasetMeta(1).data;
      const ctx = chart.ctx;
      ctx.save(); ctx.strokeStyle = color('--muted'); ctx.lineWidth = 2;
      actual.forEach((point, index) => {
        if (point.skip || expected[index]?.skip) return;
        ctx.beginPath(); ctx.moveTo(point.x, point.y); ctx.lineTo(expected[index].x, expected[index].y); ctx.stroke();
      });
      ctx.restore();
    }}],
    data: {labels: [], datasets: [
      {label: 'Actual', backgroundColor: goalsColor, borderColor: goalsColor, pointStyle: 'circle', pointRadius: 4.5},
      {label: 'Expected', backgroundColor: xgColor, borderColor: xgColor, pointStyle: 'rectRot', pointRadius: 6},
    ].map(series => ({...series, data: [], showLine: false, pointHitRadius: 6, pointHoverRadius: 8}))},
  });
  keyboardAccess(chart, mark => `${chart.teamRows[mark.index].name}. ${teamDescription(chart, mark.index).join('. ')}`);
  return chart;
}
function createTeamGap(canvas) {
  const options = commonOptions();
  options.indexAxis = 'y';
  options.scales = {x: teamGapXAxis([]), y: teamYAxis('[data-team-gap-labels]')};
  options.plugins.tooltip.callbacks = {
    title: items => items[0] ? items[0].chart.teamRows[items[0].dataIndex].name : '',
    label: item => teamDescription(item.chart, item.dataIndex),
  };
  const chart = new Chart(canvas, {
    type: 'bar', options,
    plugins: [{id: 'teamGapLabels',
      afterLayout(chart) { alignTeamLabels(chart, '[data-team-gap-labels]'); },
      afterDatasetsDraw(chart) {
        if (!chart.teamRows) return;
        const ctx = chart.ctx, zero = chart.scales.x.getPixelForValue(0);
        ctx.save(); ctx.fillStyle = color('--muted'); ctx.font = canvasFont('xs'); ctx.textBaseline = 'middle';
        chart.teamRows.forEach((row, index) => {
          const gap = teamValue(row, chart.teamMeasure, 'gap', chart.teamUnits);
          if (gap === null || Math.abs(gap) < .005) {
            ctx.fillText(gap === null ? (chart.teamMeasure.index === 3 ? 'xPoints incomplete' : T('xG incomplete')) : '0.00',
              gap === null ? chart.chartArea.left + 8 : zero + 8, chart.scales.y.getPixelForValue(index));
          }
        });
        ctx.restore();
      },
    }],
    data: {labels: [], datasets: [{
      label: 'Actual − expected', data: [], barThickness: 24, borderRadius: 2,
      backgroundColor: context => context.raw > 0 ? goalsColor : context.raw < 0 ? xgColor : color('--muted'),
      hoverBorderColor: color('--gold'), hoverBorderWidth: 2,
    }]},
  });
  keyboardAccess(chart, mark => `${chart.teamRows[mark.index].name}. ${teamDescription(chart, mark.index).join('. ')}`);
  return chart;
}
function showTeams(params) {
  const season = teamSeasons.find(row => row.season === (params.get('season') || root.dataset.defaultTeamSeason));
  teamSeason.value = season?.season || '';
  teamMeasure.value = Object.hasOwn(teamMeasures, params.get('measure')) ? params.get('measure') : 'difference';
  teamUnits.value = params.get('units') === 'total' ? 'total' : 'per-match';
  const units = teamUnits.value;
  const unitLabel = units === 'total' ? 'in total' : 'per match';
  const measure = teamMeasures[teamMeasure.value];
  const isPointsMeasure = measure === teamMeasures.points;
  const rows = season?.teams || [];
  const display = teamDisplays.includes(params.get('display')) ? params.get('display') : teamDisplays[0];
  quadrantData.value = ['goals', 'xg', 'both'].includes(params.get('quadrant-data')) ? params.get('quadrant-data') : 'goals';
  passesShow.value = Object.hasOwn(passMeasures, params.get('passes-show')) ? params.get('passes-show') : 'share';
  passesData.value = params.get('passes-data') === 'allowed' ? 'allowed' : 'xg';
  const columns = [...root.querySelectorAll('[data-team-sort]')].map(link => link.dataset.teamSort);
  const requestedSort = params.get('team-sort');
  const column = columns.includes(requestedSort) ? requestedSort : 'difference-gap';
  const order = params.get('team-order') === 'asc' ? 'asc' : 'desc';
  root.querySelectorAll('[data-team-display]').forEach(link => {
    linkTo(link, teamLink({display: link.dataset.teamDisplay, 'team-sort': column}));
    if (link.dataset.teamDisplay === display) link.setAttribute('aria-current', 'page');
    else link.removeAttribute('aria-current');
  });
  root.querySelector('[data-team-controls] [name="display"]').value = display;
  root.querySelector('[data-team-controls] [name="team-sort"]').value = column;
  root.querySelector('[data-team-controls] [name="team-order"]').value = order;
  // The others show every measure, or ones of their own.
  const oneMeasure = ['chart', 'gap', 'scatter'].includes(display);
  const teamsTitle = root.querySelector('#explore-teams-title');
  // A title that only repeats its sub-tab is for screen readers alone.
  teamsTitle.classList.toggle('visually-hidden', !['gap', 'scatter', 'passes'].includes(display));
  teamsTitle.textContent = display === 'gap'
    ? 'Actual − expected by team'
    : display === 'scatter' ? 'Actual vs expected by team'
    : display === 'quadrant' ? 'Scored vs allowed by team'
    : display === 'passes' ? `${passMeasures[passesShow.value].actual} by team` : 'Actual vs expected';
  teamsPanel.querySelector('[data-segmented="measure"]').hidden = !oneMeasure;
  teamsPanel.querySelector('[data-penalties-selector]').closest('label').hidden = oneMeasure && isPointsMeasure;
  teamsPanel.querySelector('[data-segmented="quadrant-data"]').hidden = display !== 'quadrant';
  scatterLogoToggle.closest('label').hidden = display !== 'scatter';
  quadrantLogoToggle.closest('label').hidden = display !== 'quadrant';
  for (const name of ['passes-show', 'passes-data']) teamsPanel.querySelector(`[data-segmented="${name}"]`).hidden = display !== 'passes';
  passesLogoToggle.closest('label').hidden = display !== 'passes';
  teamsPanel.querySelector('[data-segmented="units"]').hidden = display === 'passes';
  root.querySelector('[data-team-units-note]').textContent =
    `${units === 'total' && display !== 'passes' ? 'Regular-season totals' : 'Per regular-season match'}, from recorded results.${['quadrant', 'passes'].includes(display) ? (season?.active ? ' Season in progress.' : '') : ' Points compare earned points with ASA xPoints from those matches.'}${nonPenalty ? ' Penalty kicks excluded.' : ''}`;
  root.querySelector('[data-team-table-caption]').textContent =
    `${units === 'total' ? 'Totals' : 'Per-match values'}. Gap = actual − expected.`;
  setPointsNote('teams', params);
  root.querySelector('[data-team-plot]').hidden = display !== 'chart';
  root.querySelector('[data-team-gap-plot]').hidden = display !== 'gap';
  root.querySelector('[data-team-scatter-plot]').hidden = display !== 'scatter';
  root.querySelector('[data-team-quadrant-plot]').hidden = display !== 'quadrant';
  root.querySelector('[data-team-passes-plot]').hidden = display !== 'passes';
  root.querySelector('[data-team-table]').hidden = display !== 'table';
  const missingXG = rows.some(row => row.values[0].expected === null);
  const missingXPoints = rows.some(row => row.values[3].expected === null);
  const warningTypes = ['quadrant', 'passes'].includes(display) ? [] : display === 'table'
    ? [missingXG && T('xG'), missingXPoints && 'xPoints'].filter(Boolean)
    : [isPointsMeasure ? missingXPoints && 'xPoints' : missingXG && T('xG')].filter(Boolean);
  const warning = root.querySelector('[data-team-warning]');
  warning.hidden = warningTypes.length === 0;
  warning.textContent = warningTypes.length === 0 ? '' : warningTypes.length === 2
    ? T('Some match xG and xPoints data is missing. Affected comparisons are unavailable.')
    : `Some match ${warningTypes[0]} data is missing. Affected teams have no ${warningTypes[0]} comparison yet.`;
  root.querySelectorAll('[data-team-actual-label]').forEach(label => { label.textContent = measure.actual; });
  root.querySelectorAll('[data-team-xg-label]').forEach(label => { label.textContent = measure.expected; });
  root.querySelector('[data-team-empty]').hidden = rows.length > 0;
  root.querySelector('[data-team-results]').hidden = rows.length === 0;
  root.querySelectorAll('[data-team-sort]').forEach(link => {
    const key = link.dataset.teamSort;
    const selected = key === column;
    link.parentElement.setAttribute('aria-sort', selected ? (order === 'asc' ? 'ascending' : 'descending') : 'none');
    linkTo(link, teamLink({display: 'table', 'team-sort': key, 'team-order': selected ? (order === 'asc' ? 'desc' : 'asc') : key === 'name' ? 'asc' : 'desc'}));
  });
  const body = root.querySelector('[data-team-rows]');
  const tableSort = teamSortMetric(column);
  body.replaceChildren(...sortedTeams(rows, tableSort.measure, tableSort.column, order, units).map(row => {
    const tr = document.createElement('tr');
    const values = [row.name, row.played];
    tableMeasures.forEach(metric => {
      const value = teamMetric(row, metric, units);
      values.push(units === 'total' ? numberText(value.actual) : fixed(value.actual), value.expected === null ? 'Unavailable' : fixed(value.expected),
        value.expected === null ? 'Unavailable' : signed(value.actual - value.expected));
    });
    values.forEach((value, index) => {
      const cell = document.createElement(index === 0 ? 'th' : 'td');
      if (index === 0) { cell.scope = 'row'; cell.append(teamName(row)); }
      else if (index >= 4 && (index - 4) % 3 === 0) { const gap = document.createElement('strong'); gap.textContent = value; cell.append(gap); }
      else cell.textContent = value;
      tr.append(cell);
    });
    return tr;
  }));
  if (!rows.length) return;
  if (display === 'quadrant') { showTeamQuadrant(season, units, quadrantData.value); return; }
  if (display === 'passes') { showTeamPasses(season, passMeasures[passesShow.value], passesData.value); return; }
  if (display === 'gap') {
    const gapRows = sortedTeams(rows, measure, 'gap', measure.index === 1 ? 'asc' : 'desc', units);
    const gapValues = gapRows.map(row => teamValue(row, measure, 'gap', units));
    const gapEmpty = gapValues.every(value => value === null);
    const missingNames = gapRows.filter((_, index) => gapValues[index] === null).map(row => row.name);
    const missingNote = root.querySelector('[data-team-gap-missing]');
    missingNote.hidden = gapEmpty || missingNames.length === 0;
    missingNote.textContent = missingNames.length ? `Incomplete ${measure.expected} for ${missingNames.join(', ')}; these teams have no gap bar.` : '';
    root.querySelector('[data-team-gap-empty]').textContent = `No teams have complete ${measure.expected} for this measure yet.`;
    root.querySelector('[data-team-gap-empty]').hidden = !gapEmpty;
    root.querySelector('[data-team-gap-legend]').hidden = gapEmpty;
    root.querySelector('[data-team-gap-note]').hidden = gapEmpty;
    root.querySelector('[data-team-gap-chart-wrap]').hidden = gapEmpty;
    root.querySelector('[data-team-gap-hint]').hidden = gapEmpty;
    root.querySelector('[data-team-gap-note]').textContent = measure.index === 1
      ? T(`Bars show goals allowed minus xG allowed ${unitLabel}, from most negative to most positive. Negative means fewer goals conceded than expected.`)
      : `Bars show ${measure.actual.toLowerCase()} minus ${measure.expected} ${unitLabel}, from largest positive gap to largest negative gap.`;
    if (gapEmpty) return;
    const canvas = root.querySelector('[data-chart="team-gap"]');
    canvas.parentElement.style.height = `${gapRows.length * 48 + 70}px`;
    root.querySelector('[data-team-gap-labels]').replaceChildren(...gapRows.map(teamName));
    const chart = charts.teamGap || (charts.teamGap = createTeamGap(canvas));
    chart.teamRows = gapRows; chart.teamMeasure = measure; chart.teamUnits = units;
    chart.data.labels = gapRows.map(row => row.name);
    chart.data.datasets[0].data = gapValues;
    chart.options.scales.x = teamGapXAxis(gapValues.filter(value => value !== null), units);
    canvas.setAttribute('aria-label', `${season.season} regular season: ${measure.actual} minus ${measure.expected} ${unitLabel} per team, sorted by gap`);
    chart.resize(); chart.update('none');
    return;
  }
  if (display === 'scatter') {
    root.querySelector('[data-team-scatter-note]').textContent =
      `One dot per team. Dashed line: actual matches expected. ${scatterMeaning[teamMeasure.value]} ` +
      'Farther from the line means a larger gap.';
    const scatterRows = sortedTeams(rows, measure, 'expected', 'asc', units)
      .filter(row => row.values[measure.index].expected !== null);
    const missingNames = rows.filter(row => row.values[measure.index].expected === null).map(row => row.name);
    const scatterEmpty = scatterRows.length === 0;
    scatterLogoToggle.closest('label').hidden = scatterEmpty;
    const missingNote = root.querySelector('[data-team-scatter-missing]');
    missingNote.hidden = scatterEmpty || missingNames.length === 0;
    missingNote.textContent = missingNames.length ? `Incomplete ${measure.expected} for ${missingNames.join(', ')}; these teams have no point.` : '';
    root.querySelector('[data-team-scatter-empty]').textContent = `No teams have complete ${measure.expected} for this measure yet.`;
    root.querySelector('[data-team-scatter-empty]').hidden = !scatterEmpty;
    root.querySelector('[data-team-scatter-legend]').hidden = scatterEmpty;
    root.querySelector('[data-team-scatter-note]').hidden = scatterEmpty;
    root.querySelector('[data-team-scatter-chart-wrap]').hidden = scatterEmpty;
    root.querySelector('[data-team-scatter-hint]').hidden = scatterEmpty;
    if (scatterEmpty) return;
    const canvas = root.querySelector('[data-chart="team-scatter"]');
    const chart = charts.teamScatter || (charts.teamScatter = createTeamScatter(canvas));
    const domain = scatterDomain(scatterRows, measure, units);
    clearScatterSelection(chart, false);
    chart.teamRows = scatterRows; chart.teamMeasure = measure; chart.teamUnits = units;
    chart.data.labels = scatterRows.map(row => row.name);
    chart.data.datasets[0].data = scatterRows.map(row => ({
      x: teamMetric(row, measure, units).expected, y: teamMetric(row, measure, units).actual,
    }));
    chart.data.datasets[0].backgroundColor = scatterRows.map(row => {
      const gap = teamValue(row, measure, 'gap', units);
      return gap > .005 ? goalsColor : gap < -.005 ? xgColor : color('--muted');
    });
    chart.options.scales.x.min = chart.options.scales.y.min = domain.min;
    chart.options.scales.x.max = chart.options.scales.y.max = domain.max;
    chart.options.scales.x.title.text = `${measure.expected} ${unitLabel}`;
    chart.options.scales.y.title.text = `${measure.actual} ${unitLabel}`;
    canvas.setAttribute('aria-label', `${season.season} regular season: ${measure.actual} versus ${measure.expected} ${unitLabel} per team. Dashed line means actual equals expected.`);
    chart.resize(); chart.update();
    return;
  }
  if (display !== 'chart') return;
  const chartRows = sortedTeams(rows, measure, 'actual', measure.index === 1 ? 'asc' : 'desc', units);
  const canvas = root.querySelector('[data-chart="teams"]');
  canvas.parentElement.style.height = `${chartRows.length * 48 + 70}px`;
  root.querySelector('[data-team-labels]').replaceChildren(...chartRows.map(teamName));
  const chart = charts.teams || (charts.teams = createTeams(canvas));
  chart.teamRows = chartRows; chart.teamMeasure = measure; chart.teamUnits = units;
  chart.data.labels = chartRows.map(row => row.name);
  chart.data.datasets[0].data = chartRows.map(row => teamMetric(row, measure, units).actual);
  chart.data.datasets[1].data = chartRows.map(row => teamMetric(row, measure, units).expected);
  chart.data.datasets[0].label = measure.actual;
  chart.data.datasets[1].label = measure.expected;
  chart.options.scales.x.title.text = units === 'total' ? 'Total' : 'Per match';
  canvas.setAttribute('aria-label', `${season.season} regular season: ${measure.actual} and ${measure.expected} ${unitLabel} per team`);
  chart.resize(); chart.update('none');
}
teamControls.addEventListener('submit', event => {
  event.preventDefault(); update({season: teamSeason.value, measure: teamMeasure.value, units: teamUnits.value, 'quadrant-data': quadrantData.value, 'passes-show': passesShow.value, 'passes-data': passesData.value});
});
// The chart card's controls sit outside the form but belong to it. A new
// measure keeps the sort on the same column of the new measure.
teamsPanel.addEventListener('change', event => {
  if (event.target.form !== teamControls) return;
  const changes = {[event.target.name]: event.target.value};
  if (event.target.name === 'measure') changes['team-sort'] = teamControls.elements.namedItem('team-sort').value;
  update(changes);
});

export const view = {
  key: 'teams',
  draw: showTeams,
  links: [
    ['[data-team-display], [data-team-sort]', link => update({view: 'teams',
      ...picks(link, link.hasAttribute('data-team-sort') ? ['display', 'team-sort', 'team-order'] : ['display'])})],
  ],
};
