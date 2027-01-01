// One team's season so far, and its forecast.
import {copyOf, make, makeSheet} from './sheet.js';

export function team() {
  const [summary, forecast] = ['team-season', 'team-forecast'].map(id => document.getElementById(id)?.closest('section'));
  const parts = [summary.querySelector('.team-championship'), summary.querySelector('.team-summary')];
  if (forecast) parts.push(forecast.querySelector('p'), forecast.querySelector('.team-forecast'));
  const title = make('span', 'share-teams', ...copyOf(document.querySelector('h1')).childNodes);
  return makeSheet({kind: 'team', title, subtitle: summary.querySelector('h2').textContent, body: make('div', '', ...parts.filter(Boolean).map(part => copyOf(part)))});
}
