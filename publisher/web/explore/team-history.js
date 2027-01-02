// Season by season: one team's seasons.
import {linkTo, picks, update} from './address.js';
import {T, setPointsNote, teamMeasures} from './basis.js';
import {canvasFont, charts, color, wrapTooltip} from './charts.js';
import {teamName} from './elements.js';
import {steppedAxis} from './geometry.js';
import {tableLabel} from './labels.js';
import {root} from './loaded.js';
import {fixed, ordinal, percent} from './numbers.js';
import {passMeasures} from './passing.js';
import {historyContextData, teamSeasons} from './payloads.js';
import {teamSortMetric, teamValue} from './team-values.js';
import {createTrend, setTrendData, trendYAxis} from './trend-lines.js';

// The Season by season chart card's controls submit with the form above it;
// its segmented controls are RadioNodeLists.
const historyPanel = root.querySelector('[data-panel="team-history"]');
const historyControls = root.querySelector('[data-team-history-controls]');
const historySeries = historyControls.elements.namedItem('series');
const historyContext = root.querySelector('[data-history-context]');
const historyTeam = root.querySelector('[data-history-team]');
const historyMeasure = historyControls.elements.namedItem('measure');
// What a team did with its passes is one series, where the others have goals or points and
// what was expected.
const measureNamed = name => passMeasures[name] || teamMeasures[name] || teamMeasures.difference;
const contextOf = measure => measure.isPassing ? {goals: measure.context} : historyContextData[measure.index];
const valueOf = (team, measure, expected) => measure.isPassing ? team[measure.field]
  : team.values[measure.index][expected ? 'expected' : 'actual'];
