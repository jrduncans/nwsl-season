// The chart of how far off each forecast model has been.
import {copyOfChart, lightColors} from './chart.js';
import {make, makeSheet, pageTitle, WIDTH} from './sheet.js';

export function evaluation(button) {
  const panel = button.closest('[data-evaluation-chart]');
  const wrap = panel.querySelector('.evaluation-chart-wrap');
  const body = make('div', 'share-explore-parts');
  const sheet = makeSheet({
    kind: 'evaluation', title: pageTitle(), body,
    subtitle: [...panel.querySelectorAll('input:checked')].map(input => input.closest('label').textContent).join(' · '),
  });
  const chart = globalThis.Chart.getChart(wrap.querySelector('canvas'));
  const light = lightColors(sheet);
  const models = chart.data.datasets.filter((_, at) => chart.isDatasetVisible(at)).map(({label, borderColor, borderDash, borderWidth}) => {
    const line = make('i');
    line.style.borderTop = `${borderWidth}px ${borderDash.length ? 'dashed' : 'solid'} ${light(borderColor)}`;
    return make('span', '', line, label);
  });
  body.append(make('p', 'share-key', ...models), copyOfChart(wrap, sheet, {width: WIDTH - 20, height: 270}));
  return sheet;
}
