// The forecast, in the view that is open: every team and column, with each team on one line.
import {bracketSheet} from './bracket.js';
import {copyOf, lede, makeSheet, pageTitle} from './sheet.js';

/** What the forecast is as of, its model, and the results it assumes. */
function basis(results) {
  const [, model, ...details] = results.querySelector('caption').textContent.trim().split(' · ');
  // There is none before the season's first result.
  const through = details.find(detail => detail.startsWith('through'));
  // A forecast with results filled in has to say so, or it passes for the real one.
  // These are the applied results, whatever else is picked in the builder by now.
  const assumed = [...document.querySelectorAll('[data-scenario-match][data-assumed]')].map(match => {
    const [home, away] = [...match.querySelectorAll('.team-full')].map(name => name.textContent);
    return {h: `${home} win`, d: `${home} vs ${away} is a draw`, a: `${away} win`}[match.dataset.assumed];
  });
  // Each of the playoffs' starts with the match's name.
  assumed.push(...[...results.querySelectorAll('.playoff-scenario-summary li > span')].map(line => line.textContent.split(': ').at(-1)));
  const named = assumed.join(', ');
  const scenario = assumed.length && `if ${named.length <= 45 ? named : `${assumed.length} results are assumed`}`;
  // Without one, the playoffs' forecast says who is left.
  const left = results.matches('[data-playoff-forecast]') && lede();
  return {subtitle: [through, scenario].filter(Boolean).join(', ') || left, scenario, note: model};
}

function tableSheet(table, details) {
  const copy = copyOf(table);
  copy.caption?.remove();
  copy.querySelectorAll('.forecast-distribution, .forecast-range').forEach(part => part.remove());
  if (copy.matches('.forecast-table')) copy.tHead.rows[0].cells[2].textContent = 'Proj. points';
  return makeSheet({kind: 'forecast', title: pageTitle(), ...details, body: copy});
}

export function forecast(button) {
  const results = button.closest('.forecast-results');
  const panel = results.querySelector('[data-forecast-view-panel]:not([hidden])');
  const bracket = panel.querySelector('.playoff-forecast-bracket');
  if (bracket) return bracketSheet(bracket, {title: pageTitle(), width: 680, ...basis(results)});
  return tableSheet(panel.querySelector('table'), basis(results));
}

/** What each result of one playoff match would change. */
export function forecastMatch(button) {
  const match = button.closest('.playoff-impact');
  const {scenario, note} = basis(button.closest('.forecast-results'));
  const [name, fixture] = [...match.querySelector('h3').childNodes].map(part => part.textContent.trim());
  return tableSheet(match.querySelector('table'), {title: fixture, subtitle: [name, scenario].filter(Boolean).join(', '), note});
}

/** How the forecast differs from another model's. */
export function forecastComparison(button) {
  const comparison = button.closest('.forecast-comparison');
  const models = [...comparison.querySelectorAll('.forecast-comparison-direction strong')].map(model => model.textContent);
  const {subtitle} = basis(document.querySelector('.forecast-results'));
  return tableSheet(comparison.querySelector('table'), {subtitle: [models.join(' → '), subtitle].filter(Boolean).join(', ')});
}
