// The basis that the page names, and the labels that follow it.
import {isPointsOnly, requestedView, ruleMatches, views} from './address.js';
import {color} from './charts.js';
import {nonPenaltyLabel} from './labels.js';
import {root} from './loaded.js';
import {basisPayloads, renderedNonPenalty} from './payloads.js';

// Whether the script can draw a selection on the basis it names. Every view
// redraws from the payloads on either basis, except where a page has
// a different structure for a basis without the data: league charts and
// tables, and team choices for a season without teams. Those, and a basis
// that failed to load, stay on all shots.
export function switchesBasis(params) {
  const target = basisPayloads[params.get('penalties') === 'exclude'];
  if (!target) return false;
  const rendered = basisPayloads[renderedNonPenalty];
  const view = requestedView(params);
  const hasBars = rows => rows.some(row => row.bins.some(Boolean));
  if (['trend', 'distribution', 'table'].includes(view)) {
    return Boolean(target.records.length) === Boolean(rendered.records.length) && hasBars(target.records) === hasBars(rendered.records);
  }
  if (view === 'home-advantage') return Boolean(target.homeRecords.length) === Boolean(rendered.homeRecords.length);
  if (!['teams', 'team-rankings', 'team-history', 'season-trend'].includes(view)) return true;
  return [target, rendered].every(payloads => {
    const season = params.get('season') || payloads.defaults.defaultTeamSeason;
    return Boolean(payloads.teamSeasons.find(row => row.season === season)?.teams?.length);
  });
}
// The basis that the page names. BothBases views read both bases from their own
// payloads, so this follows the URL while dataNonPenalty stays the basis of the
// payloads in use. Labels follow the same rules as publisher/src/build/explore/text.rs.
export let nonPenalty;
export const T = text => nonPenalty ? nonPenaltyLabel(text) : text;
export let goalsWord;
export const binColors = ['--bin-1', '--bin-2', '--bin-3', '--bin-4', '--bin-5'].map(color);
// These labels name the current basis.
export let binLabels, teamMeasures, tableMeasures, scatterMeaning;
export function nameBasis(np) {
  nonPenalty = np;
  goalsWord = nonPenalty ? 'non-penalty goals' : 'goals';
  binLabels = ['0 goals', '1 goal', '2 goals', '3 goals', '4+ goals'].map(T);
  teamMeasures = {
    for: {index: 0, actual: T('Goals'), expected: T('xG')},
    against: {index: 1, actual: T('Goals allowed'), expected: T('xG allowed')},
    difference: {index: 2, actual: T('Goal differential'), expected: T('xG differential')},
    points: {index: 3, actual: 'Points', expected: 'xPoints'},
  };
  tableMeasures = [teamMeasures.difference, teamMeasures.for, teamMeasures.against, teamMeasures.points];
  scatterMeaning = {
    for: T('Above: more goals scored than xG; below: fewer.'),
    against: T('Above: more goals conceded than xG allowed; below: fewer.'),
    difference: T('Above: higher goal differential than xG differential; below: lower.'),
    points: 'Above: more points earned than xPoints; below: fewer.',
  };
}
nameBasis(renderedNonPenalty);
// Official points and ASA xPoints keep penalties; say so wherever they appear.
export const setPointsNote = (panel, params) => {
  const note = root.querySelector(`[data-points-note="${panel}"]`);
  const view = views.get(panel);
  if (note) note.hidden = !(nonPenalty && ruleMatches(view.pointsNote, params, view.defaults) && !isPointsOnly(params));
};
