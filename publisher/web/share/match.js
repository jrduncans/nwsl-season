// One match's card: the forecast before kickoff, and the score and its numbers after.
import {copyOf, makeSheet} from './sheet.js';

export function match(button) {
  const [season, stage] = [...document.querySelectorAll('.season-context > span')].map(part => part.textContent.replace('· ', ''));
  const [when, ...where] = [...document.querySelector('.match-meta').children].map(part => part.textContent);
  // A chosen venue that isn't the match's own makes this a what-if.
  const venue = document.querySelector('[data-venue-control] input:checked:not([data-actual])');
  const assumed = venue && !document.querySelector('.match-board-score') && `if the venue is: ${venue.closest('label').textContent.trim()}`;
  return makeSheet({
    kind: 'match', title: `${season} ${stage}`, subtitle: [when, ...where, assumed].filter(Boolean).join(' · '),
    body: copyOf(button.closest('.match-board')),
  });
}
