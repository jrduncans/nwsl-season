// Rankings: one team's place on each measure.
import {update} from './address.js';
import {T, nonPenalty} from './basis.js';
import {teamName} from './elements.js';
import {root} from './loaded.js';
import {ordinal} from './numbers.js';
import {teamSeasons} from './payloads.js';

const rankingPanel = root.querySelector('[data-panel="team-rankings"]');
const rankingControls = root.querySelector('[data-team-rankings-controls]');
function showTeamRankings(params) {
  const season = params.get('season') || root.dataset.defaultTeamSeason;
  const teamID = params.get('team') || root.dataset.defaultHistoryTeam;
  const units = params.get('units') === 'total' ? 'total' : 'per-match';
  Object.entries({season, team: teamID, units}).forEach(([key, value]) => {
    rankingControls.elements.namedItem(key).value = value;
  });
  const selectedSeason = teamSeasons.find(row => row.season === season);
  const team = selectedSeason?.teams?.find(row => row.id === teamID);
  root.querySelector('[data-rankings-empty]').hidden = !!team;
  root.querySelector('[data-rankings-heading]').hidden = !team;
  root.querySelector('[data-rankings-results]').hidden = !team;
  if (!team) return;
  const count = selectedSeason.teams.length;
  root.querySelector('[data-rankings-team]').replaceChildren(teamName(team));
  root.querySelector('[data-rankings-summary]').textContent = `${season} · ${team.played} played · ${count} teams${selectedSeason.active ? ' · In progress' : ''}`;
  root.querySelector('[data-rankings-units]').textContent = `${units === 'total' ? 'Regular-season totals' : 'Per regular-season match'}, from recorded results. ${T('Goals allowed and xG allowed rank lowest first, and the others highest first.')} Shares of passes count the passes a team tried, out of both teams' in its matches, and final-third passes are those that started in each team's final third.${nonPenalty ? ' Penalty kicks excluded.' : ''}`;
  root.querySelector('[data-rankings-warning]').hidden = !selectedSeason.teams.some(row => row.values[0].expected === null);
  root.querySelector('[data-rankings-passes-warning]').hidden = !selectedSeason.teams.some(row => row.shareOfPasses === null || row.passCompletion === null);
  root.querySelector('[data-rankings-cards]').replaceChildren(...team.rankings[units === 'total' ? 1 : 0].map(row => {
    const card = document.createElement('article'); card.className = 'explore-rank-card';
    const title = document.createElement('h4'); title.textContent = row.label;
    const rank = document.createElement('p'); rank.className = 'explore-rank-number'; rank.textContent = row.rank;
    if (row.position) {
      const denominator = document.createElement('span'); denominator.textContent = ` of ${count}`;
      rank.append(denominator);
    }
    const value = document.createElement('p'); value.className = 'explore-rank-value';
    value.textContent = row.value + (row.value === 'Unavailable' || row.value.endsWith('%') ? '' : units === 'total' ? ' total' : ' per match');
    card.append(title, rank, value);
    if (row.position) {
      const track = document.createElement('div'); track.className = 'explore-rank-track'; track.setAttribute('aria-hidden', 'true');
      const mark = document.createElement('i'); mark.style.left = `${row.position}%`; track.append(mark);
      const ends = document.createElement('p'); ends.className = 'explore-rank-ends'; ends.setAttribute('aria-hidden', 'true');
      ends.append(...[ordinal(1), ordinal(count)].map(text => {
        const end = document.createElement('span'); end.textContent = text; return end;
      }));
      card.append(track, ends);
    }
    return card;
  }));
}
const updateRankings = () => update(Object.fromEntries(new FormData(rankingControls)));
rankingControls.addEventListener('submit', event => { event.preventDefault(); updateRankings(); });
// The options below the rule sit outside the form but belong to it.
rankingPanel.addEventListener('change', event => { if (event.target.form === rankingControls) updateRankings(); });

export const view = {
  key: 'team-rankings',
  draw: showTeamRankings,
};
