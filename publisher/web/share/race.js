// The playoff race: every team's chart in one image, or one team's.
import {copyOf, make, makeSheet} from './sheet.js';

const title = () => document.querySelector('h1').textContent;
const latest = () => `through ${document.querySelector('.history-latest strong').textContent}`;
// The pointer can have moved a chart to an earlier matchday.
function settle() {
  document.querySelectorAll('[data-history-plot]').forEach(plot => plot.dispatchEvent(new PointerEvent('pointerleave', {pointerType: 'mouse'})));
}

function withoutInspection(copy) {
  copy.querySelectorAll('.history-when, .history-marker').forEach(part => part.remove());
  return copy;
}

export function race(button) {
  settle();
  const teams = withoutInspection(copyOf(button.closest('[data-history]').querySelector('.history-teams')));
  return makeSheet({kind: 'race', title: title(), subtitle: latest(), body: teams, width: 620});
}

export function raceTeam(button) {
  settle();
  const team = withoutInspection(copyOf(button.closest('.history-team')));
  const points = button.closest('[data-history-points]').dataset.historyPoints.split(';').map(point => point.split('|'));
  if (points.length > 1) {
    const [[, first], [across, last]] = [points[0], points.at(-1)];
    const span = make('p', 'share-race-span', make('span', '', first), make('span', '', last));
    // The chart leaves room for the matchdays to come.
    span.style.setProperty('--across', across / 100);
    team.append(span);
  }
  return makeSheet({kind: 'race-team', title: title(), subtitle: latest(), body: make('div', 'history-teams', team)});
}
