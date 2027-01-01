// The Explore view that is open: its charts, or its table, for what is chosen on the page.
import {copyOfChart, stripedBox} from './chart.js';
import {copyOf, HEIGHT, make, makeSheet, WIDTH} from './sheet.js';

const teamHeadings = '[data-rankings-team], [data-trend-team-name], [data-history-team-name], [data-h2h-title]';
const summaries = '[data-rankings-summary], [data-trend-season-summary], [data-h2h-scope]';
const chartWraps = '.explore-chart-wrap, .explore-h2h-chart';
const parts = `h3, h4, .explore-legend, ${chartWraps}, .explore-h2h-record, .explore-rankings, .explore-archive-bars, [data-matches-chart], .explore-table`;
// One season's own detail, below the chart of every season, and values that the page folds away.
const aside = '.explore-parity-season, [data-threshold-detail], details, [data-team-passes-ranking]';
// What the legend or a chart's heading already says.
const unsaid = new Set(['Show', 'Smoothing', 'Chart', 'Goals per match', 'Measure']);
/** Across the sheet, inside its margins. */
const ACROSS = WIDTH - 20;

/** Views that list rather than plot need more room across. */
const widths = {matches: 660};

const text = element => element.textContent.replace(/\s+/g, ' ').trim();

function chosen(panel) {
  const options = [...panel.querySelectorAll('fieldset.segmented')]
    .filter(fieldset => fieldset.checkVisibility() && !unsaid.has(text(fieldset.querySelector('legend'))))
    .map(fieldset => fieldset.querySelector('input:checked')).filter(Boolean).map(input => {
      const label = text(input.closest('label'));
      const legend = input.closest('fieldset').querySelector('legend').textContent;
      return legend === 'Rank by' ? `Ranked by ${label.toLowerCase()}` : legend === 'Compare with' ? `Compared with ${label}` : label;
    });
  const switches = [...panel.querySelectorAll('label.switch')]
    .filter(label => label.checkVisibility() && label.querySelector('input').checked).map(text)
    .filter(label => label !== 'Team logos').map(label => label.replace('Exclude penalties', 'Penalties excluded').replace('Adjust for opponents', 'Adjusted for opponents'));
  return [...options, ...switches];
}

/** The size of each chart, so that the whole sheet is near the size it is shown at. */
function sizeOf(wrap, count) {
  const {chart: key} = wrap.querySelector('canvas').dataset;
  const rows = globalThis.Chart.getChart(wrap.querySelector('canvas')).data.labels.length;
  if (key === 'teams' || key === 'team-gap') return {width: ACROSS, height: rows * 16 + 38, labels: 150, bar: 11};
  if (key === 'team-scatter' || key === 'team-quadrant' || key === 'team-passes') return {width: ACROSS, height: 350};
  if (key === 'distribution') return {width: ACROSS, height: rows * 23 + 24, bar: 17};
  if (key === 'team-seasons-scatter') return {width: ACROSS, height: 400};
  if (/^(head-to-head|season-margin)/.test(key) && count > 1) return {width: ACROSS, height: 150};
  // Every team that season, and the records, need room between them.
  if (key.startsWith('team-history') && count > 1) return {width: ACROSS, height: 175};
  return {width: ACROSS, height: count > 1 ? Math.max(112, (HEIGHT - 50) / count - 36) : 268};
}

export function explore() {
  const panel = document.querySelector('[data-panel]:not([hidden])');
  const view = text(document.querySelector('.explore-subviews:not([hidden]) a[aria-current=page]'));
  const heading = [...panel.querySelectorAll(teamHeadings)].find(part => part.checkVisibility());
  const own = panel.querySelector('h2:not(.visually-hidden)');
  const summary = panel.querySelector(summaries);
  const season = panel.querySelector('select[name=season]:not([data-parity-season])');
  const when = summary ? text(summary).replace(/ · \d+ teams/, '').replace(/ regular season|Regular season /, '') : season && text(season.selectedOptions[0]);
  const shown = [...panel.querySelectorAll(parts)].filter(part => part !== heading && part.checkVisibility() && !part.closest(aside) && !part.parentElement.closest(parts));
  const count = shown.filter(part => part.matches(chartWraps)).length;
  const body = make('div', 'share-explore-parts');
  const sheet = makeSheet({
    kind: 'explore', title: view === 'Table' ? 'Actual vs expected' : heading ? make('span', 'share-teams', ...copyOf(heading, true).childNodes) : own ? text(own) : view,
    subtitle: [heading && !panel.matches('[data-panel=head-to-head]') && view, when, ...chosen(panel)].filter(Boolean).join(' · '),
    body, width: count ? WIDTH : widths[panel.dataset.panel] ?? WIDTH,
  });
  sheet.classList.add(`share-explore-${panel.dataset.panel}`);
  let drawn = 0;
  for (const part of shown) {
    if (!part.matches(chartWraps)) { body.append(copyOf(part, true)); continue; }
    drawn += 1;
    // Charts above one another are too short for a title up the side, which their headings
    // say, and share the one below.
    const untitled = count === 1 ? [] : drawn < count ? ['x', 'y'] : ['y'];
    body.append(copyOfChart(part, sheet, {...sizeOf(part, count), untitled}));
  }
  body.querySelectorAll('.explore-rate').forEach(rate => rate.append(make('i', 'share-rate')));
  // The painter doesn't draw gradients.
  body.querySelectorAll('[data-h2h-encoding=away]').forEach(key => key.replaceWith(stripedBox(sheet)));
  body.querySelectorAll('.explore-match-track').forEach(track => track.prepend(make('span', 'share-track')));
  return sheet;
}

/** The season chosen below the chart of every season: its teams' points, or its thresholds. */
export function exploreSeason(button) {
  const season = button.closest('section');
  const strip = season.querySelector('[data-parity-strip]');
  const title = text(season.querySelector('h3'));
  if (!strip) return makeSheet({kind: 'explore', title: 'Shield and playoff thresholds', subtitle: title, body: copyOf(season.querySelector('.threshold-cards'))});
  return makeSheet({
    kind: 'explore', title, subtitle: 'by points per game',
    body: make('div', 'share-explore-parts', strip.stripAt(ACROSS), make('p', '', text(season.querySelector('[data-parity-summary]')))),
  });
}
