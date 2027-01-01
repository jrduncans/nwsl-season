// The standings, and how hard each team's remaining schedule is.
import {copyOf, lede, make, makeSheet, pageTitle} from './sheet.js';

export function standings() {
  const shown = document.querySelector('.standings, .simple-table');
  const table = copyOf(shown, true);
  // The title has the season, and this what the rest of the caption says.
  const [name, ...details] = table.caption.textContent.trim().split(' · ');
  const isXG = document.querySelector('[data-standings-stat=xg]');
  table.caption.remove();
  const key = document.querySelector('.standings-status-key');
  return makeSheet({
    kind: 'standings', title: pageTitle(), subtitle: [isXG && 'xG', / final /.test(name) && 'final', ...details].filter(Boolean).join(' · '),
    body: make('div', '', table, key && copyOf(key)),
  });
}

export function difficulty(button) {
  const plot = button.closest('.schedule-plot');
  const rows = copyOf(plot.querySelector('[data-difficulty-rows]'));
  // A team's matches, if they are open, are more than an image of the league has room for.
  rows.querySelectorAll('.schedule-plot-row').forEach(row => {
    const summary = row.querySelector('summary') ?? row;
    row.replaceWith(make('div', 'schedule-plot-row', ...summary.childNodes));
  });
  const adjusted = plot.querySelector('[data-difficulty-controls] input:checked').closest('label').textContent.trim();
  return makeSheet({
    kind: 'difficulty', title: 'Remaining schedule difficulty', subtitle: [lede(), adjusted === 'None' ? 'not adjusted' : `adjusted for ${adjusted.toLowerCase()}`].filter(Boolean).join(', '),
    note: 'Opponents’ points per game', body: make('div', '', copyOf(plot.querySelector('.schedule-axis')), rows),
  });
}
