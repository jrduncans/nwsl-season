// Matches.
import {update} from './address.js';
import {T, nonPenalty} from './basis.js';
import {newElement, teamName} from './elements.js';
import {tableLabel} from './labels.js';
import {root} from './loaded.js';
import {fixed, signed} from './numbers.js';
import {h2hData, matchPath, rankableMatches} from './payloads.js';

// Matches. The page has the first ten by xG edge since 2016, by the same rules
// (publisher/src/build/explore/matches.rs); this draws the rest from the match list.
const matchesPanel = root.querySelector('[data-panel="matches"]');
const matchesControls = root.querySelector('[data-matches-controls]');
const matchesSeason = root.querySelector('[data-matches-season]');
const matchesMeasure = matchesControls.elements.namedItem('matches-measure');
const matchesValues = root.querySelector('[data-matches-values]');
const countOf = (value, noun) => `${value} ${noun}${value === 1 ? '' : 's'}`;
const matchXG = match => match.sides.map(side => nonPenalty ? side.npxg : side.xg);
const matchXGLabel = () => nonPenalty ? 'npxG' : 'xG';
// To six places, as the match list is, without the noise of adding.
const roundedMatch = value => Math.round(value * 1e6) / 1e6;
// Which side had more xG, and its margin. A match without either has none.
function matchEdge(match) {
  const [home, away] = matchXG(match);
  if (home === null || away === null) return null;
  const margin = roundedMatch(home - away);
  return margin ? {side: margin < 0 ? 1 : 0, margin: Math.abs(margin)} : null;
}
const resultOf = (match, side) => {
  const margin = match.sides[side].goals - match.sides[1 - side].goals;
  return margin > 0 ? 'won' : margin < 0 ? 'lost' : 'drew';
};
// The side whose points were further from its xPoints: the one above them if both were
// as far, or else the home side.
function matchPoints(match) {
  if (match.sides.some(side => side.xpoints === null)) return null;
  const [home, away] = match.sides.map((team, side) => {
    const points = {won: 3, drew: 1, lost: 0}[resultOf(match, side)];
    return {team, points, xpoints: team.xpoints, gap: roundedMatch(points - team.xpoints)};
  });
  return (Math.abs(away.gap) - Math.abs(home.gap) || away.gap - home.gap) > 0 ? away : home;
}
// Each measure's `values` order its matches, most first, and tied matches have the same
// ones. A match without them isn't ranked. `needs` is what a match can lack. Those that need xG change with the basis.
const matchMeasures = {
  edge: {
    needs: 'xG', parts: matchEdgeParts,
    title: () => T('Biggest xG edges without a win'), column: () => T('xG margin'), cell: match => signed(match.values[0]),
    rule: () => T('Regular-season matches that the team with more xG drew or lost, ranked by its xG margin.'),
    caption: () => T('xG margin is for the team with more xG, which drew or lost.'), empty: () => T('No team with more xG has drawn or lost'),
    values: match => {
      const edge = matchEdge(match);
      return edge && resultOf(match, edge.side) !== 'won' ? [edge.margin] : null;
    },
  },
  'any-edge': {
    needs: 'xG', parts: matchEdgeParts,
    title: () => T('Biggest xG edges'), column: () => T('xG margin'), cell: match => signed(match.values[0]),
    rule: () => T('Regular-season matches, ranked by the xG margin of the team with more, whatever the result.'),
    caption: () => T('xG margin is for the team with more xG.'), empty: () => T('No team has had more xG than another'),
    values: match => { const edge = matchEdge(match); return edge && [edge.margin]; },
  },
  xg: {
    needs: 'xG', parts: matchTotalParts,
    title: () => T('Most xG in a match'), column: () => T('Total xG'), cell: match => fixed(match.values[0]),
    rule: () => T('Regular-season matches, ranked by both teams’ xG.'),
    caption: () => T('Ranked by both teams’ xG.'), empty: () => T('No match has xG'),
    values: match => { const [home, away] = matchXG(match); return home === null || away === null ? null : [roundedMatch(home + away)]; },
  },
  wins: {
    title: () => 'Biggest wins', column: () => 'Goal margin', cell: match => match.values[0],
    rule: () => 'Regular-season wins, ranked by goal margin, then by the winner’s goals.',
    caption: () => 'Ranked by goal margin, then by the winner’s goals.', empty: () => 'No team has won a match', text: match => `Won by ${countOf(match.values[0], 'goal')}`,
    values: ({sides: [home, away]}) => home.goals === away.goals ? null : [Math.abs(home.goals - away.goals), Math.max(home.goals, away.goals)],
  },
  goals: {
    title: () => 'Most goals in a match', column: () => 'Total goals', cell: match => match.values[0],
    rule: () => 'Regular-season matches, ranked by both teams’ goals.',
    caption: () => 'Ranked by both teams’ goals.', empty: () => 'No match has been played', text: match => countOf(match.values[0], 'goal'),
    values: ({sides: [home, away]}) => [home.goals + away.goals],
  },
  points: {
    needs: 'xPoints', parts: matchPointsParts, most: 3,
    title: () => 'Matches furthest from xPoints', column: () => 'Points − xPoints', cell: match => signed(matchPoints(match).gap),
    rule: () => 'Regular-season matches, ranked by how far one team’s points were from its xPoints, above or below. xPoints are the points a team would average from the chances both teams had.',
    caption: () => 'Points − xPoints is for the team further from its xPoints.', empty: () => 'No match has xPoints',
    values: match => { const side = matchPoints(match); return side && [Math.abs(side.gap)]; },
  },
};
function rankMatches(measure, inSeason) {
  const ranked = inSeason.map(match => ({...match, values: measure.values(match)})).filter(match => match.values);
  const compare = (a, b) => a.values.reduce((order, value, index) => order || b.values[index] - value, 0);
  // The match list is in order of kickoff, so the newest of tied matches comes first.
  ranked.sort((a, b) => compare(a, b) || b.place - a.place);
  ranked.forEach((match, index) => { match.rank = index && !compare(ranked[index - 1], match) ? ranked[index - 1].rank : index + 1; });
  return ranked;
}
function rankedMatchLink(match, text) {
  const link = newElement('a', text), [home, away] = match.sides; link.href = matchPath(match.fixture);
  link.setAttribute('aria-label', `${home.name} ${match.score} ${away.name}, ${match.date}, match page`);
  return link;
}
// Marks on a scale that ends at `most`, and the line between them.
function matchTrack(marks, most) {
  const track = newElement('div', undefined, 'explore-match-track'); track.setAttribute('aria-hidden', 'true');
  const at = value => `${value / most * 100}%`, values = marks.map(([, value]) => value);
  const line = newElement('b'); line.style.left = at(Math.min(...values)); line.style.width = at(Math.abs(values[0] - values[1]));
  track.append(line, ...marks.map(([name, value]) => { const mark = newElement('i', undefined, `explore-match-${name}`); mark.style.left = at(value); return mark; }));
  return track;
}
// The two teams' xG, more first, under what the match is ranked by.
function matchXGParts(match, most, ...words) {
  const xg = matchXG(match), more = xg[1] > xg[0] ? 1 : 0;
  const sides = [['more', more], ['less', 1 - more]];
  const text = newElement('p'); text.append(...words);
  const key = newElement('p', undefined, 'explore-match-key');
  const labels = sides.map(([name, side]) => {
    const label = newElement('span'), mark = newElement('i', undefined, `explore-match-${name}`); mark.setAttribute('aria-hidden', 'true');
    label.append(mark, `${match.sides[side].name} ${fixed(xg[side])} ${matchXGLabel()}`);
    return label;
  });
  key.append(labels[0], ' ', labels[1]);
  return [text, matchTrack(sides.map(([name, side]) => [name, xg[side]]), most), key];
}
function matchEdgeParts(match, most) {
  const {side, margin} = matchEdge(match);
  return matchXGParts(match, most, `${match.sides[side].name} ${resultOf(match, side)}: `, newElement('strong', `${signed(margin)} ${matchXGLabel()} margin`));
}
function matchTotalParts(match, most) {
  return matchXGParts(match, most, newElement('strong', `${fixed(match.values[0])} total ${matchXGLabel()}`));
}
function matchPointsParts(match, most) {
  const {team, points, xpoints, gap} = matchPoints(match), text = newElement('p');
  text.append(`${team.name}: ${countOf(points, 'point')}, ${fixed(xpoints)} xPoints, `, newElement('strong', signed(gap)));
  return [text, matchTrack([['xpoints', xpoints], ['points', points]], most)];
}
function matchItem(match, measure, most) {
  const item = newElement('li', undefined, 'explore-match-row'); item.dataset.matchId = match.fixture.id;
  const label = newElement('div', undefined, 'explore-match-label'), identity = newElement('div');
  const teams = newElement('span', undefined, 'explore-match-teams');
  teams.append(teamName(match.sides[0]), ' ', newElement('strong', match.score), ' ', teamName(match.sides[1]));
  identity.append(teams, ' ', rankedMatchLink(match, match.date));
  label.append(newElement('span', `${match.rank}.`, 'explore-archive-rank'), identity);
  const value = newElement('div', undefined, 'explore-match-value');
  if (measure.text) { const text = newElement('p'); text.append(newElement('strong', measure.text(match))); value.append(text); }
  else value.append(...measure.parts(match, most));
  item.append(label, value);
  return item;
}
// The table can have every match since 2016, so it's drawn only while it's open.
let matchesShown = {ranked: []};
function fillMatchesTable() {
  if (!matchesValues.open || matchesShown.filled) return;
  matchesShown.filled = true;
  root.querySelector('[data-matches-rows]').replaceChildren(...matchesShown.ranked.map(match => {
    const {sides: [home, away], fixture} = match, row = newElement('tr'); row.dataset.matchId = fixture.id;
    const cell = content => { const td = newElement('td'); td.append(content); return td; };
    const number = value => cell(value === null ? 'Unavailable' : fixed(value));
    row.append(cell(String(match.rank)), cell(match.date), cell(teamName(home)), cell(rankedMatchLink(match, match.score)), cell(teamName(away)),
      cell(String(matchesShown.measure.cell(match))), number(home.xpoints), number(away.xpoints), ...matchXG(match).map(number));
    return row;
  }));
}
matchesValues.addEventListener('toggle', fillMatchesTable);
function showMatches(params) {
  const key = Object.hasOwn(matchMeasures, params.get('matches-measure')) ? params.get('matches-measure') : 'edge';
  const season = h2hData.seasons.some(({year}) => year === params.get('matches-season')) ? params.get('matches-season') : 'all';
  const measure = matchMeasures[key], all = season === 'all';
  const inSeason = all ? rankableMatches : rankableMatches.filter(match => match.season === season);
  const ranked = rankMatches(measure, inSeason);
  matchesSeason.value = season; matchesMeasure.value = key;
  root.querySelector('[data-matches-title]').textContent = `${measure.title()}, ${all ? 'since 2016' : season}`;
  root.querySelector('[data-matches-rule]').textContent = measure.rule();
  const missing = root.querySelector('[data-matches-missing]'), needs = measure.needs === 'xG' ? matchXGLabel() : measure.needs;
  const unranked = inSeason.filter(match => measure.needs === 'xG' ? matchXG(match).includes(null) : measure.needs && !matchPoints(match)).length;
  missing.hidden = !unranked;
  missing.textContent = unranked === 1 ? `1 match has no ${needs} and isn’t ranked.` : `${unranked} matches have no ${needs} and aren’t ranked.`;
  const listed = ranked.slice(0, 10);
  // One scale for every match in the list, which ends at a whole number.
  const most = measure.needs === 'xG' ? Math.ceil(Math.max(1, ...listed.flatMap(matchXG))) : measure.most;
  root.querySelector('[data-matches-scale]').hidden = !most;
  root.querySelector('[data-matches-legend]').hidden = key !== 'points';
  if (most) root.querySelector('[data-matches-most]').textContent = measure.needs === 'xG' ? `${most} ${needs}` : `${most} points`;
  root.querySelector('[data-matches-list]').replaceChildren(...listed.map(match => matchItem(match, measure, most)));
  root.querySelector('[data-matches-chart]').hidden = !ranked.length;
  const empty = root.querySelector('[data-matches-empty]');
  empty.hidden = !!ranked.length; empty.textContent = `${measure.empty()} ${all ? 'since 2016' : `in ${season}`}.`;
  matchesValues.hidden = !ranked.length;
  root.querySelector('[data-matches-summary]').textContent = tableLabel(ranked.length, 'match');
  root.querySelector('[data-matches-caption]').textContent = `${measure.caption()} Tied matches share a rank, newest first.`;
  root.querySelector('[data-matches-headings]').replaceChildren(...['Rank', 'Date', 'Home', 'Score', 'Away', measure.column(), 'Home xPoints', 'Away xPoints', `Home ${matchXGLabel()}`, `Away ${matchXGLabel()}`].map(text => {
    const heading = newElement('th', text); heading.scope = 'col'; return heading;
  }));
  matchesShown = {ranked, measure};
  fillMatchesTable();
}
matchesPanel.addEventListener('change', event => {
  if (event.target.form === matchesControls) update({view: 'matches', [event.target.name]: event.target.value});
});

export const view = {
  key: 'matches',
  draw: showMatches,
};
