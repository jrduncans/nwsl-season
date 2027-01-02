// What Compare teams and Season by season can show of a team's passes. Each is a percentage
// that leaving penalties out doesn't change.
import {passingContext} from './payloads.js';

const share = 'Share of passes counts the passes a team tried, completed or not, out of both teams’ in its matches.';
/** By their names in addresses. The labels are those of publisher/src/build/explore/comparison.rs. */
export const passMeasures = {
  share: {actual: 'Share of passes', field: 'shareOfPasses', note: share},
  'final-third': {
    actual: 'Share of final-third passes', field: 'shareOfFinalThird',
    note: 'Share of final-third passes counts only the passes that started in each team’s final third.',
  },
  completion: {
    actual: 'Pass completion', field: 'passCompletion',
    note: 'Pass completion counts every pass alike, however hard, so short and safe passes raise it.',
  },
};
for (const [key, measure] of Object.entries(passMeasures)) Object.assign(measure, {key, expected: '', isPassing: true, context: passingContext[key]});
