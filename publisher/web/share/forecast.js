// The forecast's table: every team and column, with each team on one line.
import {copyOf, makeSheet} from './sheet.js';

export function forecast(button) {
  const results = button.closest('.forecast-results');
  const table = copyOf(results.querySelector('.forecast-table'));
  const [, model, ...details] = table.caption.textContent.split(' · ');
  // There is none before the season's first result.
  const through = details.find(detail => detail.startsWith('through'));
  table.caption.remove();
  table.querySelectorAll('.forecast-distribution, .forecast-range').forEach(part => part.remove());
  table.tHead.rows[0].cells[2].textContent = 'Proj. points';
  // A forecast with results filled in has to say so, or it passes for the real one.
  const assumed = [...document.querySelectorAll('.forecast-scenario .forecast-assumptions li > span')].map(line => {
    const result = line.querySelector('strong').textContent;
    return result === 'Draw' ? `${line.textContent.split(' · ').at(-1)} is a draw` : result;
  });
  const named = assumed.join(', ');
  const scenario = assumed.length && `if ${named.length <= 45 ? named : `${assumed.length} results are assumed`}`;
  return makeSheet({
    kind: 'forecast', title: document.querySelector('h1').textContent,
    subtitle: [through, scenario].filter(Boolean).join(', '), note: model, body: table,
  });
}
