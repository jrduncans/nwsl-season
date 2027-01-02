// The data that the views draw from: the payloads of the basis in use, and the match list.
import {charts} from './charts.js';
import {common, data, initialMatches, rendered, root} from './loaded.js';
import * as marginsData from './margins.js';

export let records = rendered.chartData || [];
export let teamSeasons = rendered.teamSeasons || [];
export let h2hData = null;
export let rankableMatches = [];
export let historyContextData = rendered.historyContext;
// The same on both bases.
export const shareOfPassesContext = rendered.shareOfPassesContext;
export let homeRecords = rendered.homeAdvantage || [];
export const thresholdRecords = common.thresholds || [];
export const parityRecords = common.parity || [];
// The page comes on all shots and links the non-penalty basis's payloads;
// useBasis swaps them in. dataNonPenalty is the basis of the payloads in use.
export const renderedNonPenalty = false;
export let dataNonPenalty = renderedNonPenalty;
// Team records name their matches by index into the shared match list,
// which stores each match once in home orientation. Expand them into the
// team's own records, on the payload's basis.
export const matchPath = fixture => h2hData.seasons[fixture.season].pages + fixture.id;
const teamMatch = (fixture, teamID, np) => {
  const home = h2hData.teams[fixture.home].id === teamID, side = home ? 0 : 1;
  const orient = pair => home ? pair : [pair[1], pair[0]];
  const opponentID = h2hData.teams[home ? fixture.away : fixture.home].id;
  const score = orient(fixture.score), xg = orient(np ? fixture.npxg : fixture.xg);
  const goalsCovered = !np || fixture.npGoals !== null;
  const goals = np && goalsCovered ? orient(fixture.npGoals) : score;
  const led = fixture.led && (home ? fixture.led : [fixture.led[1], fixture.led[0]]);
  const passes = fixture.passes && orient(fixture.passes);
  const margin = score[0] - score[1], points = margin > 0 ? 3 : margin < 0 ? 0 : 1, factors = fixture.opponents?.[side];
  return {
    goalsCovered, undated: fixture.undated, venueDateUnavailable: fixture.venueDateUnavailable,
    id: fixture.id, path: matchPath(fixture), date: fixture.date, opponent: h2hData.seasons[fixture.season].names[opponentID] || opponentID, opponentId: opponentID,
    venue: home ? 'Home' : 'Away', score: score.join('–'),
    values: [{actual: goals[0], expected: xg[0]}, {actual: goals[1], expected: xg[1]},
      {actual: goals[0] - goals[1], expected: xg[0] === null || xg[1] === null ? null : xg[0] - xg[1]},
      {actual: points, expected: fixture.xpoints[side]},
      ...marginsData.leadPoints(points, led).map(actual => ({actual, expected: null}))],
    led, passes,
    opponents: factors && {scored: factors[0], allowed: factors[1], expectedPoints: factors[2]},
  };
};
const expandBasisMatches = (payloads, np) => {
  if (!h2hData || payloads.matchesExpanded) return;
  payloads.teamSeasons.forEach(season => (season.teams || []).forEach(team => {
    team.matches = (team.matches || []).map(index => teamMatch(h2hData.fixtures[index], team.id, np));
  }));
  payloads.matchesExpanded = true;
};
export const basisPayloads = {[renderedNonPenalty]: {records, teamSeasons, historyContextData, homeRecords, matchesExpanded: false,
  defaults: {defaultTeamSeason: root.dataset.defaultTeamSeason, defaultHistoryTeam: root.dataset.defaultHistoryTeam}}};
export const useMatches = loaded => {
  h2hData = loaded;
  rankableMatches = h2hData.fixtures.map((fixture, place) => {
    const {year, names} = h2hData.seasons[fixture.season];
    const sides = [fixture.home, fixture.away].map((index, side) => {
      const team = h2hData.teams[index];
      return {name: names[team.id] || team.id, logo: team.logoUrl, goals: fixture.score[side], xpoints: fixture.xpoints[side], xg: fixture.xg[side], npxg: fixture.npxg[side]};
    });
    return {fixture, place, season: year, sides, score: fixture.score.join('–'),
      date: fixture.venueDateUnavailable ? `${year} · ${fixture.date}` : fixture.date};
  });
  for (const [key, payloads] of Object.entries(basisPayloads)) expandBasisMatches(payloads, key === 'true');
  root.dataset.matches = 'ready';
};
if (initialMatches) useMatches(initialMatches);
// The same four payloads on the non-penalty basis. They load after the
// page is ready, and a selection that wants them waits for them.
// data-other-basis reports the fetch: loading, then ready or failed.
root.dataset.otherBasis = 'loading';
export const otherBasisLoaded = data.loadNonPenalty().then(other => {
  const payloads = {records: other.chartData || [], teamSeasons: other.teamSeasons || [], historyContextData: other.historyContext, homeRecords: other.homeAdvantage || [], matchesExpanded: false,
    defaults: {defaultTeamSeason: other.defaultTeamSeason, defaultHistoryTeam: basisPayloads[renderedNonPenalty].defaults.defaultHistoryTeam}};
  expandBasisMatches(payloads, !renderedNonPenalty);
  basisPayloads[!renderedNonPenalty] = payloads;
  root.dataset.otherBasis = 'ready';
}, error => {
  root.dataset.otherBasis = 'failed';
  console.warn('Explore could not load the non-penalty basis; excluding penalties is unavailable.', error);
});
// These charts read only payloads that carry both bases.
const basisIndependentCharts = new Set(['thresholds', 'parity', 'archiveScatter', 'headToHead', 'headToHeadXG']);
// useBasis puts the payloads for one basis in use, dropping every chart so
// the next render rebuilds it from them. It reports false when the page
// lacks that basis.
export function useBasis(np) {
  if (np === dataNonPenalty) return true;
  if (!basisPayloads[np]) return false;
  ({records, teamSeasons, historyContextData, homeRecords} = basisPayloads[np]);
  Object.assign(root.dataset, basisPayloads[np].defaults);
  dataNonPenalty = np;
  Object.keys(charts).filter(key => !basisIndependentCharts.has(key)).forEach(key => { charts[key].destroy(); delete charts[key]; });
  return true;
}
