// Match by match: one team's season.
import {currentParams, linkTo, picks, ruleMatches, smoothingParam, tidiesChoices, update, viewChoices, views} from './address.js';
import {T, goalsWord, nonPenalty} from './basis.js';
import {canvasFont, charts, color, commonOptions, goalsColor, keyboardAccess, matchFooter, matchLink, opensMatches, wrapTooltip, xgColor} from './charts.js';
import {newElement, teamName} from './elements.js';
import {goalGap, shareAxis, trendAxis} from './geometry.js';
import {tableLabel} from './labels.js';
import {root} from './loaded.js';
import * as marginsData from './margins.js';
import {adjustedLabel, matchResult, opponentFactorLines, passesLines, seasonBalanceInspection, seasonGoalGapInspection, seasonLeadsInspection, seasonMarginInspection, seasonPassesInspection, seasonPointsInspection, showGoalGapTiles, showLeadTiles, showMarginTiles, showMatchBarPanels, showPassesTiles, showPointsTiles, showSeasonPointsChart} from './match-bars.js';
import {decimal, fixed, numberText, percent, signed, signedDecimal, signedNumber} from './numbers.js';
import {teamSeasons} from './payloads.js';

const trendControls = root.querySelector('[data-season-trend-controls]');
const trendPanel = root.querySelector('[data-panel="season-trend"]');
function rollingMatchValue(matches, end, measure, window, expected) {
  window = Math.min(end + 1, window);
  let average = 0;
  for (let index = end + 1 - window; index <= end; index++) {
    const metric = matches[index].values[measure];
    const value = expected ? metric.expected : metric.actual;
    if (value == null) return null;
    average += value / window;
  }
  return average;
}
// Goals and xG divided by the match's opponent factors; points and xPoints
// shifted by how many more points an average team would expect here than in
// the season's average match. The official match and that average ride along
// for tooltips.
function opponentAdjusted(match, averagePoints) {
  const factors = match.opponents, values = [...match.values];
  if (!factors) {
    [0, 1, 2].forEach(measure => { values[measure] = {actual: 0, expected: null}; });
    values[3] = {actual: null, expected: null};
    return {...match, goalsCovered: false, values, official: match, averagePoints};
  }
  const shift = factors.expectedPoints - averagePoints, points = match.values[3];
  values[3] = {actual: points.actual - shift, expected: points.expected == null ? null : points.expected - shift};
  const divide = (value, factor) => ({actual: value.actual / factor, expected: value.expected == null ? null : value.expected / factor});
  values[0] = divide(match.values[0], factors.scored);
  values[1] = divide(match.values[1], factors.allowed);
  values[2] = {actual: values[0].actual - values[1].actual, expected: values[0].expected == null || values[1].expected == null ? null : values[0].expected - values[1].expected};
  return {...match, values, official: match, averagePoints};
}
// The view registry's rule, for a season with opponent ratings.
function trendOpponentsShown(params) {
  const view = views.get('season-trend');
  const season = teamSeasons.find(row => row.season === (params.get('season') || root.dataset.defaultTeamSeason));
  return Boolean(season?.opponents) && ruleMatches(view.opponentAdjustment, params, view.defaults);
}
const trendAdjusted = params => trendOpponentsShown(params) && params.get('opponents') === 'adjusted';
function seasonTrendValue(matches, end, measure, window, expected, rolling) {
  if (rolling) return rollingMatchValue(matches, end, measure, window, expected);
  const metric = matches[end].values[measure];
  return expected ? metric.expected : metric.actual;
}
// The matches of a window, which has all of them until there are enough.
const windowOf = (matches, end, window) => matches.slice(Math.max(0, end + 1 - window), end + 1);
function seasonMatchMean(matches, measure, expected) {
  const values = matches.map(match => expected ? match.values[measure].expected : match.values[measure].actual).filter(value => value != null);
  return {value: values.length ? values.reduce((total, value) => total + value, 0) / values.length : null, count: values.length, total: matches.length};
}
function trendReferences(season, matches, measure, expected, reference) {
  const own = {...seasonMatchMean(matches, measure, expected), label: 'Team average', shortLabel: 'Team', note: 'All recorded matches for this team; expected means use available observations.', names: []};
  const benchmark = season.benchmarks?.find(row => row.key === reference);
  if (!benchmark) return [own];
  const shortLabel = {league: 'League', playoff: 'Playoffs', 'top-four': 'Home playoff', shield: 'Shield', best: 'Best'}[reference];
  return [own, {...benchmark.means[measure][expected ? 1 : 0], label: benchmark.label, shortLabel, note: benchmark.note, identifyTeams: reference === 'shield' || reference === 'best'}];
}
// Reference lines end in a leader and a label to the right of the plot.
const referenceLabelFont = canvasFont('xs');
const referenceLabel = reference => `${reference.shortLabel} ${fixed(reference.value)}`;
// The right padding fits the widest label after its 14px leader, plus a margin.
function referenceLabelGutter(chart) {
  const ctx = chart.ctx;
  ctx.save(); ctx.font = referenceLabelFont;
  const widest = Math.max(0, ...chart.trendPlotReferences.filter(reference => reference.value != null).map(reference => ctx.measureText(referenceLabel(reference)).width));
  ctx.restore();
  return Math.ceil(14 + widest + 6);
}
function seasonTrendNumber(value, expected, rolling, signedValue = false) {
  if (value == null) return 'Unavailable';
  if (expected || rolling) return signedValue ? signed(value) : fixed(value);
  return signedValue ? signedNumber(value) : numberText(value);
}
function seasonTrendInspection(chart, mark) {
  const match = chart.matchRows[mark.index];
  const title = `Match ${mark.index + 1} · ${match.date} · ${match.venue} vs ${match.opponent} · ${match.score} · ${matchResult(match)}`;
  const lines = chart.trendPasses ? passesLines(windowOf(chart.matchRows, mark.index, chart.trendWindow)) : chart.data.datasets.map(series => {
    const value = series.data[mark.index];
    const official = series.raw ? ` · official ${seasonTrendNumber(series.raw[mark.index], series.expected, chart.trendRolling, chart.trendSigned)}` : '';
    return `${series.label}: ${seasonTrendNumber(value, series.expected, chart.trendRolling, chart.trendSigned)}${chart.trendRolling && value != null ? ' per match' : ''}${official}`;
  });
  lines.push(...opponentFactorLines(match));
  if (chart.trendLeads) lines.push(...marginsData.leadStory(match.values[marginsData.measure.points].actual, match.led).map(line => `This match: ${line[0].toLowerCase()}${line.slice(1)}`));
  if (chart.trendAverage) chart.data.datasets.forEach(series => series.references.forEach(reference => {
    const names = reference.identifyTeams && reference.names?.length ? ` · ${reference.names.join(', ')}` : '';
    lines.push(`${reference.label}${names}: ${reference.value == null ? 'Unavailable' : fixed(reference.value) + ' per match'}`);
  }));
  if (chart.trendRolling) lines.unshift(mark.index + 1 < chart.trendWindow
    ? `${chart.trendPasses ? 'Share' : 'Average'} over ${mark.index + 1} ${mark.index === 0 ? 'match' : 'matches'} · ${chart.trendWindow}-match window`
    : `Matches ${mark.index + 2 - chart.trendWindow}–${mark.index + 1} (including this match)`);
  return {title, lines};
}
function createSeasonTrend(canvas) {
  const options = commonOptions();
  options.interaction = {mode: 'index', axis: 'x', intersect: false};
  options.scales = {
    x: {offset: false, grid: {display: false}, title: {display: true, text: 'Team match number'}, ticks: {maxRotation: 0, maxTicksLimit: 10}},
    y: {beginAtZero: true, title: {display: true, text: 'Per match'}, grid: {color: color('--line')}},
  };
  options.plugins.datalabels = {display: false};
  options.plugins.tooltip.callbacks = {
    title: items => items.length ? wrapTooltip(items[0].chart, [seasonTrendInspection(items[0].chart, {index: items[0].dataIndex}).title]) : [],
    beforeBody: items => items.length ? wrapTooltip(items[0].chart, seasonTrendInspection(items[0].chart, {index: items[0].dataIndex}).lines) : [],
    label: () => [],
    footer: matchFooter,
  };
  // Drawn before the tooltip, which must stay on top.
  const guide = {id: 'seasonMatchGuide', afterDatasetsDraw(chart) {
    const mark = chart.getActiveElements()[0];
    if (!mark || !chart.chartArea) return;
    const x = chart.scales.x.getPixelForValue(mark.index);
    const {top, bottom} = chart.chartArea, ctx = chart.ctx;
    ctx.save(); ctx.strokeStyle = color('--muted'); ctx.lineWidth = 1;
    ctx.beginPath(); ctx.moveTo(x, top); ctx.lineTo(x, bottom); ctx.stroke(); ctx.restore();
  }};
  const averages = {id: 'seasonAverageReferences', beforeDatasetsDraw(chart) {
    if (!chart.trendAverage || !chart.chartArea) return;
    const {left, right} = chart.chartArea, ctx = chart.ctx;
    ctx.save(); ctx.lineWidth = 1.25; ctx.setLineDash([1, 4]); ctx.lineCap = 'round'; ctx.globalAlpha = .75;
    chart.trendPlotReferences.forEach(reference => {
      if (reference.value == null) return;
      const y = chart.scales.y.getPixelForValue(reference.value);
      ctx.strokeStyle = reference.ink;
      ctx.beginPath(); ctx.moveTo(left, y); ctx.lineTo(right, y); ctx.stroke();
    });
    ctx.restore();
  }, afterDatasetsDraw(chart) {
    if (!chart.trendAverage || !chart.chartArea) return;
    const {right, top, bottom} = chart.chartArea, ctx = chart.ctx;
    const references = chart.trendPlotReferences.filter(reference => reference.value != null)
      .map(reference => ({...reference, y: chart.scales.y.getPixelForValue(reference.value)})).sort((a, b) => a.y - b.y);
    references.forEach((reference, index) => {
      reference.labelY = Math.max(top + 7, Math.min(bottom - 7, reference.y));
      if (index) reference.labelY = Math.max(reference.labelY, references[index - 1].labelY + 18);
    });
    for (let index = references.length - 1; index >= 0; index--) {
      references[index].labelY = Math.min(references[index].labelY, bottom - 7 - (references.length - 1 - index) * 18);
    }
    ctx.save(); ctx.font = referenceLabelFont; ctx.textAlign = 'left'; ctx.textBaseline = 'middle';
    references.forEach(({ink, y, labelY, shortLabel, value}) => {
      ctx.strokeStyle = ink; ctx.lineWidth = 1;
      ctx.beginPath(); ctx.moveTo(right, y); ctx.lineTo(right + 5, y); ctx.lineTo(right + 10, labelY); ctx.stroke();
      ctx.fillStyle = ink;
      ctx.fillText(referenceLabel({shortLabel, value}), right + 14, labelY);
    });
    ctx.restore();
  }};
  const chart = new Chart(canvas, {type: 'line', data: {labels: [], datasets: []}, options, plugins: [averages, guide]});
  chart.keyboardByIndex = true;
  opensMatches(chart, () => chart.matchRows);
  keyboardAccess(chart, mark => {
    const inspection = seasonTrendInspection(chart, mark);
    return `${inspection.title}. ${inspection.lines.join('. ')}`;
  });
  return chart;
}
// One Smoothing control: none, 3, 5 or 10. A chart that opens unsmoothed keeps its choice
// apart from the others', so switching charts changes neither.
function trendSmoothing(params) {
  const name = smoothingParam(params), chosen = params.get(name);
  return ['none', '3', '5', '10'].includes(chosen) ? chosen : viewChoices['season-trend'][name];
}
function trendSortAvailable(params) {
  const key = params.get('trend-sort') || 'match', view = params.get('trend-view') || 'balance';
  return ['match', 'venue', 'result'].includes(key) ||
    (trendAdjusted(params) && view !== 'points' && ['adjusted-goals-for', 'adjusted-goals-against', 'adjusted-xg-for', 'adjusted-xg-against'].includes(key)) ||
    (trendAdjusted(params) && view === 'points' && ['adjusted-points', 'adjusted-xpoints'].includes(key)) ||
    (view === 'points' && key === 'points-gap') ||
    (view === 'comebacks' && ['won-from-behind', 'dropped-from-ahead'].includes(key)) ||
    (view === 'passes' && key === 'share-of-passes') ||
    (view === 'compare' && ['scored-gap', 'allowed-gap'].includes(key)) ||
    (view === 'difference' && ['goal-margin', 'xg-margin'].includes(key));
}
tidiesChoices(params => {
  if (params.get('view') === 'season-trend' && !trendSortAvailable(params)) {
    params.delete('trend-sort'); params.delete('trend-order');
  }
});
const shareText = value => value === null ? 'Unavailable' : percent(value);
function showSeasonTrendTable(params, matches, series, {view, rolling, window, adjustedRows}) {
  const metric = (label, measure, expected = false, key = '', gap = false) => ({label, key, gap,
    value: row => gap ? measure === 3 ? row.values[3].expected == null ? null : row.values[3].actual - row.values[3].expected : goalGap(marginsData.goals(row), marginsData.xg(row), measure) : expected ? row.values[measure].expected : measure !== 3 && !row.goalsCovered ? null : row.values[measure].actual,
    format: value => seasonTrendNumber(value, expected || gap, false, gap),
  });
  const columns = [
    {label: 'Match', key: 'match', value: (_, index) => index + 1},
    {label: 'Date (venue local)', value: row => row.date},
    {label: 'Venue', key: 'venue', value: row => row.venue},
    {label: 'Opponent', value: row => row.opponent},
    {label: 'Score', value: row => row.score, link: true},
    {label: 'Result', key: 'result', value: row => row.values[3].actual, format: value => ({3: 'Win', 1: 'Draw', 0: 'Loss'}[value])},
    metric('Points', 3),
    ...(nonPenalty ? [{label: 'Non-penalty goals', value: row => row.goalsCovered ? marginsData.goals(row).join('–') : 'Unavailable'}] : []),
    metric(T('xG for'), 0, true), metric(T('xG against'), 1, true), metric('xPoints', 3, true),
  ];
  // Adjusted columns read the opponent-adjusted rows; the rest read official.
  const adjustedMetric = (label, measure, expected, key) => ({label, key, adjusted: true,
    value: (_, index) => expected || measure === 3 || adjustedRows[index].goalsCovered ? adjustedRows[index].values[measure][expected ? 'expected' : 'actual'] : null,
    format: value => seasonTrendNumber(value, true, false),
  });
  if (adjustedRows !== matches && view === 'points') columns.push(adjustedMetric('Adjusted points', 3, false, 'adjusted-points'), adjustedMetric('Adjusted xPoints', 3, true, 'adjusted-xpoints'));
  else if (adjustedRows !== matches) columns.push(
    adjustedMetric(`Adjusted ${nonPenalty ? 'non-penalty goals' : 'goals'} for`, 0, false, 'adjusted-goals-for'),
    adjustedMetric(`Adjusted ${nonPenalty ? 'non-penalty goals' : 'goals'} against`, 1, false, 'adjusted-goals-against'),
    adjustedMetric(T('Adjusted xG for'), 0, true, 'adjusted-xg-for'), adjustedMetric(T('Adjusted xG against'), 1, true, 'adjusted-xg-against'));
  if (view === 'difference') columns.push(metric(T('Goal margin'), 2, false, 'goal-margin'), metric(T('xG margin'), 2, true, 'xg-margin'));
  if (view === 'compare') columns.push(metric(T('Goals − xG'), 0, false, 'scored-gap', true), metric(T('Goals allowed − xG allowed'), 1, false, 'allowed-gap', true));
  if (view === 'points') columns.push(metric('Points − xPoints', 3, false, 'points-gap', true));
  if (view === 'comebacks') columns.push(metric('Won from behind', marginsData.measure.won, false, 'won-from-behind'), metric('Dropped from ahead', marginsData.measure.dropped, false, 'dropped-from-ahead'));
  if (view === 'passes') columns.push({label: 'Share of passes', key: 'share-of-passes', value: row => marginsData.shareOfPasses([row]), format: shareText});
  if (rolling && view === 'passes') columns.push({label: `Share of passes · ${window} matches`, value: (_, index) => series[0].data[index], format: shareText});
  else if (rolling) series.forEach(dataset => columns.push({label: `${dataset.label} · ${window}-match average`, value: (_, index) => {
    if (!dataset.expected && dataset.measure !== 3 && adjustedRows.slice(Math.max(0, index + 1 - window), index + 1).some(row => !row.goalsCovered)) return null;
    return dataset.data[index];
  }, format: value => seasonTrendNumber(value, dataset.expected, true)}));
  const requested = params.get('trend-sort') || 'match';
  const sorted = columns.find(column => column.key === requested) || columns[0];
  const key = sorted.key, desc = key === requested && params.get('trend-order') === 'desc';
  const expanded = params.has('trend-sort') || params.has('trend-order');
  root.querySelector('[data-trend-values]').open = expanded;
  const headings = root.querySelector('[data-trend-headings]');
  // The new links replace the one just used, so the keyboard's focus moves along.
  const focused = headings.contains(document.activeElement) ? document.activeElement.dataset.trendSort : '';
  headings.replaceChildren(...columns.map(column => {
    const heading = newElement('th', column.label); heading.scope = 'col';
    if (column.key) {
      const active = key === column.key, target = new URLSearchParams(params);
      const nextDesc = active ? !desc : column.gap || column.adjusted || ['goal-margin', 'xg-margin', 'won-from-behind', 'dropped-from-ahead', 'share-of-passes'].includes(column.key);
      target.set('trend-sort', column.key); target.delete('trend-order');
      if (nextDesc) target.set('trend-order', 'desc');
      heading.setAttribute('aria-sort', active ? desc ? 'descending' : 'ascending' : 'none');
      const link = newElement('a', column.label); linkTo(link, target); link.dataset.trendSort = column.key;
      link.setAttribute('aria-label', `Sort by ${column.label}`); heading.replaceChildren(link);
    }
    return heading;
  }));
  if (focused) headings.querySelector(`[data-trend-sort="${focused}"]`)?.focus({preventScroll: true});
  root.querySelector('[data-trend-table-caption]').textContent = `${rolling ? view === 'passes' ? `Individual match values, followed by the share over each match and the ones before it, ${window} in all; matches 1–${window - 1} use all matches played so far` : `Individual match values, followed by ${window}-match trailing averages, per match; matches 1–${window - 1} use all matches played so far` : 'Individual match values'}. Scores are shown from this team's perspective.`;
  const indices = matches.map((_, index) => index);
  indices.sort((a, b) => {
    if (!!matches[a].undated !== !!matches[b].undated) return matches[a].undated ? 1 : -1;
    const x = sorted.value(matches[a], a), y = sorted.value(matches[b], b);
    if (x == null || y == null) {
      if (x != null) return -1;
      if (y != null) return 1;
    } else {
      const comparison = typeof x === 'string' ? x.localeCompare(y) : x - y;
      if (comparison) return comparison * (desc ? -1 : 1);
    }
    return b - a;
  });
  for (const name of ['trend-sort', 'trend-order']) {
    const input = trendControls.elements.namedItem(name);
    input.value = name === 'trend-sort' ? key : desc ? 'desc' : 'asc';
    input.disabled = name === 'trend-sort' ? key === 'match' : !desc;
  }
  root.querySelector('[data-trend-summary]').textContent = tableLabel(indices.length, 'match');
  root.querySelector('[data-trend-rows]').replaceChildren(...indices.map(index => {
    const row = document.createElement('tr');
    columns.forEach((column, position) => {
      const value = column.value(matches[index], index);
      const cell = newElement(position ? 'td' : 'th', column.format ? column.format(value) : typeof value === 'number' ? numberText(value) : String(value));
      if (column.link) cell.replaceChildren(matchLink(matches[index]));
      if (!position) cell.scope = 'row'; row.append(cell);
    });
    return row;
  }));
}
function showSeasonTrend(params) {
  const control = key => trendControls.elements.namedItem(key);
  const season = params.get('season') || root.dataset.defaultTeamSeason;
  const teamID = params.get('team') || root.dataset.defaultHistoryTeam;
  const view = ['balance', 'compare', 'difference', 'points', 'relative', 'comebacks', 'passes'].includes(params.get('trend-view')) ? params.get('trend-view') : 'balance';
  const series = ['goals', 'xg', 'both'].includes(params.get('series')) ? params.get('series') : 'both';
  const smoothing = trendSmoothing(params);
  const mode = smoothing === 'none' ? 'match' : 'rolling';
  const window = smoothing === 'none' ? 5 : Number(smoothing);
  const rolling = mode === 'rolling', difference = view === 'difference', balance = view === 'balance', relative = view === 'relative', points = view === 'points', comebacks = view === 'comebacks', passes = view === 'passes';
  const gapToPoints = points && !rolling, margins = difference && !rolling, goalGaps = view === 'compare' && !rolling, balanceBars = balance && !rolling;
  const signedValues = difference;
  const averageSeries = ['goals', 'xg', 'points', 'xpoints'].includes(params.get('average-series')) ? params.get('average-series') : 'goals';
  const averageReference = ['team', 'league', 'playoff', 'top-four', 'shield', 'best'].includes(params.get('average-reference')) ? params.get('average-reference') : 'league';
  const effectiveSeries = relative ? averageSeries : 'both';
  trendPanel.querySelector('[data-penalties-selector]').closest('label').hidden = points || comebacks || passes || (relative && ['points', 'xpoints'].includes(averageSeries));
  Object.entries({season, team: teamID, 'trend-view': view, series, 'average-series': averageSeries, 'average-reference': averageReference, smoothing}).forEach(([key, value]) => { control(key).value = value; });
  root.querySelector('[data-trend-average-data-control]').hidden = !relative;
  root.querySelector('[data-trend-reference-control]').hidden = !relative;
  root.querySelector('[data-trend-reference-key]').dataset.series = ['xg', 'xpoints'].includes(averageSeries) ? 'xg' : 'goals';
  // Elsewhere a carried opponents value is ignored but kept, as series is.
  const opponentsShown = trendOpponentsShown(params);
  root.querySelector('[data-trend-opponents-control]').hidden = !opponentsShown;
  control('opponents').checked = params.get('opponents') === 'adjusted';
  const adjusted = trendAdjusted(params);

  const selectedSeason = teamSeasons.find(row => row.season === season);
  const comparison = root.querySelector('[data-trend-reference]');
  comparison.replaceChildren(...[{key: 'team', label: 'None (team average only)'}, ...(selectedSeason?.benchmarks || [])].map(reference => {
    const option = document.createElement('option'); option.value = reference.key; option.textContent = reference.label; return option;
  }));
  comparison.value = averageReference;
  const team = selectedSeason?.teams?.find(row => row.id === teamID);
  const matches = team?.matches || [];
  root.querySelector('[data-season-trend-empty]').hidden = matches.length > 0;
  root.querySelector('[data-season-trend-results]').hidden = matches.length === 0;
  if (!matches.length) return;
  const shown = adjusted ? matches.map(match => opponentAdjusted(match, selectedSeason.opponents.averagePoints)) : matches;
  root.querySelector('[data-trend-team-name]').replaceChildren(teamName(team));
  root.querySelector('[data-trend-season-summary]').textContent = `${season} regular season${selectedSeason.active ? ' · In progress' : ''} · ${matches.length} played`;
  root.querySelector('[data-trend-basis="non-penalty"]').hidden = !nonPenalty;
  root.querySelector('[data-trend-basis="opponents"]').hidden = !adjusted;
  // The note carries only what the controls, status line and panel titles do not already say.
  const missingExpected = relative && matches.some(match => averageSeries === 'xg' ? match.values[0].expected == null || match.values[1].expected == null : averageSeries === 'xpoints' && match.values[3].expected == null);
  const note = [passes ? 'Share of passes counts the passes a team tried, completed or not, out of all that both teams tried.' : '',
    rolling && passes ? `Each point is the share over the last ${window} matches, including that one.` : rolling ? `Each point averages the last ${window} matches, including that one.` : '',
    relative ? 'Reference lines show the team’s season average and the selected benchmark.' : '',
    missingExpected ? 'Expected means use available matches.' : '',
    points ? 'xPoints: ASA’s expected points for each match.' : '',
    comebacks ? 'Won from behind: 3 points for a win, or 1 for a draw, after trailing at any time. Dropped from ahead: 2 points for a draw, or 3 for a loss, after leading at any time. A match can count toward both.' : '',
    // Shown with the switch, on or off, so toggling never reflows the note.
    opponentsShown ? 'Adjust for opponents rescales values to an average opponent at a neutral venue with even rest.' : '',
    opponentsShown && selectedSeason.opponents.xgMatches < selectedSeason.opponents.completed ? `Opponent ratings use ${selectedSeason.opponents.xgMatches} of ${selectedSeason.opponents.completed} matches with xG.` : ''].filter(Boolean).join(' ');
  root.querySelector('[data-season-trend-note]').textContent = note;
  root.querySelector('[data-season-trend-note]').hidden = !note;
  const pointsMetric = points || ['points', 'xpoints'].includes(effectiveSeries);
  root.querySelector('[data-trend-warning]').hidden = pointsMetric || comebacks || passes || effectiveSeries === 'goals' || !matches.some(match => match.values[0].expected == null);
  root.querySelector('[data-trend-points-warning]').hidden = !pointsMetric || effectiveSeries === 'points' || !matches.some(match => match.values[3].expected == null);
  const unknown = comebacks ? matches.flatMap((match, index) => match.led ? [] : [index + 1]) : [];
  const shotsWarning = root.querySelector('[data-trend-shots-warning]');
  shotsWarning.hidden = !unknown.length;
  shotsWarning.textContent = unknown.length === matches.length ? 'Who led isn’t known for these matches, because their shots are unavailable.'
    : unknown.length ? `Who led isn’t known for ${unknown.length === 1 ? 'match' : 'matches'} ${unknown.join(', ')}, because the shots are unavailable. The chart has a gap there${rolling ? ', as do averages that would include it' : ', and the totals are incomplete'}.` : '';
  const lacking = passes ? matches.flatMap((match, index) => match.passes ? [] : [index + 1]) : [];
  const passesWarning = root.querySelector('[data-trend-passes-warning]');
  passesWarning.hidden = !lacking.length || lacking.length === matches.length;
  passesWarning.textContent = `Passes are unavailable for ${lacking.length === 1 ? 'match' : 'matches'} ${lacking.join(', ')}. The chart has a gap there${rolling ? ', as do shares that would include it' : ', and the totals are incomplete'}.`;
  root.querySelector('[data-trend-venue-date-unavailable]').hidden = !matches.some(match => match.venueDateUnavailable);
  root.querySelector('[data-trend-undated]').hidden = !matches.some(match => match.undated);
  const measures = comebacks ? [marginsData.measure.won, marginsData.measure.dropped] : pointsMetric ? [3] : difference ? [2] : [0, 1];
  const visible = passes ? [{label: 'Share of passes', references: [], data: matches.map((_, index) => marginsData.shareOfPasses(windowOf(matches, index, rolling ? window : 1)))}] : (comebacks ? [false] : effectiveSeries === 'both' ? [false, true] : [['xg', 'xpoints'].includes(effectiveSeries)]).flatMap(expected => measures.map(measure => {
    const official = T(expected ? ['xG scored', 'xG allowed', 'xG margin', 'xPoints'][measure] : ['Goals scored', 'Goals allowed', 'Goal margin', 'Points', 'Won from behind', 'Dropped from ahead'][measure]);
    const references = relative ? trendReferences(selectedSeason, matches, measure, expected, averageReference) : [];
    const rescaled = adjusted;
    return {expected, measure, label: rescaled ? adjustedLabel(official) : official, references,
      data: shown.map((_, index) => seasonTrendValue(shown, index, measure, window, expected, rolling)),
      ...(rescaled ? {raw: matches.map((_, index) => seasonTrendValue(matches, index, measure, window, expected, rolling))} : {}),
    };
  }));
  if (gapToPoints) visible.push({label: 'Points − xPoints', expected: true, gap: true, sortKey: 'points-gap', data: matches.map(match => match.values[3].expected == null ? null : match.values[3].actual - match.values[3].expected)});
  if (view === 'compare' || relative) visible.sort((a, b) => a.measure - b.measure);
  if (goalGaps) [0, 1].forEach(side => visible.push({label: T(side ? 'Goals allowed − xG allowed' : 'Goals − xG'), expected: true, gap: true, measure: side, sortKey: side ? 'allowed-gap' : 'scored-gap', data: matches.map(row => goalGap(marginsData.goals(row), marginsData.xg(row), side))}));
  const referenceStatus = root.querySelector('[data-trend-reference-status]');
  const missingReference = relative ? visible.filter(dataset => dataset.references[1]?.value == null && dataset.references.length > 1) : [];
  referenceStatus.hidden = !missingReference.length;
  referenceStatus.textContent = missingReference.length ? `${missingReference[0].references[1].label} unavailable for ${missingReference.map(dataset => dataset.label).join(', ')}. ${missingReference[0].references[1].note}` : '';
  showSeasonTrendTable(params, matches, visible.filter(dataset => !dataset.gap), {view, rolling, window, adjustedRows: shown});
  showPointsTiles(root.querySelector('[data-trend-points-tiles]'), shown.map(match => ({venue: match.venue, points: match.values[3].actual, xpoints: match.values[3].expected})), 'match', gapToPoints, adjusted);
  showLeadTiles(root.querySelector('[data-trend-comeback-tiles]'), matches, comebacks && !rolling);
  showPassesTiles(root.querySelector('[data-trend-passes-tiles]'), matches, passes && !rolling);
  root.querySelector('[data-trend-passes-panel]').hidden = !(passes && !rolling);
  root.querySelector('[data-trend-comebacks-panel]').hidden = !(comebacks && !rolling);
  root.querySelector('[data-trend-margins-panel]').hidden = !(margins || goalGaps || balanceBars || gapToPoints);
  showGoalGapTiles(root.querySelector('[data-trend-goal-gap-tiles]'), matches, nonPenalty, 'match', goalGaps);
  const officialNote = root.querySelector('[data-trend-margin-official]');
  // Shown with the switch, on or off, so toggling never adds a line.
  officialNote.hidden = !(margins || balanceBars) || !(nonPenalty || opponentsShown);
  officialNote.textContent = `W–D–L and points use official results${nonPenalty ? ', including penalties' : ''}.`;
  showMarginTiles(root.querySelector('[data-trend-margin-tiles]'), shown, nonPenalty, margins || balanceBars, 'match', adjusted);
  const logos = new Map(selectedSeason.teams.map(row => [row.id, row.logo]));
  const opponentLogos = matches.map(match => logos.get(match.opponentId) || '');
  if (margins || goalGaps || balanceBars) {
    root.querySelector('[data-season-trend-plot]').hidden = false;
    for (const panel of ['goals', 'xg', 'points']) root.querySelector(`[data-trend-${panel}-panel]`).hidden = true;
    root.querySelector('[data-trend-legend]').hidden = true;
    const panelTitle = title => adjusted ? adjustedLabel(title) : title;
    root.querySelector('[data-trend-margin-title]').textContent = panelTitle(balanceBars ? T('Goals') : goalGaps ? T('Scored · Goals − xG') : nonPenalty ? 'Non-penalty goal margin' : 'Goal margin');
    root.querySelector('[data-trend-second-title]').textContent = panelTitle(balanceBars ? T('xG') : goalGaps ? T('Allowed · Goals allowed − xG allowed') : T('xG margin'));
    root.querySelector('[data-trend-second-direction]').textContent = balanceBars ? T('Up: xG for · Down: xG allowed') : goalGaps ? T('Above zero: more goals conceded than xG allowed.') : T('Up: more xG for · Zero: level · Down: more xG against');
    // Only official goal margins follow the result.
    root.querySelector('[data-trend-margin-direction]').textContent = balanceBars ? 'Up: scored · Down: allowed' : goalGaps ? T('Above zero: more goals scored than xG.') : nonPenalty || adjusted ? 'Zero: level' : 'Up: win · Zero: draw · Down: loss';
    showMatchBarPanels({panels: [{canvas: 'season-margin', key: 'season-margin'}, {canvas: 'season-margin-xg', key: 'season-margin-xg'}], matches: shown, description: `${team.name}, ${season}`, nonPenalty, matchNumbers: true, goalGaps, mirrored: balanceBars, adjusted, opponentLogos, inspection: balanceBars ? seasonBalanceInspection : goalGaps ? seasonGoalGapInspection : seasonMarginInspection});
    return;
  }
  root.querySelector('[data-trend-points-panel]').hidden = !gapToPoints;
  if (passes && !rolling) {
    root.querySelector('[data-season-trend-plot]').hidden = false;
    for (const panel of ['goals', 'xg']) root.querySelector(`[data-trend-${panel}-panel]`).hidden = true;
    root.querySelector('[data-trend-legend]').hidden = true;
    const known = lacking.length < matches.length;
    root.querySelector('[data-trend-passes-empty]').hidden = known;
    for (const part of ['wrap', 'hint']) root.querySelector(`[data-trend-passes-${part}]`).hidden = !known;
    if (known) showMatchBarPanels({panels: [{canvas: 'season-passes', key: 'season-passes'}], matches, description: `${team.name}, ${season}`, nonPenalty: false, matchNumbers: true, passes: true, opponentLogos, inspection: seasonPassesInspection});
    return;
  }
  if (comebacks && !rolling) {
    root.querySelector('[data-season-trend-plot]').hidden = false;
    for (const panel of ['goals', 'xg']) root.querySelector(`[data-trend-${panel}-panel]`).hidden = true;
    root.querySelector('[data-trend-legend]').hidden = true;
    const known = matches.some(match => match.led);
    root.querySelector('[data-trend-comebacks-empty]').hidden = known;
    root.querySelector('[data-trend-comebacks-wrap]').hidden = !known;
    if (known) showMatchBarPanels({panels: [{canvas: 'season-comebacks', key: 'season-comebacks'}], matches, description: `${team.name}, ${season}`, nonPenalty: false, matchNumbers: true, comebacks: true, opponentLogos, inspection: seasonLeadsInspection});
    return;
  }
  if (gapToPoints) {
    root.querySelector('[data-season-trend-plot]').hidden = false;
    root.querySelector('[data-trend-goals-panel]').hidden = true;
    root.querySelector('[data-trend-xg-panel]').hidden = true;
    root.querySelector('[data-trend-legend]').hidden = true;
    // Points and xPoints come first, drawn the same way with or without the
    // adjustment so the switch moves their bars; points − xPoints follows,
    // which the adjustment cannot move.
    root.querySelector('[data-trend-margin-title]').textContent = adjusted ? 'Adjusted points' : 'Points';
    root.querySelector('[data-trend-second-title]').textContent = adjusted ? 'Adjusted xPoints' : 'xPoints';
    root.querySelector('[data-trend-margin-direction]').textContent = 'Up: more points';
    root.querySelector('[data-trend-second-direction]').textContent = 'Up: more xPoints';
    showMatchBarPanels({panels: [{canvas: 'season-margin', key: 'season-margin'}, {canvas: 'season-margin-xg', key: 'season-margin-xg'}], matches: shown, description: `${team.name}, ${season}`, nonPenalty: false, matchNumbers: true, pointsBars: true, adjusted, opponentLogos, inspection: seasonPointsInspection});
    const hasMarks = visible.at(-1).data.some(value => value != null);
    root.querySelector('[data-trend-points-empty]').hidden = hasMarks;
    root.querySelector('[data-trend-points-wrap]').hidden = !hasMarks;
    root.querySelector('[data-trend-points-hint]').hidden = !hasMarks;
    if (hasMarks) showSeasonPointsChart(matches, team, season, opponentLogos);
    return;
  }
  const legend = relative || passes ? [] : comebacks ? [
    {className: 'explore-season-scored-key', label: '━ ● Won from behind'},
    {className: 'explore-season-allowed-key', label: '━ □ Dropped from ahead'},
  ] : balance ? [
    {className: 'explore-season-scored-key', label: '━ ● Scored'},
    {className: 'explore-season-allowed-key', label: '━ □ Allowed'},
  ] : [
    // Adjusted lines name what they show; "Actual" would claim official values.
    {className: 'explore-actual-key', label: adjusted ? `━ ● Adjusted ${pointsMetric ? 'points' : nonPenalty ? 'non-penalty goals' : 'goals'}` : '━ ● Actual'},
    {className: 'explore-expected-key', label: `━ ◇ ${adjusted ? 'Adjusted ' : ''}${pointsMetric ? 'xPoints' : T('xG')}`},
  ];
  root.querySelector('[data-trend-legend]').replaceChildren(...legend.map(entry => {
    const key = document.createElement('span'); key.className = entry.className; key.textContent = entry.label; return key;
  }));
  root.querySelector('[data-trend-legend]').hidden = legend.length === 0;
  root.querySelector('[data-season-trend-plot]').hidden = false;
  const values = visible.flatMap(dataset => relative ? [...dataset.data, ...dataset.references.map(reference => reference.value)] : dataset.data).filter(value => value != null);
  // No match can count for more than 3 points either way.
  const axis = comebacks ? {min: 0, max: 3, decimals: 0, ticks: [0, 1, 2, 3]} : passes ? shareAxis(values) : trendAxis(values, signedValues);
  // Reuse two chart slots: basis panels for balance, metric panels for
  // actual/xG comparison, and one combined panel for differential.
  const panels = balance ? [
    {prefix: 'goals', label: T('Goals'), datasets: visible.filter(dataset => !dataset.expected)},
    {prefix: 'xg', label: T('Expected goals (xG)'), datasets: visible.filter(dataset => dataset.expected)},
  ] : difference || pointsMetric || comebacks || passes ? [
    {prefix: 'goals', label: passes ? 'Share of passes' : comebacks ? 'Points won from behind and dropped from ahead' : pointsMetric ? 'Points vs xPoints' : 'Margins', datasets: visible},
    {prefix: 'xg', label: '', datasets: []},
  ] : [
    {prefix: 'goals', label: 'Scored', datasets: visible.filter(dataset => dataset.measure === 0)},
    {prefix: 'xg', label: 'Allowed', datasets: visible.filter(dataset => dataset.measure === 1)},
  ];
  for (const {prefix, label: panelLabel, datasets} of panels) {
    root.querySelector(`[data-trend-${prefix}-panel]`).hidden = datasets.length === 0;
    if (!datasets.length) continue;
    root.querySelector(`[data-trend-${prefix}-title]`).textContent = `${adjusted ? adjustedLabel(panelLabel) : panelLabel}${!rolling ? '' : passes ? ` · ${window} matches` : ` · ${window}-match average`}`;
    const hasMarks = datasets.some(dataset => dataset.data.some(value => value != null));
    root.querySelector(`[data-trend-${prefix}-relative-note]`).hidden = !relative;
    root.querySelector(`[data-trend-${prefix}-relative-note]`).textContent = pointsMetric ? 'Higher points per match means more points earned.' : `Above a reference: more ${prefix === 'goals' ? 'scored' : 'conceded'}.`;
    root.querySelector(`[data-trend-${prefix}-wrap]`).hidden = !hasMarks;
    const empty = root.querySelector(`[data-trend-${prefix}-empty]`); empty.hidden = hasMarks;
    empty.textContent = passes ? 'No passes are available for these matches, or for any full window.' : comebacks ? 'Who led isn’t known for these matches yet, or for any full window.' : `No ${pointsMetric ? 'xPoints' : T('xG')} is available for these matches or fully covered rolling windows.`;
    if (!hasMarks) continue;
    const canvas = root.querySelector(`[data-chart="${prefix === 'xg' ? 'season-trend-xg' : 'season-trend'}"]`);
    const key = prefix === 'xg' ? 'seasonTrendXG' : 'seasonTrend';
    const chart = charts[key] || (charts[key] = createSeasonTrend(canvas));
    chart.matchRows = shown; chart.trendRolling = rolling; chart.trendSigned = signedValues; chart.trendAverage = relative; chart.trendLeads = comebacks; chart.trendPasses = passes; chart.trendReference = averageReference; chart.trendWindow = window;
    chart.data.labels = matches.map((_, index) => String(index + 1));
    chart.data.datasets = datasets.map(dataset => {
      const paired = balance || comebacks;
      const secondary = balance ? dataset.measure === 1 : comebacks ? dataset.measure === marginsData.measure.dropped : dataset.expected;
      const ink = secondary ? paired ? color('--scoring-allowed') : xgColor : goalsColor;
      return {...dataset, type: 'line', borderColor: ink, backgroundColor: paired && secondary ? color('--paper') : ink,
        borderWidth: 2, borderDash: [], borderCapStyle: 'round',
        segment: {borderDash: context => rolling && context.p0DataIndex < window - 1 ? [1, 5] : []},
        pointStyle: secondary ? paired ? 'rect' : 'rectRot' : 'circle', pointRadius: secondary ? 4 : 3,
        pointBorderColor: ink, pointBorderWidth: 2, pointHoverRadius: 5, clip: 6, spanGaps: false, tension: 0, fill: false, order: secondary ? 1 : 0};
    });
    chart.trendPlotReferences = chart.data.datasets.flatMap(dataset => dataset.references.map((reference, index) => ({...reference, ink: index === 0 ? color('--muted') : dataset.borderColor})));
    chart.data.datasets.forEach((_, index) => chart.setDatasetVisibility(index, true));
    chart.options.layout = {padding: relative ? {top: 12, right: referenceLabelGutter(chart)} : 0};
    // trendAxis picks the ticks: Chart.js would thin them on short panels.
    chart.options.scales.y = {min: axis.min, max: axis.max, border: {display: false},
      afterBuildTicks: scale => { scale.ticks = axis.ticks.map(value => ({value})); },
      grid: {display: !relative, color: context => context.tick.value === (passes ? 50 : 0) ? color('--muted') : color('--line')},
      ticks: {callback: value => passes ? `${value}%` : signedValues ? signedDecimal(value, axis.decimals) : decimal(value, axis.decimals)},
      title: {display: true, text: passes ? 'Share of passes' : pointsMetric || comebacks ? 'Points per match' : T(relative ? effectiveSeries === 'xg' ? 'xG per match' : effectiveSeries === 'goals' ? 'Goals per match' : 'Goals / xG per match' : balance ? `${prefix === 'xg' ? 'xG' : 'Goals'} per match` : difference ? 'Margin per match' : 'Goals / xG per match')}};
    const dataDescription = passes ? 'up: more than half' : comebacks ? 'points per match' : pointsMetric ? relative ? effectiveSeries === 'points' ? 'actual points' : 'xPoints' : 'points and xPoints' : balance ? 'scored and allowed' : relative ? effectiveSeries === 'goals' ? `actual ${goalsWord}` : T('xG') : `actual ${goalsWord} and ${T('xG')}`;
    canvas.setAttribute('aria-label', `${team.name}, ${season}: ${panelLabel}, ${dataDescription}, ${rolling ? `${window}-match rolling ${passes ? 'shares' : 'averages'} using all matches played so far before the first full window` : 'per-match values'}${relative ? `, original values with team and selected benchmark references` : ''}`);
    chart.resize(); chart.update('none');
  }
}
const updateSeasonTrend = () => {
  // An unchecked checkbox submits nothing, so clear opponents unless it does.
  const selection = {'trend-sort': null, 'trend-order': null, opponents: null, ...Object.fromEntries(new FormData(trendControls))};
  // The Smoothing shown belongs to the chart that was shown, not to one just chosen.
  const {smoothing} = selection;
  delete selection.smoothing;
  update({...selection, [smoothingParam(currentParams())]: smoothing});
};
trendControls.addEventListener('submit', event => { event.preventDefault(); updateSeasonTrend(); });
// The chart card's controls sit outside the form but belong to it.
trendPanel.addEventListener('change', event => { if (event.target.form === trendControls) updateSeasonTrend(); });

export const view = {
  key: 'season-trend',
  draw: showSeasonTrend,
  links: [
    ['[data-trend-sort]', link => update(picks(link, ['trend-sort', 'trend-order']))],
  ],
};
