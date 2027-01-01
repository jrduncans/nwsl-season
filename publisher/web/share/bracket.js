// A playoff bracket, with what happened or the chances of each match, or the forecast's
// bracket of who could fill each place.
import {competition, copyOf, makeSheet} from './sheet.js';

/** Between two matches of a round. */
const GAP = 7;
/** Four matches are tall, so this much room for the names shrinks the image no further. */
const ACROSS = 740;

/** A sheet of `bracket`, which has to be on the page to be laid out. */
export function bracketSheet(bracket, details) {
  const body = copyOf(bracket);
  const sheet = makeSheet({kind: 'bracket', width: ACROSS, ...details, body});
  // standings.js, which also lays out the one on the page. A phone has no lines to copy.
  globalThis.layOutBracket(body, GAP);
  return sheet;
}

export function bracket() {
  const shown = document.querySelector('.bracket');
  const rounds = shown.querySelectorAll('[data-bracket-round]').length;
  return bracketSheet(shown, {title: competition(), width: rounds > 1 ? ACROSS : 390});
}
