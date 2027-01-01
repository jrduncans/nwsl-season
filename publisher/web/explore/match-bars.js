// The tiles, and a bar for each match, for Match by match and Head to head.
import {T, nonPenalty} from './basis.js';
import {canvasFont, chartFont, charts, color, commonOptions, keyboardAccess, matchFooter, opensMatches} from './charts.js';
import {newElement} from './elements.js';
import {goalGap, headToHeadGeometry, headToHeadHit, headToHeadLabels, marginAxis, pointsBarAxis, pointsGap, shareAxis} from './geometry.js';
import {textOnBasis} from './labels.js';
import {root} from './loaded.js';
import * as marginsData from './margins.js';
import {fixed, numberText, percent, signed, signedDecimal, signedNumber} from './numbers.js';
import {stripesOf} from '../stripes.js';

// "Goals scored" becomes "Adjusted goals scored"; xG and npxG keep their case.
export const adjustedLabel = label => `Adjusted ${/^(np)?xG/.test(label) ? label : label[0].toLowerCase() + label.slice(1)}`;
export function opponentFactorLines(row) {
  if (!row.official) return [];
  const factor = value => row.opponents ? value.toFixed(2) : 'Unavailable';
  return [`Opponent defense × venue × rest: ${factor(row.opponents?.scored)}`, `Opponent attack × venue × rest: ${factor(row.opponents?.allowed)}`];
}
// Adjusted tiles total opponent-adjusted points in the same lines.
export function showPointsTiles(container, rows, unit, shown, adjusted = false) {
  container.hidden = !shown || !rows.length;
  if (!shown) return;
  container.replaceChildren(...['All', 'Home', 'Away'].map(venue => {
    const matches = rows.filter(row => venue === 'All' || row.venue === venue), n = matches.length;
    const covered = matches.filter(row => row.xpoints != null), complete = n > 0 && covered.length === n;
    const actual = matches.reduce((sum, row) => sum + row.points, 0);
    const expected = covered.reduce((sum, row) => sum + row.xpoints, 0), gap = actual - expected;
    const tile = newElement('div'); tile.className = 'explore-h2h-tile explore-points-tile'; tile.dataset.pointsTile = venue;
    const label = newElement('div'); label.className = 'explore-h2h-tile-label';
    if (venue !== 'All') { const swatch = newElement('i'); swatch.dataset.h2hEncoding = venue.toLowerCase(); swatch.setAttribute('aria-hidden', 'true'); label.append(swatch); }
    label.append(venue);
    if (adjusted && matches.some(row => row.points == null)) { tile.append(label, newElement('strong', 'Points unavailable')); return tile; }
    const total = newElement('strong', n ? `${adjusted ? fixed(actual) : actual} ` : unit === 'match' ? 'No matches' : 'No meetings');
    if (n) total.append(newElement('span', `vs ${complete ? fixed(expected) + ' xPoints' : 'xPoints incomplete'}`));
    tile.append(label, total);
    if (n) tile.append(newElement('div', complete ? `${fixed(Math.abs(gap))} ${gap < 0 ? 'below' : 'above'} expected` : 'xPoints incomplete'));
    // Coverage is stated only when it qualifies the totals.
    if (n && !complete) { const coverage = newElement('div', `${covered.length} of ${n} ${unit === 'match' ? 'matches' : 'meetings'}`); coverage.className = 'note'; tile.append(coverage); }
    return tile;
  }));
}
export function showLeadTiles(container, matches, shown) {
  container.hidden = !shown || !matches.some(match => match.led);
  if (container.hidden) return;
  container.replaceChildren(...marginsData.summarizeLeads(matches).map(({label: venue, played, known, won, dropped, led, trailed}) => {
    const tile = newElement('div'); tile.className = 'explore-h2h-tile explore-lead-tile'; tile.dataset.leadTile = venue;
    const label = newElement('div'); label.className = 'explore-h2h-tile-label';
    if (venue !== 'All') { const swatch = newElement('i'); swatch.dataset.h2hEncoding = venue.toLowerCase(); swatch.setAttribute('aria-hidden', 'true'); label.append(swatch); }
    label.append(venue); tile.append(label);
    if (!known) { tile.append(newElement('div', played ? 'Unknown' : 'No matches')); return tile; }
    for (const [points, text] of [[won, 'won from behind'], [dropped, 'dropped from ahead']]) {
      const line = newElement('div'); line.append(newElement('strong', String(points)), ` ${text}`); tile.append(line);
    }
    tile.append(newElement('div', `Trailed in ${trailed}, led in ${led}`));
    if (known < played) { const coverage = newElement('div', `Incomplete: ${known} of ${played} matches`); coverage.className = 'note'; tile.append(coverage); }
    return tile;
  }));
}
export function showPassesTiles(container, matches, shown) {
  container.hidden = !shown || !matches.some(match => match.passes);
  if (container.hidden) return;
  container.replaceChildren(...marginsData.summarizePasses(matches).map(({label: venue, played, known, share, more}) => {
    const tile = newElement('div'); tile.className = 'explore-h2h-tile explore-lead-tile'; tile.dataset.passesTile = venue;
    const label = newElement('div'); label.className = 'explore-h2h-tile-label';
    if (venue !== 'All') { const swatch = newElement('i'); swatch.dataset.h2hEncoding = venue.toLowerCase(); swatch.setAttribute('aria-hidden', 'true'); label.append(swatch); }
    label.append(venue); tile.append(label);
    if (!known) { tile.append(newElement('div', played ? 'Unavailable' : 'No matches')); return tile; }
    const total = newElement('div'); total.append(newElement('strong', percent(share)), ' of passes');
    tile.append(total, newElement('div', `More than the opponent in ${more} of ${known}`));
    if (known < played) { const coverage = newElement('div', `Incomplete: ${known} of ${played} matches`); coverage.className = 'note'; tile.append(coverage); }
    return tile;
  }));
}
export function showMarginTiles(container, matches, np, shown, unit = 'match', adjusted = false) {
  container.hidden = !shown || !matches.length;
  if (!shown) return;
  const basis = {nonPenalty: np, xgLabel: textOnBasis('xG', np), adjusted};
  container.replaceChildren(...marginsData.summarize(matches).map(total => {
    const view = marginsData.format(total, basis, unit), venue = view.label;
    const tile = newElement('div'); tile.className = 'explore-h2h-tile explore-margin-tile'; tile.dataset.h2hTile = venue;
    const label = newElement('div'); label.className = 'explore-h2h-tile-label';
    if (venue !== 'All') { const swatch = newElement('i'); swatch.dataset.h2hEncoding = venue.toLowerCase(); swatch.setAttribute('aria-hidden', 'true'); label.append(swatch); }
    label.append(document.createTextNode(venue)); tile.append(label);
    const wdl = newElement('strong', view.record); wdl.className = 'explore-h2h-wdl';
    wdl.setAttribute('aria-label', view.recordLabel); tile.append(wdl);
    tile.append(newElement('div', view.rate), newElement('div', view.goals));
    if (view.coverage) tile.append(newElement('div', view.coverage));
    const xg = newElement('div', view.xg); xg.className = 'explore-margin-xg'; tile.append(xg);
    if (view.xgCoverage) tile.append(newElement('div', view.xgCoverage));
    tile.append(newElement('div', view.matches)); return tile;
  }));
}
export function showGoalGapTiles(container, matches, np, unit, shown) {
  container.hidden = !shown || !matches.length;
  if (!shown) return;
  container.replaceChildren(...marginsData.summarize(matches).map(total => {
    const view = marginsData.formatGoalGap(total, {nonPenalty: np, xgLabel: textOnBasis('xG', np)}, unit);
    const tile = newElement('div'); tile.className = 'explore-h2h-tile explore-goal-gap-tile'; tile.dataset.goalGapTile = view.label;
    const label = newElement('div'); label.className = 'explore-h2h-tile-label';
    if (view.label !== 'All') { const swatch = newElement('i'); swatch.dataset.h2hEncoding = view.label.toLowerCase(); swatch.setAttribute('aria-hidden', 'true'); label.append(swatch); }
    label.append(view.label); tile.append(label);
    if (view.empty) tile.append(newElement('div', view.empty));
    for (const side of view.sides) {
      const block = newElement('div'); block.className = 'explore-goal-gap-side';
      const heading = newElement('span', side.heading); heading.className = 'explore-goal-gap-heading';
      block.append(heading, newElement('strong', side.value));
      if (side.gap) block.append(newElement('span', side.gap));
      tile.append(block);
    }
    for (const text of [view.coverage, view.splitCoverage].filter(Boolean)) { const line = newElement('div', text); line.className = 'note'; tile.append(line); }
    return tile;
  }));
}
// One entry per bar layout: its series per panel, and the text and tick
// format each panel carries. `sides` is how many bar series a panel draws.
function matchBarMode({goalGaps, mirrored, pointsBars, comebacks, passes, np, xg, adjusted = false}) {
  const {goals, xg: xgPair, goalMargin, xgMargin} = marginsData;
  if (pointsBars) {
    // Opponent-adjusted points, then xPoints, on one fixed whole-point scale.
    return {
      series: ['actual', 'expected'].map(key => [matches => matches.map(row => row.values[marginsData.measure.points][key] ?? null)]),
      label: i => i ? 'xPoints' : 'Points',
      seriesLabel: label => label,
      direction: i => `up: more ${i ? 'xPoints' : 'points'}`,
      tick: numberText,
      axis: pointsBarAxis,
      grouped: true,
    };
  }
  if (passes) {
    return {
      series: [[matches => matches.map(row => marginsData.shareOfPasses([row]))]],
      label: () => 'Share of passes',
      seriesLabel: label => label,
      direction: () => 'up: more passes than the opponent; down: fewer',
      tick: value => `${value}%`,
      axis: shareAxis,
      middle: 50,
      grouped: true,
    };
  }
  if (comebacks) {
    // A match without either has no bar, and the zero line shows. Null and 0 look
    // the same, so a warning above the chart names the matches that aren't known.
    const side = (measure, sign) => matches => matches.map(row => sign * row.values[measure].actual || null);
    return {
      series: [[side(marginsData.measure.won, 1), side(marginsData.measure.dropped, -1)]],
      label: () => 'Points won from behind and dropped from ahead',
      seriesLabel: (_, index) => index ? 'Dropped from ahead' : 'Won from behind',
      direction: () => 'up: won from behind; down: dropped from ahead; dot above zero: trailed and lost; dot below zero: led and won',
      tick: value => String(Math.abs(value)),
      axis: () => ({min: -3, max: 3, decimals: 0, ticks: [-3, -2, -1, 0, 1, 2, 3]}),
      grouped: false,
    };
  }
  if (mirrored) {
    // Preserve nulls before negating allowed counts so an uncovered match stays empty.
    const side = (read, index) => matches => matches.map(row => { const value = read(row)[index]; return value === null ? null : index ? -value : value; });
    return {
      series: [goals, xgPair].map(read => [side(read, 0), side(read, 1)]),
      label: i => textOnBasis(i ? 'xG' : 'Goals', np),
      seriesLabel: (label, index) => `${label} ${index ? 'allowed' : 'for'}`,
      direction: i => `Up: ${i ? xg + ' for' : 'scored'}; Down: ${i ? xg + ' allowed' : 'allowed'}`,
      tick: (value, decimals) => Math.abs(value).toFixed(decimals),
      grouped: false,
    };
  }
  const single = goalGaps
    ? [0, 1].map(index => matches => matches.map(row => goalGap(goals(row), xgPair(row), index)))
    : [matches => matches.map(goalMargin), matches => matches.map(xgMargin)];
  return {
    series: single.map(read => [read]),
    label: i => goalGaps ? textOnBasis(i ? 'Goals against − xG against' : 'Goals for − xG for', np) : i ? `${xg} margin` : np ? 'Non-penalty goal margin' : 'Goal margin',
    seriesLabel: label => label,
    direction: i => goalGaps ? textOnBasis(i ? 'Above zero: more goals conceded than xG allowed.' : 'Above zero: more goals scored than xG.', np) : i ? `up: more ${xg} for; zero: level; down: more ${xg} against` : np || adjusted ? 'zero: level' : 'up: win; zero: draw; down: loss',
    tick: signedDecimal,
    grouped: true,
  };
}
export function showMatchBarPanels({panels, matches, description, nonPenalty: np, matchNumbers, inspection = headToHeadInspection, goalGaps = false, mirrored = false, pointsBars = false, comebacks = false, passes = false, adjusted = false, opponentLogos = null}) {
  const xg = textOnBasis('xG', np), mode = matchBarMode({goalGaps, mirrored, pointsBars, comebacks, passes, np, xg, adjusted});
  if (adjusted) { const label = mode.label; mode.label = i => adjustedLabel(label(i)); }
  const values = mode.series.map(panel => panel.map(read => read(matches)));
  const axis = (mode.axis || marginAxis)(...values.map(panel => panel.flat()));
  panels.forEach(({canvas: name, key}, i) => {
    const canvas = root.querySelector(`[data-chart="${name}"]`);
    const chart = charts[key] || (charts[key] = createHeadToHead(canvas, matchNumbers, inspection));
    chart.inspection = inspection;
    chart.meetings = matches;
    chart.data.labels = matches.map((_, index) => String(index));
    const label = mode.label(i);
    chart.middle = mode.middle || 0;
    chart.data.datasets = values[i].map((data, index) => ({data, base: chart.middle, label: mode.seriesLabel(label, index), ...venueBarStyle(canvas), grouped: mode.grouped}));
    Object.assign(chart.options.scales.y, {min: axis.min, max: axis.max,
      afterBuildTicks: scale => { scale.ticks = axis.ticks.map(value => ({value})); },
      afterFit: scale => { scale.width = 40; },
      ticks: {callback: value => mode.tick(value, axis.decimals)}});
    canvas.setAttribute('aria-label', `${description}: ${label}, each ${matchNumbers ? 'match' : 'meeting'}; ${mode.direction(i)}; home solid blue, away striped orange`);
    chart.leadMarks = comebacks ? matches.map(row => marginsData.leadMarks(row.values[marginsData.measure.points].actual, row.led)) : null;
    chart.opponentLogos = opponentLogos;
    syncOpponentLogoRow(chart);
    chart.resize(); chart.update('none');
  });
}
// Points − xPoints always spans the fixed −3 to +3 range; label every whole
// point, signed like the other gap axes.
export function pointsGapAxis(chart) {
  const {extent} = headToHeadGeometry([], chart.width, chart.height, 'points');
  const ticks = Array.from({length: 2 * extent + 1}, (_, index) => index - extent);
  Object.assign(chart.options.scales.y, {min: -extent, max: extent,
    afterBuildTicks: scale => { scale.ticks = ticks.map(value => ({value})); },
    ticks: {callback: signedNumber}});
}
export function showSeasonPointsChart(matches, team, season, opponentLogos) {
  const canvas = root.querySelector('[data-chart="season-points-gap"]');
  const chart = charts.seasonPointsGap || (charts.seasonPointsGap = createHeadToHead(canvas, true));
  chart.meetings = matches.map((match, index) => ({...match, date: `Match ${index + 1} · ${match.date}`, pointsView: true, points: match.values[3].actual, xpoints: match.values[3].expected, result: {3: 'Win', 1: 'Draw', 0: 'Loss'}[match.values[3].actual]}));
  chart.data.labels = matches.map((_, index) => String(index + 1));
  chart.data.datasets[0].data = chart.meetings.map(row => pointsGap(row.points, row.xpoints));
  chart.data.datasets[0].label = 'Points − xPoints';
  pointsGapAxis(chart);
  canvas.setAttribute('aria-label', `${team.name}, ${season}: points minus xPoints, each match; above zero: more points than xPoints; below zero: fewer; home solid blue, away striped orange`);
  chart.opponentLogos = opponentLogos;
  syncOpponentLogoRow(chart);
  chart.resize(); chart.update('none');
}
export const goalSideGapText = (row, side) => { const gap = goalGap(row.basisGoals, row.xg, side); return gap === null ? 'Unavailable' : signed(gap); };
const goalGapDescription = row => [
  `${row.np ? 'Non-penalty goals' : 'Goals'}: ${row.basisGoals[0] === null ? 'Unavailable' : row.basisGoals.join('–')}`,
  `${row.xgLabel} for: ${row.xg[0] === null ? 'Unavailable' : fixed(row.xg[0])}`,
  `${row.xgLabel} against: ${row.xg[1] === null ? 'Unavailable' : fixed(row.xg[1])}`,
  `${textOnBasis('Goals for − xG for', row.np)}: ${goalSideGapText(row, 0)}`,
  `${textOnBasis('Goals against − xG against', row.np)}: ${goalSideGapText(row, 1)}`];