const rateText = (value, measure) => measure.isPassing ? percent(value) : `${fixed(value)} per match`;
function sortedTeamHistory(rows, params) {
  const links = [...root.querySelectorAll('[data-history-sort]')];
  const column = links.some(link => link.dataset.historySort === params.get('history-sort')) ? params.get('history-sort') : 'season';
  const order = params.get('history-order') === 'asc' ? 'asc' : 'desc';
  root.querySelector('[name="history-sort"]').value = column;
  root.querySelector('[name="history-order"]').value = order;
  root.querySelector('[data-history-values]').open = params.has('history-sort') || params.has('history-order');
  links.forEach(link => {
    const key = link.dataset.historySort, selected = key === column;
    link.parentElement.setAttribute('aria-sort', selected ? (order === 'asc' ? 'ascending' : 'descending') : 'none');
    const selection = new URLSearchParams(params);
    selection.set('view', 'team-history'); selection.set('team', historyTeam.value);
    selection.set('history-sort', key); selection.set('history-order', selected && order === 'desc' ? 'asc' : 'desc');
    linkTo(link, selection);
  });
  const metric = teamSortMetric(column);
  return [...rows].sort((a, b) => {
    const x = column === 'season' ? Number(a.season) : teamValue(a, metric.measure, metric.column);
    const y = column === 'season' ? Number(b.season) : teamValue(b, metric.measure, metric.column);
    if (x === null || y === null) {
      if (x !== y) return (x === null) - (y === null);
    } else if (x !== y) {
      return (x - y) * (order === 'asc' ? 1 : -1);
    }
    return Number(b.season) - Number(a.season);
  });
}
function contextHolderLines(bound, limit = Infinity) {
  if (!bound) return ['Unavailable'];
  const lines = bound.holders.slice(0, limit).map(holder => `${holder.name} · ${holder.season} · ${holder.played} played`);
  if (bound.holders.length > limit) lines.push(`+${bound.holders.length - limit} tied; see League records and season context below`);
  return lines;
}
// Every team's rate in each season with league context, ranked unrounded as
// the page's details rank them: ties share a rank; lower is better for Allowed.
function historyLeagueRates(series, measure, expected, teamID) {
  const ranges = new Map(series.seasons.filter(row => row.low && row.high).map(row => [row.season, row]));
  return new Map(teamSeasons.filter(season => ranges.has(season.season)).map(season => {
    const values = (season.teams || []).map(team => valueOf(team, measure, expected));
    const teams = (season.teams || []).map((team, index) => {
      const own = values[index], better = values.filter(value => measure.index === 1 ? value < own : value > own).length;
      const tied = values.some((value, other) => other !== index && value === own);
      return {id: team.id, name: team.name, played: team.played, value: own, rank: `${tied ? 'Tied ' : ''}${ordinal(better + 1)} of ${values.length}`};
    });
    return [season.season, {teams, rank: teams.find(team => team.id === teamID)?.rank ?? null}];
  }));
}
function playoffLineLines(line) {
  return [`Last in: ${line.lastIn.name} · ${line.lastIn.played} played`,
    `First out: ${line.firstOut.name} · ${line.firstOut.played} played`];
}
function historyInspection(chart, mark, compact = false) {
  const dataset = chart.data.datasets[mark.datasetIndex];
  // League dots are not one per season, so each carries its own year.
  const year = dataset.contextKind === 'league' ? dataset.data[mark.index].x : chart.data.labels[mark.index];
  const series = chart.contextSeries, row = chart.historyRows.find(row => row.season === year);
  const season = series?.seasons.find(row => row.season === year);
  const kind = dataset.contextKind, text = value => rateText(value, chart.historyMeasure);
  if (kind?.startsWith('record-')) {
    const side = kind.slice(7), bound = series[side];
    const label = series.low.value === series.high.value ? 'high and low' : side;
    return {title: `Record ${label} · ${series.label}`, lines: [
      text(bound.value), `Completed seasons since ${series.since}`,
      ...contextHolderLines(bound, compact ? 4 : Infinity),
    ]};
  }
  const when = `${year}${season?.active || row?.active ? ' (in progress)' : ''}`;
  if (kind === 'league') {
    // Teams tied on a value share one dot.
    const point = dataset.data[mark.index], value = text(point.y);
    return {title: `${when} · ${point.rank}`, lines: point.teams.length === 1
      ? [point.teams[0].name, `${value} · ${point.teams[0].played} played`]
      : [value, ...point.teams.map(team => `${team.name} · ${team.played} played`)]};
  }
  if (kind === 'playoff-line') {
    const line = season.playoffLine;
    return {title: `${when} playoff line · ${line.places} places`, lines: [`${fixed(line.value)} per match`, ...playoffLineLines(line)]};
  }
  const value = text(dataset.data[mark.index]);
  // With context, the rank leads and the other league marks carry their own detail.
  if (series) {
    const rank = chart.leagueRates?.get(year)?.rank;
    return {title: rank ? `${when} · ${rank}` : when, lines: [value, `${row.played} played`]};
  }
  return {title: `${when} · ${dataset.label}`, lines: [`${chart.historyName}: ${value}`, `${row.played} played`]};
}
function historyDescription(chart, mark) {
  const inspection = historyInspection(chart, mark);
  return `${inspection.title}. ${inspection.lines.join('. ')}`;
}
// The selected team's marks win any overlap with league dots or a playoff
// tick, with a larger reach, so they stay easy to hit on a phone.
const historyTeamReach = 12, historyContextReach = 6, historyTickSlack = 2;
Chart.Interaction.modes.historyContext = (chart, event) => {
  const hits = [];
  chart.data.datasets.forEach((dataset, datasetIndex) => {
    if (!chart.isDatasetVisible(datasetIndex) || dataset.contextKind?.startsWith('record-')) return;
    chart.getDatasetMeta(datasetIndex).data.forEach((element, index) => {
      if (element.skip || dataset.data[index] == null) return;
      const dx = Math.abs(element.x - event.x), dy = Math.abs(element.y - event.y);
      const distance = dataset.contextKind === 'playoff-line'
        ? (dx <= historyTickHalf(chart) + historyTickSlack ? dy : Infinity)
        : Math.hypot(dx, dy);
      if (distance <= (dataset.contextKind ? historyContextReach : historyTeamReach)) hits.push({element, datasetIndex, index, distance, team: !dataset.contextKind});
    });
  });
  const team = hits.filter(hit => hit.team), pool = team.length ? team : hits;
  pool.sort((a, b) => a.distance - b.distance);
  return pool.slice(0, 1).map(({element, datasetIndex, index}) => ({element, datasetIndex, index}));
};
function historyTickHalf(chart) {
  return Math.min(10, chart.scales.x.width / Math.max(1, chart.data.labels.length) * .35);
}
const historyContextPlugin = {
  id: 'historyContext',
  afterEvent(chart, args) {
    if (args.replay || !chart.contextSeries || !['mousemove', 'click', 'touchstart', 'touchmove'].includes(args.event.type)) return;
    const {x, y} = args.event, area = chart.chartArea;
    if (x < area.left || x > area.right || y < area.top || y > area.bottom) return;
    // Record lines can be inspected between year marks. Any team mark, league
    // dot or playoff tick under the pointer takes precedence.
    if (chart.getActiveElements().some(mark => !chart.data.datasets[mark.datasetIndex].contextKind?.startsWith('record-'))) return;
    const targets = chart.data.datasets.flatMap((dataset, datasetIndex) => {
      if (!dataset.contextKind?.startsWith('record-') || dataset.data[0] === null) return [];
      const distance = Math.abs(chart.scales.y.getPixelForValue(dataset.data[0]) - y);
      return distance <= 6 ? [{datasetIndex, distance}] : [];
    }).sort((a, b) => a.distance - b.distance);
    if (!targets.length) return;
    const index = Math.max(0, Math.min(chart.data.labels.length - 1, Math.round(chart.scales.x.getValueForPixel(x))));
    const active = [{datasetIndex: targets[0].datasetIndex, index}];
    chart.setActiveElements(active);
    chart.tooltip.setActiveElements(active, {x, y});
    args.changed = true;
  },
  // The Points playoff line is a short dashed tick under every mark. Its
  // dataset draws nothing and only gives the tick a hover.
  beforeDatasetsDraw(chart) {
    const index = chart.data.datasets.findIndex(dataset => dataset.contextKind === 'playoff-line');
    if (index < 0) return;
    const {ctx} = chart, half = historyTickHalf(chart);
    ctx.save(); ctx.strokeStyle = color('--ink'); ctx.lineWidth = 2; ctx.setLineDash([3, 2]);
    chart.getDatasetMeta(index).data.forEach((element, point) => {
      if (chart.data.datasets[index].data[point] == null) return;
      ctx.beginPath(); ctx.moveTo(element.x - half, element.y); ctx.lineTo(element.x + half, element.y); ctx.stroke();
    });
    ctx.restore();
  },
  afterDatasetsDraw(chart) {
    const series = chart.contextSeries;
    if (!series?.low) return;
    const {ctx, chartArea: area} = chart;
    const short = value => chart.historyMeasure.isPassing ? percent(value) : fixed(value);
    ctx.save(); ctx.font = canvasFont('xs'); ctx.textAlign = 'right';
    const equal = series.low.value === series.high.value;
    const close = !equal && Math.abs(chart.scales.y.getPixelForValue(series.low.value)
      - chart.scales.y.getPixelForValue(series.high.value)) < 22;
    for (const side of equal ? ['high'] : ['high', 'low']) {
      const bound = series[side], label = series.low.value === series.high.value ? 'high/low' : side;
      const y = chart.scales.y.getPixelForValue(bound.value) - 7;
      // Draw the full width even for a team with only one eligible season.
      ctx.strokeStyle = color('--muted'); ctx.lineWidth = 1.5; ctx.setLineDash([2, 5]);
      ctx.beginPath(); ctx.moveTo(area.left, y + 7); ctx.lineTo(area.right, y + 7); ctx.stroke();
      if (close) continue;
      const text = `Record ${label} ${short(bound.value)}`;
      ctx.fillStyle = color('--paper'); ctx.fillRect(area.right - ctx.measureText(text).width - 7, y - 12, ctx.measureText(text).width + 8, 16);
      ctx.fillStyle = color('--muted'); ctx.fillText(text, area.right - 3, y);
    }
    if (close) {
      const text = `Record range ${short(series.low.value)}–${short(series.high.value)}`;
      const y = (chart.scales.y.getPixelForValue(series.low.value)
        + chart.scales.y.getPixelForValue(series.high.value)) / 2 - 7;
      ctx.fillStyle = color('--paper'); ctx.fillRect(area.right - ctx.measureText(text).width - 7, y - 12, ctx.measureText(text).width + 8, 16);
      ctx.fillStyle = color('--muted'); ctx.fillText(text, area.right - 3, y);
    }
    ctx.restore();
  },
};
function historyContextDatasets(chart, series) {
  const neutral = color('--muted'), team = chart.historyRows[0].id;
  // One faint dot per value, so teams tied on it share the dot and its tooltip.
  // The selected team's own mark stands in for its dot.
  const dots = chart.data.labels.flatMap(year => {
    const groups = new Map();
    for (const entry of chart.leagueRates.get(year)?.teams || []) {
      if (entry.id === team) continue;
      if (!groups.has(entry.value)) groups.set(entry.value, {x: year, y: entry.value, rank: entry.rank, teams: []});
      groups.get(entry.value).teams.push(entry);
    }
    return [...groups.values()];
  });
  const lines = new Map(series.seasons.filter(row => row.playoffLine).map(row => [row.season, row.playoffLine.value]));
  return [{
    label: 'Every team that season', contextKind: 'league', keyboardSkip: true, data: dots,
    showLine: false, pointRadius: 2.5, pointHoverRadius: 4, pointHitRadius: 0, pointBorderWidth: 0,
    pointBackgroundColor: `${neutral}66`, pointHoverBackgroundColor: color('--ink'), order: 3,
  }, {
    label: 'Playoff line', contextKind: 'playoff-line', keyboardSkip: true,
    data: chart.data.labels.map(year => lines.get(year) ?? null),
    showLine: false, pointRadius: 0, pointHoverRadius: 0, pointHitRadius: 0, order: 2,
  }].concat(['low', 'high'].map(side => ({
    label: `Record ${side}`, contextKind: `record-${side}`, keyboardOnce: true,
    data: chart.data.labels.map(() => series[side]?.value ?? null),
    borderColor: neutral, borderWidth: 0,
    pointBackgroundColor: neutral, pointRadius: 0, pointHitRadius: 0, pointHoverRadius: 5, order: 1,
  })));
}
function showHistoryChart(key, points, rows, measure, visible, context, domain) {
  const canvas = root.querySelector(`[data-chart="${key}"]`);
  const chart = charts[key] || (charts[key] = createTrend(canvas, points, [historyContextPlugin], historyDescription));
  chart.historyRows = rows; chart.historyMeasure = measure; chart.historyName = rows[0].name; chart.contextSeries = context;
  chart.leagueRates = context ? historyLeagueRates(context, measure, visible[0] === 'xg', rows[0].id) : null;
  chart.data.datasets = chart.data.datasets.slice(0, 2);
  setTrendData(chart, points);
  chart.data.datasets[0].label = measure.actual;
  chart.data.datasets[1].label = measure.expected;
  chart.data.datasets.forEach((dataset, index) => {
    dataset.hidden = !visible.includes(index === 0 ? 'goals' : 'xg');
    chart.setDatasetVisibility(index, !dataset.hidden);
  });
  if (context) chart.data.datasets.push(...historyContextDatasets(chart, context));
  // Half a category at each edge keeps edge seasons' dots off the axis and,
  // on Points, the first and last playoff ticks whole.
  chart.options.scales.x.offset = Boolean(context);
  chart.options.interaction = context ? {mode: 'historyContext', intersect: false} : {mode: 'nearest', axis: 'xy', intersect: true};
  // A fresh object: spreading the previous one would make Chart.js call its
  // afterBuildTicks as a scriptable option.
  chart.options.scales.y = {...trendYAxis(), beginAtZero: !measure.isPassing, min: domain.min, max: domain.max, title: {display: true, text: measure.isPassing ? measure.actual : 'Per match'},
    afterBuildTicks: scale => { scale.ticks = domain.ticks.map(value => ({value})); }, ticks: {autoSkip: false, ...(measure.isPassing && {callback: value => `${value}%`})}};
  chart.options.plugins.tooltip.callbacks = {
    title: items => items[0] ? wrapTooltip(chart, [historyInspection(chart, {datasetIndex: items[0].datasetIndex, index: items[0].dataIndex}, true).title]) : [],
    label: item => wrapTooltip(chart, historyInspection(chart, {datasetIndex: item.datasetIndex, index: item.dataIndex}, true).lines),
  };
  canvas.setAttribute('aria-label', `${rows[0].name}: ${visible.map(key => key === 'goals' ? measure.actual : measure.expected).join(' and ')}${measure.isPassing ? '' : ' per match'}, by regular season${context ? ', with every team’s rate by season and completed-season record holders' : ''}`);
  chart.resize(); chart.update();
}
function showHistoryContextDetails(seriesList, measure, teamID) {
  const textElement = (tag, text) => { const element = document.createElement(tag); element.textContent = text; return element; };
  const bounds = (parent, high, low, prefix, rank, playoffLine) => {
    const dl = document.createElement('dl');
    if (rank) dl.append(textElement('dt', 'Rank'), textElement('dd', rank));
    for (const [side, bound] of [['high', high], ['low', low]]) {
      dl.append(textElement('dt', `${prefix} ${side}`));
      const dd = document.createElement('dd');
      if (bound) {
        dd.append(textElement('strong', rateText(bound.value, measure)));
        const list = document.createElement('ul');
        contextHolderLines(bound).forEach(line => list.append(textElement('li', line))); dd.append(list);
      } else dd.textContent = 'Unavailable';
      dl.append(dd);
    }
    if (playoffLine) {
      const teams = playoffLineLines(playoffLine), dd = document.createElement('dd');
      const list = document.createElement('ul');
      teams.forEach(line => list.append(textElement('li', line)));
      dd.append(textElement('strong', `${fixed(playoffLine.value)} per match`), ` · ${playoffLine.places} places`, list);
      dl.append(textElement('dt', 'Playoff line'), dd);
    }
    parent.append(dl);
  };
  root.querySelector('[data-history-context-values]').replaceChildren(...seriesList.map(([series, expected]) => {
    const rates = historyLeagueRates(series, measure, expected, teamID);
    const section = document.createElement('section'); section.className = 'explore-context-series';
    section.append(textElement('h4', series.label));
    const note = textElement('p', series.since ? `Completed-season records since ${series.since}` : 'No eligible completed-season records available.');
    note.className = 'note'; section.append(note); bounds(section, series.high, series.low, 'Record');
    series.seasons.filter(row => row.teams).forEach(row => {
      section.append(textElement('h5', `${row.season}${row.active ? ' (in progress)' : ''}`));
      bounds(section, row.high, row.low, 'Season', rates.get(row.season)?.rank, row.playoffLine);
    });
    return section;
  }));
}

