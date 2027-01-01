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

/** A copy without what only works on the page. */
export function copyOf(element) {
  const copy = element.cloneNode(true);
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
  sheet.style.width = `${width}px`;
  document.body.append(sheet);
  return sheet;
}
