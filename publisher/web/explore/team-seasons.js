// Team-seasons: every team's every season.
import {leadMeasures, linkTo, picks, update, viewChoices} from './address.js';
import {nonPenalty} from './basis.js';
import {charts, clearsPins, color, commonOptions, goalsColor, keyboardAccess, scatterLayout, scatterMarks} from './charts.js';
import {newElement, teamName} from './elements.js';
import {pointRadius, rankingBar, rankingDomain, scatterGroup} from './geometry.js';
import {tableLabel, textOnBasis} from './labels.js';
import {common, root} from './loaded.js';
import {fixed, numberText, signed} from './numbers.js';
import {scatterDomain} from './team-values.js';

const archivePayload = common.teamSeasons;
const archiveControls = root.querySelector('[data-team-seasons-controls]');
// The chart card's controls submit with the form above them; its segmented
// controls are RadioNodeLists.
const archivePanel = root.querySelector('[data-panel="team-seasons"]');
const archiveDisplay = archiveControls.elements.namedItem('team-seasons-display');
const archiveMeasure = archiveControls.elements.namedItem('team-seasons-measure');
const archiveRankBy = archiveControls.elements.namedItem('team-seasons-rank-by');
const archivePenalties = root.querySelector('[data-team-seasons-penalties]');
const archiveMeasures = ['for', 'against', 'difference', 'points', ...leadMeasures];
const archiveRankBys = ['actual', 'expected', 'gap'];
const archiveLabels = ['Goals scored', 'Goals allowed', 'Goal differential', 'Points', 'Points won from behind', 'Points dropped from ahead'];
const archiveTie = (a, b) => a.season !== b.season ? (a.season > b.season ? -1 : 1) : a.name !== b.name ? (a.name < b.name ? -1 : 1) : a.id < b.id ? -1 : a.id === b.id ? 0 : 1;
const archiveMissing = (measure, np) => measure > 3 ? 'shots incomplete' : measure === 3 ? 'xPoints incomplete' : textOnBasis('xG incomplete', np);
const archiveLink = (params, changes) => {
  const target = new URLSearchParams(params);
  Object.entries(changes).forEach(([key, value]) => target.set(key, value));
  return target;
};
function clearArchiveIdentification(chart, redraw = true) {
  if (!chart) return;
  chart.archiveIdentified = [];
  root.querySelector('[data-team-seasons-identification]').hidden = true;
  root.querySelector('[data-team-seasons-identification]').replaceChildren();
  chart.canvas.setAttribute('aria-label', chart.archiveDescription);
  if (redraw) chart.update('none');
}
clearsPins(() => clearArchiveIdentification(charts.archiveScatter, Boolean(charts.archiveScatter?.archiveIdentified?.length)));
function archiveDescription(chart, index) {
  const row = chart.teamRows[index], v = row.values[chart.archiveMeasure];
  return `${row.name} · ${row.season}. Actual: ${fixed(v.actual)}. Expected: ${fixed(v.expected)}. Gap: ${signed(v.gap)} per match.${row.active ? ` In progress through ${row.played} matches.` : ''}`;
}
function identifyArchivePoint(chart, index) {
  if (index === undefined) { clearArchiveIdentification(chart); return; }
  const indexes = scatterGroup(scatterMarks(chart), index);
  chart.archiveIdentified = indexes;
  const label = root.querySelector('[data-team-seasons-identification]');
  label.replaceChildren();
  if (indexes.length > 1) label.append(newElement('p', `${indexes.length} team-seasons at this point`));
  indexes.forEach(i => {
    const row = chart.teamRows[i], v = row.values[chart.archiveMeasure];
    const line = newElement('p', undefined, 'explore-archive-identification');
    line.append(teamName(row), document.createTextNode(` · ${row.season} · Actual ${fixed(v.actual)} · Expected ${fixed(v.expected)} · Gap ${signed(v.gap)}${row.active ? ` · in progress through ${row.played} matches` : ''}`));
    label.append(line);
  });
  label.hidden = !indexes.length;
  chart.canvas.setAttribute('aria-label', `${chart.archiveDescription} ${indexes.map(i => archiveDescription(chart, i)).join(' ')}`);
  chart.update('none');
}
function createArchiveScatter(canvas) {
  const options = commonOptions();
  options.layout = scatterLayout();
  options.interaction = {mode: 'point', intersect: true};
  options.onClick = (event, elements, chart) => {
    const nearest = elements.map(mark => ({index: mark.index, point: chart.getDatasetMeta(0).data[mark.index]}))
      .sort((a, b) => Math.hypot(a.point.x - event.x, a.point.y - event.y) - Math.hypot(b.point.x - event.x, b.point.y - event.y))[0];
    identifyArchivePoint(chart, nearest?.index);
  };
  options.onHover = (_, elements, chart) => { chart.canvas.style.cursor = elements.length ? 'pointer' : ''; };
  options.plugins.tooltip.callbacks = {title: () => '', label: item => {
    const row = item.chart.teamRows[item.dataIndex], v = row.values[item.chart.archiveMeasure];
    return [`${row.name} · ${row.season}`, `Actual: ${fixed(v.actual)} per match`, `Expected: ${fixed(v.expected)} per match`, `Gap: ${signed(v.gap)} per match`, ...(row.active ? [`In progress through ${row.played} matches`] : [])];
  }};
  const axis = text => ({type: 'linear', grid: {color: color('--line')}, border: {display: false}, ticks: {maxTicksLimit: 6}, title: {display: true, text}});
  options.scales = {x: axis('Expected per match'), y: axis('Actual per match')};
  const chart = new Chart(canvas, {type: 'scatter', options, plugins: [{id: 'archiveScatterParity',
    afterLayout: chart => { chart.scatterPointRadius = pointRadius(scatterMarks(chart), chart.chartArea, 3, 6); },
    beforeDatasetsDraw(chart) {
      const {x, y} = chart.scales, ctx = chart.ctx;
      ctx.save(); ctx.strokeStyle = color('--muted'); ctx.lineWidth = 1.5; ctx.setLineDash([6, 5]);
      ctx.beginPath(); ctx.moveTo(x.getPixelForValue(x.min), y.getPixelForValue(x.min));
      ctx.lineTo(x.getPixelForValue(x.max), y.getPixelForValue(x.max)); ctx.stroke(); ctx.restore();
    },
    afterDatasetsDraw(chart) {
      const ctx = chart.ctx; ctx.save(); ctx.strokeStyle = color('--gold'); ctx.lineWidth = 2;
      (chart.archiveIdentified || []).forEach(index => {
        const point = chart.getDatasetMeta(0).data[index];
        ctx.beginPath(); ctx.arc(point.x, point.y, (chart.scatterPointRadius || 6) + 3, 0, Math.PI * 2); ctx.stroke();
      }); ctx.restore();
    },
  }], data: {labels: [], datasets: [{label: 'Team-seasons', data: [],
    pointRadius: context => context.chart.scatterPointRadius || 6,
    pointHoverRadius: context => (context.chart.scatterPointRadius || 6) + 2,
    pointHitRadius: 5, borderWidth: 2, borderColor: goalsColor,
    backgroundColor: context => context.chart.teamRows?.[context.dataIndex]?.active ? color('--panel') : goalsColor,
  }]}});
  keyboardAccess(chart, mark => archiveDescription(chart, mark.index));
  canvas.addEventListener('keydown', event => {
    if (!['Enter', ' '].includes(event.key)) return;
    event.preventDefault(); identifyArchivePoint(chart, chart.getActiveElements()[0]?.index);
  });
  return chart;
}
function showArchiveScatter(rows, measure, actualLabel, expectedLabel) {
  const placeable = rows.filter(row => row.values[measure].actual !== null && row.values[measure].expected !== null)
    .sort((a, b) => a.values[measure].expected - b.values[measure].expected || archiveTie(a, b));
  const empty = !placeable.length;
  root.querySelector('[data-team-seasons-scatter-wrap]').hidden = empty;
  root.querySelector('[data-team-seasons-scatter-empty]').hidden = !empty;
  const description = `Eligible regular-season team-seasons since 2016. One dot per team-season with complete expected data. Horizontal axis: ${expectedLabel} per match (expected). Vertical axis: ${actualLabel} per match (actual). Dashed diagonal: actual matches expected. Hollow dots are in-progress seasons.`;
  root.querySelector('[data-team-seasons-scatter-description]').textContent = description;
  const meaning = `Above: ${measure === 2 ? 'higher' : 'more'} ${actualLabel.toLowerCase()} than ${expectedLabel}; below: ${measure === 2 ? 'lower' : 'fewer'}.`;
  root.querySelector('[data-team-seasons-scatter-meaning]').textContent = `One dot per team-season; hollow dots are in progress. Dashed diagonal: actual matches expected. ${meaning}`;
  if (empty) return;
  const canvas = root.querySelector('[data-chart="team-seasons-scatter"]');
  const chart = charts.archiveScatter || (charts.archiveScatter = createArchiveScatter(canvas));
  chart.teamRows = placeable; chart.archiveMeasure = measure; chart.archiveDescription = description;
  clearArchiveIdentification(chart, false);
  const domain = measure === 3 ? {min: 0, max: 3} : scatterDomain(placeable, {index: measure}, 'per-match', true);
  chart.data.labels = placeable.map(row => `${row.name} · ${row.season}`);
  chart.data.datasets[0].data = placeable.map(row => ({x: row.values[measure].expected, y: row.values[measure].actual}));
  chart.options.scales.x.min = chart.options.scales.y.min = domain.min;
  chart.options.scales.x.max = chart.options.scales.y.max = domain.max;
  chart.options.scales.x.title.text = `${expectedLabel} per match (expected)`;
  chart.options.scales.y.title.text = `${actualLabel} per match (actual)`;
  chart.resize(); chart.update('none');
}
function showTeamSeasons(params) {
  const known = (choices, name) => choices.includes(params.get(name)) ? params.get(name) : viewChoices['team-seasons'][name];
  const measureKey = known(archiveMeasures, 'team-seasons-measure'), measure = archiveMeasures.indexOf(measureKey);
  const leads = leadMeasures.includes(measureKey), pointsOnly = leads || measureKey === 'points';
  const chosenScatter = params.get('team-seasons-display') === 'scatter', scatter = chosenScatter && !leads;
  const chosenBy = known(archiveRankBys, 'team-seasons-rank-by'), byKey = leads ? 'actual' : chosenBy, by = scatter ? 0 : archiveRankBys.indexOf(byKey);
  archivePanel.querySelector('[data-segmented="team-seasons-rank-by"]').hidden = scatter || leads;
  archivePanel.querySelector('[data-segmented="team-seasons-display"]').hidden = leads;
  root.querySelector('[data-team-seasons-chart]').hidden = scatter;
  root.querySelector('[data-team-seasons-scatter]').hidden = !scatter;
  archiveDisplay.value = chosenScatter ? 'scatter' : 'ranking';
  const np = !pointsOnly && params.get('penalties') === 'exclude';
  const records = np ? archivePayload.nonPenalty : archivePayload.all;
  const rows = records.filter(row => row.values[measure].eligible);
  const rank = row => row.values[measure].ranks[by];
  const ranked = rows.filter(row => rank(row)).sort((a, b) => rank(a) - rank(b) || archiveTie(a, b));
  const missing = rows.filter(row => scatter ? row.values[measure].expected === null : !rank(row));
  const missingLabel = archiveMissing(measure, np);
  archiveMeasure.value = measureKey; archiveRankBy.value = chosenBy;
  archivePenalties.disabled = pointsOnly; archivePenalties.checked = np;
  root.querySelector('[data-team-seasons-penalties-control]').hidden = pointsOnly;
  root.querySelector('[data-team-seasons-points-note]').hidden = !pointsOnly || !nonPenalty;
  const actualLabel = textOnBasis(archiveLabels[measure], np), expectedLabel = textOnBasis(['xG', 'xG allowed', 'xGD', 'xPoints'][measure], np);
  const companionLabel = by === 1 ? actualLabel : expectedLabel;
  const headingMeasure = by === 1 ? `Expected ${actualLabel.toLowerCase()}` : by === 2 ? `${actualLabel} compared with expected,` : actualLabel;
  const heading = scatter ? `${actualLabel} vs expected per match, since 2016` : `${headingMeasure} per match, since 2016`;
  root.querySelector('[data-team-seasons-title]').textContent = heading;
  root.querySelector('[data-team-seasons-chart]').setAttribute('aria-label', `${heading}, ${leads ? 'ranked' : `ranked ${byKey} values with comparisons`}`);
  const note = root.querySelector('[data-team-seasons-missing]');
  note.hidden = !missing.length;
  note.textContent = missing.length ? `${missing.length} team-seasons have ${missingLabel} ${scatter ? 'and cannot be plotted. Their actual values remain in the table.' : leads ? 'and are not ranked. They appear last in the table.' : 'and are not ranked. Their actual values appear last in the table.'}` : '';
  root.querySelector('[data-team-seasons-standing-note]').textContent = `Regular-season rates adjust for matches played, not opponents or era; this is not a judgment of the best team. Active seasons enter once every team has 10 valid matches; hollow ${scatter ? 'dots' : 'bars'} are in progress.`;
  const leadHelp = root.querySelector('[data-team-seasons-lead-help]');
  leadHelp.hidden = !leads;
  leadHelp.textContent = {
    'won-from-behind': '3 points for a win, or 1 for a draw, after trailing at any time. Choose a team-season to see its matches.',
    'dropped-from-ahead': '2 points for a draw, or 3 for a loss, after leading at any time. Fewest rank first. Choose a team-season to see its matches.',
  }[measureKey] || '';
  const gapHelp = root.querySelector('[data-team-seasons-gap-help]');
  gapHelp.hidden = scatter || by !== 2;
  gapHelp.textContent = `Gap is actual − expected. Positive means above expected; negative means below expected.${measure === 1 ? ' Fewer goals allowed than expected rank first.' : ''}`;
  let high = ['Most goals scored per match', 'Fewest goals allowed per match', 'Highest goal differential per match', 'Highest points per match', 'Most points won from behind per match', 'Fewest points dropped from ahead per match'][measure];
  let low = ['Fewest goals scored per match', 'Most goals allowed per match', 'Lowest goal differential per match', 'Lowest points per match', 'Fewest points won from behind per match', 'Most points dropped from ahead per match'][measure];
  if (by === 1) { high = `Expected: ${high}`; low = `Expected: ${low}`; }
  if (by === 2) {
    high = measure === 1 ? 'Fewest goals allowed relative to expected' : 'Most above expected';
    low = measure === 1 ? 'Most goals allowed relative to expected' : 'Most below expected';
  }
  const endText = text => textOnBasis(np ? text.replaceAll('goals', 'non-penalty goals') : text, np);
  root.querySelector('[data-team-seasons-high]').textContent = endText(high);
  const numbers = ranked.flatMap(row => by === 2 ? [row.values[measure].gap] : [row.values[measure].actual, row.values[measure].expected]).filter(value => value !== null);
  const domain = rankingDomain(numbers, by === 2 || measure === 2, measure === 3 && by !== 2);
  const axis = root.querySelector('[data-team-seasons-axis]');
  axis.replaceChildren(newElement('span', numberText(domain.min)), newElement('span', domain.min === 0 ? 'Per match' : 'Per match · 0 at center'), newElement('span', numberText(domain.max)));
  root.querySelector('[data-team-seasons-low]').textContent = endText(low);
  // Who led is told match by match, so these lead to the matches.
  const matchesLink = row => {
    const link = newElement('a'); link.dataset.teamSeasonLink = '';
    linkTo(link, {view: 'season-trend', team: row.id, season: row.season, 'trend-view': 'comebacks', ...(params.get('penalties') === 'exclude' ? {penalties: 'exclude'} : {})});
    return link;
  };
  const visible = ranked.length > 20 ? [...ranked.slice(0, 10), ...ranked.slice(-10)] : ranked;
  const bars = visible.map(row => {
    const v = row.values[measure], value = v[archiveRankBys[by]], companion = by === 2 || leads ? null : by === 1 ? v.actual : v.expected;
    const geometry = rankingBar(value, companion, domain);
    const item = newElement('li', undefined, `explore-archive-bar${value < 0 ? ' is-negative' : ''}${row.active ? ' is-active' : ''}${value === 0 ? ' is-zero' : ''}`);
    item.dataset.teamSeasonsRow = ''; item.dataset.teamId = row.id; item.dataset.season = row.season;
    const label = newElement('span', undefined, 'explore-archive-label');
    const identity = leads ? matchesLink(row) : newElement('span');
    identity.className = 'explore-archive-identity';
    identity.append(teamName(row), newElement('span', `· ${row.season}`));
    label.append(newElement('span', `${rank(row)}.`, 'explore-archive-rank'), identity);
    if (row.active) label.append(newElement('small', `in progress through ${row.played} matches`));
    const track = newElement('span', undefined, 'explore-archive-track'); track.setAttribute('aria-hidden', 'true');
    const zero = newElement('span', undefined, 'explore-archive-zero'); zero.style.left = `${geometry.zero}%`;
    const bar = newElement('i'); bar.style.left = `${geometry.left}%`; bar.style.width = `${geometry.width}%`; track.append(zero, bar);
    if (companion !== null) { const marker = newElement('b', undefined, 'explore-archive-marker'); marker.style.left = `${geometry.marker}%`; track.append(marker); }
    const values = newElement('span', undefined, 'explore-archive-numbers'); values.append(newElement('strong', by === 2 ? signed(value) : fixed(value)));
    if (by !== 2 && !leads) values.append(newElement('small', companion === null ? missingLabel : `${companionLabel} ${fixed(companion)}`));
    item.append(label, track, values); return item;
  });
  const legend = root.querySelector('[data-team-seasons-legend]');
  const sample = className => {
    const swatch = newElement('span', undefined, className); swatch.setAttribute('aria-hidden', 'true'); return swatch;
  };
  const drawn = visible.map(row => row.values[measure][archiveRankBys[by]]);
  legend.replaceChildren(); legend.hidden = leads;
  if (drawn.some(value => value > 0)) legend.append(sample('explore-archive-bar-swatch'));
  if (drawn.some(value => value < 0)) legend.append(sample('explore-archive-bar-swatch is-negative'));
  legend.append(by === 2 ? 'Actual − expected' : `${by === 1 ? 'Expected' : 'Actual'} · `);
  if (by !== 2) legend.append(sample('explore-archive-marker-swatch'), ` ${companionLabel}`);
  const split = Math.min(10, Math.ceil(bars.length / 2));
  root.querySelector('[data-team-seasons-bars="high"]').replaceChildren(...bars.slice(0, split));
  root.querySelector('[data-team-seasons-bars="low"]').replaceChildren(...bars.slice(split));
  const more = Math.max(0, ranked.length - 20), breakRow = root.querySelector('[data-team-seasons-break]');
  breakRow.hidden = !more;
  const breakButton = newElement('button', `${more} more team-seasons in the table`); breakButton.type = 'button';
  breakButton.addEventListener('click', () => {
    root.querySelector('[data-team-seasons-values]').open = true;
    const table = root.querySelector('[data-team-seasons-table]'); table.focus(); table.scrollIntoView({block: 'start'});
  });
  breakRow.replaceChildren(breakButton);
  root.querySelector('[data-team-seasons-chart-empty]').hidden = !!ranked.length;
  root.querySelector('[data-team-seasons-summary]').textContent = tableLabel(rows.length, 'team-season');
  const expanded = params.has('team-seasons-sort') || params.has('team-seasons-order');
  root.querySelector('[data-team-seasons-values]').open = expanded;
  // A sort by a column that this measure doesn't have falls back to rank.
  const sortable = !leads || !['expected', 'gap'].includes(params.get('team-seasons-sort'));
  const column = sortable && params.get('team-seasons-sort') || 'rank', order = sortable && params.get('team-seasons-order') || 'asc';
  for (const [key, value] of [['team-seasons-sort', column], ['team-seasons-order', order]]) {
    const input = archiveControls.elements.namedItem(key); input.value = value; input.disabled = !expanded;
  }
  root.querySelectorAll('[data-team-seasons-sort]').forEach(link => {
    const key = link.dataset.teamSeasonsSort, active = key === column;
    link.parentElement.hidden = leads && ['expected', 'gap'].includes(key);
    if (key === 'actual') { link.textContent = leads ? 'Per match' : 'Actual'; link.setAttribute('aria-label', leads ? 'Sort by points per match' : 'Sort by Actual'); }
    link.parentElement.setAttribute('aria-sort', active ? (order === 'asc' ? 'ascending' : 'descending') : 'none');
    linkTo(link, archiveLink(params, {view: 'team-seasons', 'team-seasons-sort': link.dataset.teamSeasonsSort, 'team-seasons-order': active && order === 'asc' ? 'desc' : 'asc'}));
  });
  const value = row => column === 'rank' ? rank(row) : column === 'team' ? row.name : ['season', 'played'].includes(column) ? row[column] : row.values[measure][column];
  rows.sort((a, b) => {
    if (!!rank(a) !== !!rank(b)) return rank(a) ? -1 : 1;
    const x = value(a), y = value(b);
    if ((x === null) !== (y === null)) return x === null ? 1 : -1;
    if (x !== null && x !== y) return (x < y ? -1 : 1) * (order === 'asc' ? 1 : -1);
    return archiveTie(a, b);
  });
  root.querySelector('[data-team-seasons-table-caption]').textContent = `${actualLabel} per match. ${leads ? '' : `Expected: ${expectedLabel}. Gap: actual − expected. `}Tied rows share a competition rank.`;
  if (scatter) showArchiveScatter(rows, measure, actualLabel, expectedLabel);
  const tableBody = root.querySelector('[data-team-seasons-rows]');
  tableBody.replaceChildren(...rows.map(row => {
    const v = row.values[measure], tr = newElement('tr'); tr.dataset.teamId = row.id; tr.dataset.season = row.season;
    tr.append(newElement('td', rank(row) || missingLabel));
    const th = newElement('th'); th.scope = 'row'; tr.append(th);
    if (leads) {
      const link = matchesLink(row); link.append(teamName(row)); link.setAttribute('aria-label', `${row.name}, ${row.season}`); th.append(link);
    } else th.append(teamName(row));
    tr.append(newElement('td', `${row.season}${row.active ? ` (in progress through ${row.played} matches)` : ''}`), newElement('td', row.played));
    for (const key of leads ? ['actual'] : ['actual', 'expected', 'gap']) tr.append(newElement('td', v[key] === null ? key === 'actual' ? 'Unavailable' : missingLabel : key === 'gap' ? signed(v[key]) : fixed(v[key])));
    return tr;
  }));

}
const changeArchive = event => {
  const measure = archiveMeasure.value;
  const changes = {view: 'team-seasons', 'team-seasons-measure': measure, 'team-seasons-rank-by': archiveRankBy.value};
  // A measure change resets the basis; a penalties change owns its own value.
  changes.penalties = measure === 'points' || leadMeasures.includes(measure) || event.target.name === 'team-seasons-measure' || !archivePenalties.checked ? null : 'exclude';
  update(changes);
};
archiveControls.addEventListener('submit', event => { event.preventDefault(); changeArchive(event); });
// The chart choice keeps every other selection; Ranking is the default.
archivePanel.addEventListener('change', event => {
  if (event.target.form !== archiveControls) return;
  if (event.target.name === 'team-seasons-display') update({view: 'team-seasons', 'team-seasons-display': archiveDisplay.value === 'ranking' ? null : archiveDisplay.value});
  else changeArchive(event);
});

export const view = {
  key: 'team-seasons',
  draw: showTeamSeasons,
  links: [
    ['[data-team-seasons-display]', link => update({view: 'team-seasons', 'team-seasons-display': link.dataset.teamSeasonsDisplay === 'ranking' ? null : 'scatter'})],
    ['[data-team-seasons-sort]', link => update({view: 'team-seasons', ...picks(link, ['team-seasons-sort', 'team-seasons-order'])})],
  ],
};