function showTeamHistory(params) {
  historyTeam.value = params.get('team') || root.dataset.defaultHistoryTeam;
  historyMeasure.value = [passMeasures, teamMeasures].some(measures => Object.hasOwn(measures, params.get('measure'))) ? params.get('measure') : 'difference';
  const measure = measureNamed(historyMeasure.value), isPassing = Boolean(measure.isPassing);
  historySeries.value = ['goals', 'xg', 'both'].includes(params.get('series')) ? params.get('series') : 'both';
  historyContext.checked = params.get('context') === 'on';
  const contextEnabled = historyContext.checked;
  const visible = isPassing ? ['goals'] : historySeries.value === 'both' ? ['goals', 'xg'] : [historySeries.value];
  const context = contextOf(measure);
  const isPoints = measure === teamMeasures.points;
  historyPanel.querySelector('[data-penalties-selector]').closest('label').hidden = isPoints || isPassing;
  historyPanel.querySelector('[data-segmented="series"]').hidden = isPassing;
  const passingNote = root.querySelector('[data-history-passing-note]');
  passingNote.hidden = !isPassing;
  passingNote.textContent = isPassing ? measure.note : '';
  root.querySelector('[data-history-units]').textContent = isPassing ? 'Per regular season' : 'Per regular-season match';
  root.querySelector('[data-history-context-units]').textContent = isPassing ? 'From' : 'Per match, from';
  root.querySelector('#explore-team-history-title').textContent =
    `Season-by-season ${isPassing ? measure.actual.toLowerCase() : isPoints ? 'points' : 'scoring'}`;
  const choices = historyPanel.querySelectorAll('[data-segmented="series"] label span');
  choices[0].textContent = isPoints ? 'Points and xPoints' : 'Goals and xG';
  choices[1].textContent = isPoints ? 'Points' : 'Goals';
  choices[2].textContent = isPoints ? 'xPoints' : 'xG';
  setPointsNote('team-history', params);
  root.querySelectorAll('[data-history-key]').forEach(key => { key.hidden = !visible.includes(key.dataset.historyKey); });
  root.querySelector('[data-history-context-details]').hidden = !contextEnabled;
  root.querySelector('[data-history-context-legend]').hidden = !contextEnabled;
  root.querySelector('[data-history-context-note]').hidden = !contextEnabled;
  root.querySelector('[data-history-playoff-key]').hidden = !isPoints || !visible.includes('goals') || !context.goals.seasons.some(row => row.playoffLine);
  showHistoryContextDetails(visible.map(key => [context[key], key === 'xg']), measure, historyTeam.value);
  const notes = visible.map(key => context[key].since ? `${context[key].label} records since ${context[key].since}` : `${context[key].label}: no completed-season records`);
  if (visible.includes('xg') && context.xg.partial) notes.push(`Some seasons show no ${isPoints ? 'xPoints' : T('xG')} league context because team coverage is incomplete`);
  if (isPassing && context.goals.partial) notes.push('Some seasons show no league context because some matches’ passes are missing');
  root.querySelector('[data-history-context-note]').textContent = notes.join('. ') + '.';
  const rows = teamSeasons.flatMap(season => {
    const team = (season.teams || []).find(row => row.id === historyTeam.value);
    return team ? [{...team, season: season.season, active: season.active}] : [];
  });
  root.querySelector('[data-team-history-empty]').hidden = rows.length > 0;
  root.querySelector('[data-team-history-results]').hidden = rows.length === 0;
  const missingXG = rows.some(row => row.values[0].expected === null);
  const missingXPoints = rows.some(row => row.values[3].expected === null);
  const missingPasses = isPassing && rows.some(row => valueOf(row, measure) === null);
  const warning = root.querySelector('[data-team-history-warning]');
  warning.hidden = isPassing ? !missingPasses : !missingXG && !missingXPoints;
  warning.textContent = isPassing ? 'Some seasons have incomplete passes for this team, and no value here.' : missingXG && missingXPoints
    ? T('Some seasons have incomplete xG and xPoints for this team; actual values remain available.')
    : missingXPoints
      ? 'Some seasons have incomplete xPoints for this team; earned points remain available.'
      : T('Some seasons have incomplete xG for this team; goals remain available.');
  root.querySelector('[data-history-team-name]').replaceChildren(...(rows.length ? [teamName(rows[0])] : []));
  root.querySelector('[data-history-actual-label]').textContent = measure.actual;
  root.querySelector('[data-history-xg-label]').textContent = measure.expected;
  root.querySelector('[data-history-summary]').textContent = tableLabel(rows.length, 'season');
  root.querySelector('[data-team-history-rows]').replaceChildren(...sortedTeamHistory(rows, params).map(row => {
    const tr = document.createElement('tr');
    const values = [row.season, row.played];
    [2, 0, 1, 3].forEach(index => {
      const value = row.values[index];
      values.push(fixed(value.actual), value.expected === null ? 'Unavailable' : fixed(value.expected));
    });
    values.push(...Object.values(passMeasures).map(({field}) => row[field] === null ? 'Unavailable' : percent(row[field])));
    values.forEach((value, index) => {
      const cell = document.createElement(index === 0 ? 'th' : 'td');
      if (index === 0) cell.scope = 'row';
      cell.textContent = value;
      tr.append(cell);
    });
    return tr;
  }));
  root.querySelector('[data-team-history-plot]').hidden = rows.length === 0;
  if (!rows.length) return;
  const points = rows.toReversed().map(row => ({
    season: row.season, active: row.active, played: row.played,
    goals: valueOf(row, measure, false), xg: isPassing ? null : valueOf(row, measure, true),
  }));
  const split = contextEnabled && visible.length === 2;
  root.querySelector('[data-history-xg-panel]').hidden = !split;
  root.querySelector('[data-history-panel-label]').hidden = !split;
  root.querySelector('[data-history-panel-label]').textContent = measure.actual;
  root.querySelector('[data-history-xg-panel-label]').textContent = measure.expected;
  root.querySelector('[data-history-xg-empty]').hidden = !visible.includes('xg') || points.some(row => row.xg !== null);
  root.querySelector('[data-history-xg-empty]').textContent =
    `This team has no complete ${measure.expected} values in these seasons.`;
  if (isPassing && points.every(row => row.goals === null)) { root.querySelector('[data-team-history-plot]').hidden = true; return; }
  const values = points.flatMap(row => visible.map(key => row[key])).filter(value => value !== null);
  if (contextEnabled) {
    visible.forEach(key => {
      const series = context[key];
      values.push(...[series.low?.value, series.high?.value].filter(value => value != null));
      series.seasons.filter(row => row.season >= points[0].season && row.season <= points.at(-1).season).forEach(row => {
        values.push(...[row.low?.value, row.high?.value].filter(value => value != null));
      });
    });
  }
  // No team is near zero in any of these, so an axis from there would hide what changes.
  const from = isPassing ? values[0] : 0, edges = [from, ...values];
  const low = Math.min(...edges), high = Math.max(...edges), pad = (high - low) * .15 || (isPassing ? 2 : .25);
  // The split goals and xG panels share this domain.
  const domain = steppedAxis(low < 0 || isPassing ? low - pad : 0, high + pad, 7);
  showHistoryChart('team-history', points, rows, measure, split ? ['goals'] : visible, contextEnabled ? context[visible[0]] : null, domain);
  if (split) showHistoryChart('team-history-xg', points, rows, measure, ['xg'], context.xg, domain);
}
const updateTeamHistory = () => update({team: historyTeam.value, measure: historyMeasure.value, series: historySeries.value, context: historyContext.checked ? 'on' : 'off'});
historyControls.addEventListener('submit', event => { event.preventDefault(); updateTeamHistory(); });
// The chart card's controls sit outside the form but belong to it.
historyPanel.addEventListener('change', event => { if (event.target.form === historyControls) updateTeamHistory(); });

export const view = {
  key: 'team-history',
  draw: showTeamHistory,
  links: [
    ['[data-history-sort]', link => update(picks(link, ['history-sort', 'history-order']))],
  ],
};
