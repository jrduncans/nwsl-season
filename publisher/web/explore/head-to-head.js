// Head to head: two teams' meetings.
import {linkTo, picks, update} from './address.js';
import {charts, matchLink} from './charts.js';
import {newElement, teamChoice, teamName} from './elements.js';
import {pointsGap} from './geometry.js';
import {nonPenaltyLabel, tableLabel} from './labels.js';
import {root} from './loaded.js';
import {createHeadToHead, goalSideGapText, headToHeadDescription, pointGapText, pointsGapAxis, showGoalGapTiles, showMarginTiles, showMatchBarPanels, showPointsTiles} from './match-bars.js';
import {fixed, signed} from './numbers.js';
import {h2hData, matchPath} from './payloads.js';

const h2hTeam = root.querySelector('[data-h2h-team]');
const h2hOpponent = root.querySelector('[data-h2h-opponent]');
// A RadioNodeList: the chart picker's radios submit with the pair form.
const h2hSeries = root.querySelector('#h2h-controls').elements.namedItem('h2h-series');
const h2hPenalties = root.querySelector('[data-h2h-penalties]');
function showHeadToHead(params) {
  if (!h2hData.teams?.length) return;
  const series = ['both', 'points'].includes(params.get('h2h-series')) ? params.get('h2h-series') : 'actual';
  const pointsView = series === 'points', both = series === 'both', margins = series === 'actual', np = !pointsView && params.get('penalties') === 'exclude';
  const label = text => np ? nonPenaltyLabel(text) : text;
  const xgLabel = label('xG');
  h2hSeries.value = series;
  root.querySelector('[data-h2h-penalties-label]').hidden = pointsView;
  h2hPenalties.disabled = pointsView;
  root.querySelector('[data-h2h-points-title]').hidden = !pointsView;
  h2hPenalties.checked = params.get('penalties') === 'exclude';
  const carriedSeries = root.querySelector('[data-h2h-carried-series]'); carriedSeries.disabled = margins; carriedSeries.value = h2hSeries.value;
  root.querySelector('[data-h2h-goal-title]').hidden = pointsView;
  root.querySelector('[data-h2h-goal-title]').textContent = both ? label('Goals for − xG for') : np ? 'Non-penalty goal margin' : 'Goal margin';
  root.querySelector('[data-h2h-xg-panel]').hidden = pointsView;
  root.querySelector('[data-h2h-xg-panel] h3').textContent = both ? label('Goals against − xG against') : `${xgLabel} margin`;
  root.querySelector('[data-h2h-xg-panel] p').textContent = both ? label('Above zero: more goals conceded than xG allowed.') : `Up: more ${xgLabel} for · Zero: level · Down: more ${xgLabel} against`;
  root.querySelector('[data-h2h-direction]').textContent = pointsView ? 'Above zero: more points than xPoints.' : both ? label('Above zero: more goals scored than xG.') : np ? 'Zero: level' : 'Up: win · Zero: draw · Down: loss';
  root.querySelector('th[data-h2h-basis-column]').hidden = !np;
  const headers = root.querySelectorAll('th[data-h2h-expected-column]');
  [xgLabel + ' for', xgLabel + ' against', 'xPoints', pointsView ? 'Points − xPoints' : both ? label('Goals for − xG for') : xgLabel + ' margin', label('Goals against − xG against')].forEach((text, i) => { headers[i].textContent = text; headers[i].hidden = i === 4 ? !both : pointsView ? i < 2 : i === 2; });
  const teamIndex = h2hData.teams.findIndex(t => t.id === (params.get('team') || root.dataset.defaultHistoryTeam));
  if (teamIndex < 0) return;
  const data = {team: h2hData.teams[teamIndex]};
  const identity = t => ({id: t.id, name: t.name, logo: t.logoUrl});
  h2hTeam.value = data.team.id;
  root.querySelector('[data-h2h-controls] input[name="team"]').value = data.team.id;
  const counts = new Map();
  h2hData.fixtures.forEach(f => {
    const opponent = f.home === teamIndex ? f.away : f.away === teamIndex ? f.home : null;
    if (opponent !== null) counts.set(opponent, (counts.get(opponent) || 0) + 1);
  });
  // The shared team list is already in newest-name / ID order.
  const pairs = h2hData.teams.flatMap((opponent, index) => counts.has(index) ? [{opponent, all: {Played: counts.get(index)}, index}] : []);
  let pair = pairs.find(p => p.opponent.id === params.get('opponent'));
  if (!pair && params.has('opponent')) {
    const index = h2hData.teams.findIndex(t => t.id === params.get('opponent'));
    if (index >= 0) pair = {opponent: h2hData.teams[index], all: {Played: 0}, index};
  }
  if (!pair) pair = pairs.reduce((best, p) => !best || p.all.Played > best.all.Played ? p : best, null);
  if (!pair) return;
  const rows = h2hData.fixtures.filter(f => (f.home === teamIndex && f.away === pair.index) || (f.away === teamIndex && f.home === pair.index)).map((f, position) => {
    const home = f.home === teamIndex, season = h2hData.seasons[f.season];
    const orient = values => home ? values : [values[1], values[0]];
    const score = orient(f.score), margin = score[0] - score[1];
    const goals = np ? f.npGoals ? orient(f.npGoals) : [null, null] : score;
    const xg = orient(np ? f.npxg : f.xg), xpoints = f.xpoints[home ? 0 : 1];
    return {...f, path: matchPath(f), season: season.year, active: !!season.active, position, venue: home ? 'Home' : 'Away', opponent: season.names[pair.opponent.id] || pair.opponent.id,
      pointsView, both, np, xgLabel, basisGoals: goals, xg, xpoints,
      goalsCovered: !np || f.npGoals !== null,
      values: [{actual: goals[0], expected: xg[0]}, {actual: goals[1], expected: xg[1]},
        {actual: goals[0] === null ? null : goals[0] - goals[1], expected: xg.some(v => v === null) ? null : xg[0] - xg[1]},
        {actual: margin > 0 ? 3 : margin < 0 ? 0 : 1, expected: xpoints}], expectedMargin: xg.every(v => v !== null) ? xg[0] - xg[1] : null,
      score: score.join('–'), goalsFor: score[0], goalsAgainst: score[1], margin, result: margin > 0 ? 'Win' : margin < 0 ? 'Loss' : 'Draw', points: margin > 0 ? 3 : margin < 0 ? 0 : 1};
  });
  const years = [...new Set(rows.map(r => r.season))].sort();
  const activeSeason = rows.find(r => r.active)?.season;
  pair.scope = rows.length ? `Regular season ${years[0]}${years.length > 1 ? '–' + years.at(-1) : ''} · ${rows.length} ${rows.length === 1 ? 'meeting' : 'meetings'}${activeSeason ? ` · ${activeSeason} in progress` : ''}` : 'Regular season';
  pair.warning = `${rows.some(r => r.undated) ? 'Undated matches appear last. ' : ''}${rows.some(r => r.venueDateUnavailable) ? 'Some venue-local dates are unavailable.' : ''}`.trim();
  const choices = pairs.includes(pair) ? pairs : [...pairs, pair];
  // The picker's button stays.
  h2hOpponent.querySelectorAll('option').forEach(option => option.remove());
  h2hOpponent.append(...choices.map(p => teamChoice(identity(p.opponent), `${p.opponent.name} (${p.all.Played})`)));
  h2hOpponent.value = pair.opponent.id;
  const title = root.querySelector('[data-h2h-title]');
  title.replaceChildren(teamName(identity(data.team)), document.createTextNode(' vs '), teamName(identity(pair.opponent)));
  for (const key of ['scope', 'warning']) {
    const element = root.querySelector(`[data-h2h-${key}]`); element.textContent = pair[key];
    if (key === 'warning') element.hidden = !pair.warning;
  }
  const record = root.querySelector('[data-h2h-record]');
  record.setAttribute('aria-label', `Official regular-season record from ${data.team.name}’s side`);
  showMarginTiles(record, rows, np, margins, 'meeting');
  showPointsTiles(root.querySelector('[data-h2h-points-tiles]'), rows, 'meeting', pointsView);
  showGoalGapTiles(root.querySelector('[data-h2h-comparison]'), rows, np, 'meeting', both);
  const goalsCovered = rows.filter(r => r.basisGoals[0] !== null), xgCovered = rows.filter(r => r.xg[0] !== null);
  const coverage = root.querySelector('[data-h2h-coverage]'), notes = [];
  const missingNote = (n, metric) => `${n} ${n === 1 ? 'meeting lacks' : 'meetings lack'} ${metric}.`;
  if (!pointsView && xgCovered.length < rows.length) notes.push(missingNote(rows.length - xgCovered.length, xgLabel));
  if (np && goalsCovered.length < rows.length) notes.push(`Non-penalty goals and npxG cover ${goalsCovered.length} of ${rows.length} meetings with a penalty split.`);
  coverage.textContent = notes.join(' '); coverage.hidden = !notes.length;
  root.querySelector('[data-h2h-official]').hidden = !margins || !np;
  const empty = root.querySelector('[data-h2h-empty]'); empty.hidden = pair.all.Played > 0;
  empty.textContent = `${data.team.name} and ${pair.opponent.name} have not met in a regular-season match.`;
  root.querySelector('[data-h2h-chart-wrap]').hidden = !pair.all.Played;
  root.querySelector('[data-h2h-summary]').textContent = tableLabel(pair.all.Played, 'meeting');
  const expanded = params.has('h2h-sort') || params.has('h2h-order');
  root.querySelector('[data-h2h-values]').open = expanded;
  root.querySelectorAll('[data-h2h-controls] input[name="h2h-sort"], [data-h2h-controls] input[name="h2h-order"]').forEach(input => {
    input.disabled = !expanded; input.value = params.get(input.name) || (input.name === 'h2h-sort' ? 'date' : 'desc');
  });
  const column = params.get('h2h-sort') || 'date', order = params.get('h2h-order') || 'desc';
  const value = row => column === 'date' ? row.position : column === 'result' ? row.points : row[column];
  const sorted = [...rows].sort((a, b) => {
    if (!!a.undated !== !!b.undated) return a.undated ? 1 : -1;
    const x = value(a), y = value(b);
    if (x !== y) return (x < y ? -1 : 1) * (order === 'asc' ? 1 : -1);
    return b.position - a.position;
  });
  root.querySelector('[data-h2h-rows]').replaceChildren(...sorted.map(row => {
    const tr = newElement('tr'); tr.dataset.matchId = row.id;
    for (const text of [row.date, `${row.season}${row.active ? ' (season in progress)' : ''}`, row.venue, row.opponent, row.score, row.result, row.points]) tr.append(newElement('td', text));
    tr.children[4].replaceChildren(matchLink(row));
    const basisCell = newElement('td', row.basisGoals[0] === null ? 'Unavailable' : row.basisGoals.join('–')); basisCell.dataset.h2hBasisColumn = ''; basisCell.hidden = !np; tr.append(basisCell);
    [...row.xg, row.xpoints].forEach((value, i) => { const td = newElement('td', value === null ? 'Unavailable' : fixed(value)); td.dataset.h2hExpectedColumn = ''; td.hidden = pointsView ? i < 2 : i === 2; tr.append(td); });
    const gapCell = newElement('td', pointsView ? pointGapText(row) : both ? goalSideGapText(row, 0) : row.expectedMargin === null ? 'Unavailable' : signed(row.expectedMargin)); gapCell.dataset.h2hExpectedColumn = ''; tr.append(gapCell);
    const allowed = newElement('td', goalSideGapText(row, 1)); allowed.dataset.h2hExpectedColumn = ''; allowed.hidden = !both; tr.append(allowed);
    return tr;
  }));
  root.querySelectorAll('[data-h2h-sort]').forEach(link => {
    const active = link.dataset.h2hSort === column;
    link.parentElement.setAttribute('aria-sort', active ? order === 'asc' ? 'ascending' : 'descending' : 'none');
    const target = new URLSearchParams(params);
    target.set('view', 'head-to-head'); target.set('team', data.team.id); target.set('opponent', pair.opponent.id);
    target.set('h2h-sort', link.dataset.h2hSort); target.set('h2h-order', active && order === 'asc' ? 'desc' : 'asc');
    linkTo(link, target);
  });
  // The same labels remain available to assistive technology and become the
  // chronological chart fallback when JavaScript is off.
  const fallback = root.querySelector('[data-h2h-fallback]');
  fallback.classList.add('visually-hidden');
  fallback.replaceChildren(...rows.map(row => {
    const label = headToHeadDescription(row), li = newElement('li', label);
    li.dataset.h2hMark = row.id; li.dataset.margin = row.margin;
    li.dataset.venue = row.venue; li.dataset.encoding = row.venue === 'Home' ? 'solid-blue' : 'striped-orange';
    li.setAttribute('aria-label', label); return li;
  }));
  const wrap = root.querySelector('[data-h2h-chart]'); wrap.hidden = !rows.length;
  if (!rows.length) return;
  root.querySelector('[data-h2h-xg-chart]').hidden = pointsView;
  if (!pointsView) {
    showMatchBarPanels({panels: [{canvas: 'head-to-head', key: 'headToHead'}, {canvas: 'head-to-head-xg', key: 'headToHeadXG'}], matches: rows, description: `${data.team.name} vs ${pair.opponent.name}`, nonPenalty: np, matchNumbers: false, goalGaps: both});
    return;
  }
  const canvas = wrap.querySelector('canvas');
  canvas.setAttribute('aria-label', `${data.team.name} vs ${pair.opponent.name}: ${'points minus xPoints; above zero: more points than xPoints; below zero: fewer'}; home solid blue, away striped orange`);
  if (!charts.headToHead) charts.headToHead = createHeadToHead(canvas);
  const chart = charts.headToHead;
  delete chart.options.scales.y.afterFit;
  chart.meetings = rows;
  chart.data.labels = rows.map(row => row.id);
  chart.data.datasets[0].data = rows.map(row => pointsGap(row.points, row.xpoints));
  chart.data.datasets[0].label = 'Points − xPoints';
  pointsGapAxis(chart);
  chart.update('none');
}
const changeHeadToHead = event => {
  const changes = {view: 'head-to-head', team: h2hTeam.value, opponent: event.target === h2hTeam || event.target.hasAttribute('data-h2h-team-form') ? null : h2hOpponent.value, 'h2h-series': h2hSeries.value === 'actual' ? null : h2hSeries.value};
  if (event.target === h2hPenalties) changes.penalties = h2hPenalties.checked ? 'exclude' : null;
  update(changes);
};
root.querySelectorAll('[data-h2h-controls]').forEach(form => form.addEventListener('submit', event => { event.preventDefault(); changeHeadToHead(event); }));
h2hTeam.addEventListener('change', changeHeadToHead);
h2hOpponent.addEventListener('change', changeHeadToHead);
root.querySelector('[data-segmented="h2h-series"]').addEventListener('change', changeHeadToHead);
h2hPenalties.addEventListener('change', changeHeadToHead);

export const view = {
  key: 'head-to-head',
  draw: showHeadToHead,
  links: [
    ['[data-h2h-sort]', link => update({view: 'head-to-head', ...picks(link, ['h2h-sort', 'h2h-order'])})],
  ],
};
