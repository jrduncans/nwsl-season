// One section of the home page. The line under the page's title says how far the season is,
// and after it, in more sentences, who won.
import {bracketSheet} from './bracket.js';
import {copyOf, lede, make, makeSheet} from './sheet.js';

/** How wide the sheet is for each kind of list, where it isn't the usual. */
const widths = [['.home-next', 420], ['.home-contenders', 420], ['.home-cards', 340]];

export function home(button) {
  const section = button.closest('section');
  const details = {title: section.querySelector('h2').textContent, subtitle: lede()?.split('. ')[0]};
  const bracket = section.querySelector('.home-bracket');
  if (bracket) return bracketSheet(bracket, details);
  const body = copyOf(section);
  body.querySelectorAll('.home-heading, .note').forEach(part => part.remove());
  // paint.js doesn't draw the mark that the stylesheet puts before these.
  body.querySelectorAll('.home-card-facts').forEach(part => part.prepend(' · '));
  const [, width] = widths.find(([list]) => body.querySelector(list)) ?? [];
  return makeSheet({kind: 'home', ...details, body: make('div', '', ...body.childNodes), width});
}