export const pointGapText = row => row.xpoints == null ? 'Unavailable' : signed(row.points - row.xpoints);
const pointsDescription = row => [`Points: ${row.points}`, `xPoints: ${row.xpoints == null ? 'Unavailable' : fixed(row.xpoints)}`, `Points − xPoints: ${pointGapText(row)}`];
const goalMarginText = row => row.basisGoals[0] === null ? 'Unavailable' : signedNumber(row.basisGoals[0] - row.basisGoals[1]);
const headToHeadExpectedDescription = row => row.pointsView ? pointsDescription(row) : row.both ? goalGapDescription(row) : [
  ...(row.np ? [`Non-penalty goals: ${row.basisGoals[0] === null ? 'Unavailable' : row.basisGoals.join('–')}`] : []),
  `${row.np ? 'Non-penalty goal margin' : 'Goal margin'}: ${goalMarginText(row)}`,
  `${row.xgLabel} for: ${row.xg[0] === null ? 'Unavailable' : fixed(row.xg[0])}`,
  `${row.xgLabel} against: ${row.xg[1] === null ? 'Unavailable' : fixed(row.xg[1])}`,
  `${row.xgLabel} margin: ${row.expectedMargin === null ? 'Unavailable' : signed(row.expectedMargin)}`,

];
export const headToHeadDescription = row => [`${row.date}${row.active ? ' · season in progress' : ''} · ${row.venue} · ${row.opponent} · ${row.score} · ${row.result}`, ...headToHeadExpectedDescription(row)].join(' · ');
function headToHeadInspection(row) {
  return {title: row.date, lines: [...(row.active ? ['season in progress'] : []), row.venue, row.opponent, `${row.score} · ${row.result}`, ...headToHeadExpectedDescription(row)]};
}
// An opponent-adjusted row carries its official match: tooltips show the
// official value, then the adjusted one, then the factors.
const besideAdjusted = (row, read, format, adjustedFormat = format) => {
  const text = (value, as) => value === null ? 'Unavailable' : as(value);
  const official = text(read(row.official || row), format);
  return row.official ? `${official} · adjusted ${text(read(row), adjustedFormat)}` : official;
};
// Results stay official; an adjusted row's points are shifted.
export const matchResult = row => ({3: 'Win', 1: 'Draw', 0: 'Loss'}[(row.official || row).values[marginsData.measure.points].actual]);
export function seasonPointsInspection(row, index) {
  const points = match => match.values[marginsData.measure.points];
  return {title: `Match ${index + 1} · ${row.date}`, lines: [row.venue, row.opponent, `${row.score} · ${matchResult(row)}`,
    `Points: ${besideAdjusted(row, match => points(match).actual, String, fixed)}`,
    `xPoints: ${besideAdjusted(row, match => points(match).expected ?? null, fixed)}`,
    ...(row.official ? [`Average team's expected points: ${row.opponents ? `${fixed(row.opponents.expectedPoints)} (season average ${fixed(row.averagePoints)})` : 'Unavailable'}`] : [])]};
}
export function seasonLeadsInspection(row, index) {
  return {title: `Match ${index + 1} · ${row.date}`, lines: [row.venue, row.opponent, `${row.score} · ${matchResult(row)}`,
    ...marginsData.leadStory(row.values[marginsData.measure.points].actual, row.led)]};
}
/** What a team's share was, and the passes that it's of. */
export function passesLines(matches) {
  const share = marginsData.shareOfPasses(matches);
  if (share === null) return ['Share of passes: Unavailable'];
  const [own, other] = [0, 1].map(side => matches.reduce((sum, row) => sum + row.passes[side], 0));
  return [`Share of passes: ${percent(share)}`, `Passes tried: ${own}–${other}`];
}
export function seasonPassesInspection(row, index) {
  return {title: `Match ${index + 1} · ${row.date}`, lines: [row.venue, row.opponent, `${row.score} · ${matchResult(row)}`, ...passesLines([row])]};
}
export function seasonMarginInspection(row, index) {
  const goals = marginsData.goals(row.official || row);
  const result = matchResult(row);
  const label = T('xG');
  return {title: `Match ${index + 1} · ${row.date}`, lines: [row.venue, row.opponent, `${row.score} · ${result}`,
    ...(nonPenalty ? [`Non-penalty goals: ${goals[0] === null ? 'Unavailable' : goals.join('–')}`] : []),
    `${T('Goal margin')}: ${besideAdjusted(row, marginsData.goalMargin, signedNumber, signed)}`,
    `${label} for: ${besideAdjusted(row, match => marginsData.xg(match)[0], fixed)}`, `${label} against: ${besideAdjusted(row, match => marginsData.xg(match)[1], fixed)}`,
    `${label} margin: ${besideAdjusted(row, marginsData.xgMargin, signed)}`, ...opponentFactorLines(row)]};
}
export function seasonBalanceInspection(row, index) {
  const goals = marginsData.goals(row.official || row);
  const result = matchResult(row);
  return {title: `Match ${index + 1} · ${row.date}`, lines: [row.venue, row.opponent, `${row.score} · ${result}`,
    ...(nonPenalty ? [`Non-penalty goals: ${goals[0] === null ? 'Unavailable' : goals.join('–')}`] : []),
    ...(row.official ? [0, 1].map(side => `${T('Goals')} ${side ? 'against' : 'for'}: ${besideAdjusted(row, match => marginsData.goals(match)[side], String, fixed)}`) : []),
    `${T('xG')} for: ${besideAdjusted(row, match => marginsData.xg(match)[0], fixed)}`, `${T('xG')} against: ${besideAdjusted(row, match => marginsData.xg(match)[1], fixed)}`,
    ...opponentFactorLines(row)]};
}
export function seasonGoalGapInspection(row, index) {
  const result = matchResult(row);
  return {title: `Match ${index + 1} · ${row.date}`, lines: [row.venue, row.opponent, `${row.score} · ${result}`,
    ...goalGapDescription({basisGoals: marginsData.goals(row), xg: marginsData.xg(row), xgLabel: T('xG'), np: nonPenalty})]};
}
// Use Chart.js's event and tooltip lifecycle, with the full-height nearest
// column geometry shared by pointer, touch and geometry tests.
Chart.Interaction.modes.headToHead = (chart, event) => {
  const columns = chart.getDatasetMeta(0).data.map(bar => ({center: bar.x}));
  const index = headToHeadHit(columns, chart.chartArea, event);
  return index === null ? [] : [{element: chart.getDatasetMeta(0).data[index], datasetIndex: 0, index}];
};
Chart.Tooltip.positioners.headToHead = function(items) {
  if (!items.length) return false;
  const bar = items[0].element;
  return {x: bar.x, y: bar.y, xAlign: bar.x < this.chart.width / 2 ? 'left' : 'right', yAlign: 'center'};
};
function venueBarStyle(canvas) {
  const stripes = stripesOf(canvas.getContext('2d'), color('--paper'), color('--h2h-away'));
  const away = context => context.chart.meetings?.[context.dataIndex]?.venue === 'Away';
  const home = color('--h2h-home'), awayInk = color('--h2h-away');
  const fill = context => away(context) ? stripes : home;
  const outline = context => away(context) ? 1 : 0;
  return {backgroundColor: fill, hoverBackgroundColor: fill, borderColor: awayInk, hoverBorderColor: awayInk, borderWidth: outline, hoverBorderWidth: outline, borderSkipped: false, barPercentage: .7, categoryPercentage: 1, minBarLength: 3};
}
// Opponent logos are decorative (inspection names the opponent), so a logo
// that fails to load leaves its slot blank. Images are shared by URL.
const opponentLogoImages = new Map();
function opponentLogoImage(url, chart) {
  let image = opponentLogoImages.get(url);
  if (!image) {
    image = new Image(); image.decoding = 'async'; image.waiting = new Set();
    image.addEventListener('load', () => {
      image.waiting.forEach(waiting => {
        if (Chart.getChart(waiting.canvas) === waiting) waiting.draw();
      });
      image.waiting.clear();
    });
    image.addEventListener('error', () => image.waiting.clear());
    image.src = url;
    opponentLogoImages.set(url, image);
  }
  if (!image.complete) image.waiting.add(chart);
  return image;
}
// Show the logo row only when every match slot is wide enough for a logo:
// thinning logos would leave unlabeled matches. The wrap grows by the row's
// height so the plot keeps its height.
function syncOpponentLogoRow(chart, width = chart.canvas.parentElement.clientWidth) {
  const count = chart.opponentLogos?.length || 0;
  // The y axis and right padding take about 48px of the canvas.
  const shown = count > 0 && (width - 48) / count >= 16;
  chart.opponentLogoRow = shown;
  chart.options.layout.padding.bottom = shown ? 56 : 28;
  chart.canvas.parentElement.classList.toggle('has-opponent-logos', shown);
}
function drawOpponentLogos(chart) {
  chart.opponentLogoRects = [];
  if (!chart.opponentLogoRow) return;
  const {chartArea: area, ctx} = chart, x = chart.scales.x;
  const size = Math.min(20, Math.floor(area.width / chart.opponentLogos.length) - 4);
  chart.opponentLogos.forEach((url, index) => {
    const image = url && opponentLogoImage(url, chart);
    if (!image?.complete || !image.naturalWidth) return;
    // Contain the logo in a size x size box centered under its slot.
    const scale = size / Math.max(image.naturalWidth, image.naturalHeight);
    const width = image.naturalWidth * scale, height = image.naturalHeight * scale;
    const rect = {index, x: x.getPixelForValue(index) - width / 2, y: area.bottom + 6 + (size - height) / 2, width, height};
    ctx.drawImage(image, rect.x, rect.y, width, height);
    chart.opponentLogoRects.push(rect);
  });
}
export function createHeadToHead(canvas, matchNumbers = false, inspection = headToHeadInspection) {
  const options = commonOptions();
  options.onResize = (chart, size) => syncOpponentLogoRow(chart, size.width);
  options.interaction = {mode: 'headToHead', intersect: false};
  options.layout = {padding: {top: 12, right: 8, bottom: 28}};
  options.scales = {
    x: {offset: true, grid: {display: false}, ticks: {display: false}},
    y: {min: -1, max: 1, grid: {color: c => c.tick.value === (c.chart.middle || 0) ? color('--muted') : color('--line')}, ticks: {maxTicksLimit: 5, precision: 0}},
  };
  options.plugins.tooltip.position = 'headToHead';
  options.plugins.tooltip.padding = 8;
  options.plugins.tooltip.titleFont = chartFont('xs', 'strong'); options.plugins.tooltip.bodyFont = chartFont('xs'); options.plugins.tooltip.footerFont = chartFont('xs', 'strong');
  options.plugins.tooltip.callbacks = {
    title: items => items.length ? items[0].chart.inspection(items[0].chart.meetings[items[0].dataIndex], items[0].dataIndex).title : '',
    label: item => item.chart.inspection(item.chart.meetings[item.dataIndex], item.dataIndex).lines,
    footer: matchFooter,
  };
  // afterDatasetsDraw runs before Chart.js draws the tooltip, so the
  // tooltip stays above the labels and logos below the plot.
  const years = {id: 'headToHeadYears', afterDatasetsDraw(chart) {
    const rows = chart.meetings || [], seen = new Set(), ctx = chart.ctx;
    ctx.save(); ctx.font = canvasFont('xs'); ctx.fillStyle = color('--muted'); ctx.textAlign = 'center';
    const candidates = rows.flatMap((row, index) => {
      const text = matchNumbers ? String(index + 1) : row.season;
      if (!matchNumbers && seen.has(text)) return []; seen.add(text);
      return [{text, center: chart.getDatasetMeta(0).data[index].x, width: ctx.measureText(text).width}];
    });
    chart.yearLabels = headToHeadLabels(candidates, chart.chartArea);
    // Match numbers sit below the opponent logo row when it is shown.
    const baseline = chart.chartArea.bottom + (chart.opponentLogoRow ? 46 : 20);
    chart.yearLabelBaseline = baseline;
    chart.yearLabels.forEach(label => ctx.fillText(label.text, label.center, baseline)); ctx.restore();
    drawOpponentLogos(chart);
  }};
  // A deficit or a lead that changed no points has no bar, so a dot tells of it.
  const leadDots = {id: 'leadDots', afterDatasetsDraw(chart) {
    if (!chart.leadMarks) return;
    const ctx = chart.ctx, zero = chart.scales.y.getPixelForValue(0);
    ctx.save(); ctx.fillStyle = color('--muted');
    chart.leadMarks.forEach((marks, index) => marks.forEach((marked, side) => {
      if (!marked) return;
      ctx.beginPath(); ctx.arc(chart.getDatasetMeta(0).data[index].x, zero + (side ? 8 : -8), 2.5, 0, 2 * Math.PI); ctx.fill();
    }));
    ctx.restore();
  }};
  // Focus can scroll the page before Chart.js processes an earlier tap.
  // Those stale events and the resulting mouseout must not clear keyboard inspection.
  const keyboardTooltip = {id: 'headToHeadKeyboard', beforeEvent(chart, {event, replay}) {
    if (chart.keyboardInspecting && (event.type === 'mouseout' || replay || event.native?.timeStamp < chart.keyboardInspectionStartedAt)) return false;
    chart.keyboardInspecting = false;
  }};
  const chart = new Chart(canvas, {type: 'bar', options, plugins: [years, leadDots, keyboardTooltip], data: {labels: [], datasets: [{label: 'Goal margin', data: [], ...venueBarStyle(canvas)}]}});
  chart.inspection = inspection;
  chart.meetings = [];
  // Every meeting has an inspectable slot, including those without xG or splits.
  chart.keyboardIncludeMissing = true;
  chart.keyboardByIndex = true;
  opensMatches(chart, () => chart.meetings);
  keyboardAccess(chart, mark => { const detail = chart.inspection(chart.meetings[mark.index], mark.index); return [detail.title,...detail.lines].join(' · '); }, true);
  return chart;
}
