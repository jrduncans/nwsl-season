// A matchday or a playoff round: its results, or the chances in each match to come.
import {competition, copyOf, makeSheet} from './sheet.js';

export function matchday(button) {
  const group = button.closest('.fixture-group');
  const filter = document.querySelector('[data-fixture-team-filter]');
  const body = copyOf(group.querySelector('.fixtures'));
  body.querySelectorAll('[hidden]').forEach(row => row.remove());
  // The label of the group, without its "In progress".
  const label = group.querySelector('h2').firstChild.textContent.trim();
  const only = filter?.value && filter.selectedOptions[0].textContent;
  return makeSheet({kind: 'matchday', title: label, subtitle: [competition(), only].filter(Boolean).join(' · '), body});
}
