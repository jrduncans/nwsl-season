// The sheet that an image is painted from: the page's own elements, closer together, with
// what the image needs on its own around them. site.css "Share images" lays it out.

/** About the most that Discord shows an image at. Anything larger is shrunk to fit. */
export const WIDTH = 550, HEIGHT = 350;

export function make(tag, className, ...children) {
  const element = document.createElement(tag);
  if (className) element.className = className;
  element.append(...children.filter(child => child !== undefined && child !== null && child !== ''));
  return element;
}

export const pageTitle = () => document.querySelector('h1').textContent;

/** The season and its competition, which a page of matches names only in its tabs. */
export function competition() {
  const tab = document.querySelector('[aria-label=Competitions] a[aria-current]')?.textContent;
  return tab && tab !== 'Season' ? pageTitle().replace(/matches$/, tab) : pageTitle();
}

/** The line under the page's title, without the period of a single sentence. */
export const lede = () => document.querySelector('.title-band > p')?.textContent.replace(/^([^.]*)\.$/, '$1');

/** A copy without what only works on the page, and if `shownOnly`, without what the page hides for now. */
export function copyOf(element, shownOnly = false) {
  const copy = element.cloneNode(true);
  const parts = [...copy.querySelectorAll('*')];
  element.querySelectorAll('*').forEach((part, at) => { if (part.matches('select')) parts[at].replaceWith(make('span', '', part.selectedOptions[0]?.textContent)); });
  // The stylesheet chooses between a team's names.
  if (shownOnly) element.querySelectorAll('*').forEach((part, at) => {
    const style = getComputedStyle(part);
    if (!part.closest('.team-name, svg, select') && (style.display === 'none' || style.visibility === 'hidden')) parts[at].remove();
  });
  copy.querySelectorAll('[popover]').forEach(popover => popover.remove());
  copy.querySelectorAll('th button, button[popovertarget]').forEach(button => button.replaceWith(...button.childNodes));
  // Nobody can open a closed part of an image, so only what it says while closed stays.
  copy.querySelectorAll('details:not([open])').forEach(details => details.replaceWith(make('p', details.className, ...details.querySelector('summary').childNodes)));
  copy.querySelectorAll('button, select, input, script, [data-share]').forEach(control => control.remove());
  [copy, ...copy.querySelectorAll('[id], [data-chart]')].forEach(part => { part.removeAttribute('id'); part.removeAttribute('data-chart'); });
  // A lazy image that is off the screen never loads.
  copy.querySelectorAll('img').forEach(image => { image.loading = 'eager'; });
  return copy;
}

function pageAddress() {
  const canonical = document.querySelector('link[rel=canonical]')?.href;
  const {host} = new URL(canonical || location.href);
  const path = location.pathname;
  // A long address would be too small to read, and the site's own is enough to find the page.
  return path.length > 1 && path.length <= 32 ? host + path : host;
}

/**
 * The sheet, on the page but off the screen.
 * `kind` names it for the stylesheet, and `note` is a detail for the bottom line.
 */
export function makeSheet({kind, title, subtitle, note, body, width = WIDTH}) {
  const brand = document.querySelector('.brand svg').cloneNode(true);
  const sheet = make('div', `share-sheet share-${kind}`,
    make('div', 'share-top', make('p', '', make('strong', '', title), subtitle && make('span', '', subtitle)), brand),
    make('div', 'share-body', body),
    make('div', 'share-bottom', make('strong', '', pageAddress()),
      make('span', '', [note, 'Data: American Soccer Analysis, CC BY-SA 4.0'].filter(Boolean).join(' · '))));
  sheet.inert = true;
  // share.js takes this off once the sheet is complete.
  sheet.dataset.unfinished = '';
  sheet.style.width = `${width}px`;
  document.body.append(sheet);
  return sheet;
}

/** Gives the sheet the shape, a width and a number of columns, that Discord shrinks least. */
export function fit(sheet, shapes) {
  const use = ([width, columns]) => {
    sheet.style.width = `${width}px`;
    sheet.style.setProperty('--share-columns', columns);
  };
  const shown = shapes.map(shape => {
    use(shape);
    return Math.min(1, WIDTH / shape[0], HEIGHT / sheet.offsetHeight);
  });
  use(shapes[shown.indexOf(Math.max(...shown))]);
}

/** Widens the sheet where a table has more columns than it has room for, so none is cut off. */
export function widen(sheet) {
  const room = sheet.querySelector('.share-body');
  const over = Math.max(0, ...[...sheet.querySelectorAll('table')].map(table => table.getBoundingClientRect().right - room.getBoundingClientRect().right + parseFloat(getComputedStyle(room).paddingRight)));
  if (over) sheet.style.width = `${Math.ceil(sheet.offsetWidth + over)}px`;
}
