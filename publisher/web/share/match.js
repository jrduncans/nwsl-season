// One match: its card, with the forecast before kickoff and the score and its numbers after,
// how it went, and what was expected of it.
import {copyOf, makeSheet, pageTitle} from './sheet.js';

const stage = () => [...document.querySelectorAll('.season-context > span')].map(part => part.textContent.replace('· ', '')).join(' ');
const facts = () => [...document.querySelector('.match-meta').children].map(part => part.textContent);

/** The teams, with the score between them. */
const result = () => pageTitle().replace(' vs ', ` ${document.querySelector('.match-board-score').textContent} `);

/** A chosen venue that isn't the match's own makes its forecast a what-if. */
function assumedVenue() {
  const venue = document.querySelector('[data-venue-control] input:checked:not([data-actual])');
  return venue && `if the venue is: ${venue.closest('label').textContent.trim()}`;
}

export function match(button) {
  return makeSheet({
    kind: 'match', title: stage(), subtitle: [...facts(), !document.querySelector('.match-board-score') && assumedVenue()].filter(Boolean).join(' · '),
    body: copyOf(button.closest('.match-board')),
  });
}

/** The chart that is open, and the goals below it. */
export function matchTimeline(button) {
  const timeline = button.closest('.match-timeline');
  const body = copyOf(timeline, true);
  body.querySelectorAll(':scope > :is(.share-heading, .segmented), [data-timeline-view] > .note').forEach(part => part.remove());
  const view = timeline.querySelector('input:checked').closest('label').textContent.trim();
  return makeSheet({
    kind: 'timeline', title: result(),
    subtitle: [view, facts()[0]].join(' · '), body,
  });
}

/** Who had the passes, and what each team did with them in each third of the field. */
export function matchPassing(button) {
  const body = copyOf(button.closest('.match-passing'));
  body.querySelector('.share-heading').remove();
  return makeSheet({kind: 'passing', title: result(), subtitle: ['Passing', facts()[0]].join(' · '), body});
}

/** The forecast before a match, and where its teams ranked. */
export function matchBefore(button) {
  const whole = button.closest('.match-before');
  const body = copyOf(whole ?? button.closest('.match-ranks'), true);
  // The ranks' own heading stays only under the rest of the forecast.
  body.querySelectorAll('.share-heading, .match-venue, .match-model').forEach(part => part.remove());
  return makeSheet({kind: 'before', title: pageTitle(), subtitle: [whole && 'Before kickoff', facts()[0], assumedVenue()].filter(Boolean).join(' · '), body});
}
