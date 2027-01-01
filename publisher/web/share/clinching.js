// What a matchday can settle, for every team or one, and how one team can finish.
import {WIDTH, copyOf, fit, make, makeSheet} from './sheet.js';

function scenarios(title, subtitle, parts) {
  const body = make('div', 'share-columns', ...parts);
  body.querySelectorAll('.clinching-score-disclosure, .clinching-assume, .clinching-model-note').forEach(part => part.remove());
  // paint.js doesn't draw the mark that the stylesheet puts before these.
  body.querySelectorAll('.clinching-result-sufficient').forEach(result => {
    result.prepend(`${result.closest('.clinching-opportunity-elimination') ? '×' : '✓'} `);
  });
  const sheet = makeSheet({kind: 'clinching', title, subtitle, body});
  // The number and length of the scenarios vary widely, so try some shapes.
  const shapes = [];
  for (let columns = 1; columns <= Math.max(1, Math.min(4, parts.length)); columns++) {
    for (let width = Math.max(WIDTH, columns * 210); width <= 1200; width += 30) shapes.push([width, columns]);
  }
  fit(sheet, shapes);
  return sheet;
}

const title = () => document.querySelector('h1').textContent;
const matchday = () => document.querySelector('.clinching-matchday').textContent;

export function clinching() {
  const teams = [...document.querySelectorAll('.clinching-opportunity')].filter(team => team.querySelector('.clinching-outcome, .clinching-entry-no-help'));
  return scenarios(title(), matchday(), teams.map(copyOf));
}

export const clinchingTeam = button => scenarios(title(), matchday(), [copyOf(button.closest('.clinching-opportunity'))]);

export function clinchingFinish() {
  const answers = copyOf(document.querySelector('[data-scenario-root]') ?? document.querySelector('main'));
  // Every way to reach each place is too much for an image. Each keeps its chance.
  answers.querySelectorAll('.clinching-finish .clinching-result-group, .clinching-finish .note').forEach(part => part.remove());
  const parts = [...answers.querySelectorAll('.clinching-assumptions, .clinching-answer-line, .clinching-answer-finishes, :scope > .clinching-answer-settled')];
  return scenarios(title(), document.querySelector('.season-selector select')?.value, parts);
}
