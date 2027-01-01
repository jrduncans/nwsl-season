// A copy of one of Explore's charts, which Chart.js draws, at the image's size and in the
// light theme. The chart on the page is resized, drawn, and put back before the browser
// shows a frame, so nothing moves on the page.
import {stripesOf} from '../stripes.js';
import {copyOf} from './sheet.js';

/** As sharp as the rest of the image. */
const SCALE = 3;

/** The name of every token that a chart can use, from the stylesheet's rule for the light theme. */
function tokenNames() {
  for (const sheet of document.styleSheets) {
    if (sheet.href && new URL(sheet.href).origin !== location.origin) continue;
    for (const rule of sheet.cssRules) {
      if (rule.selectorText?.includes('.share-sheet') && rule.selectorText.includes(':root')) return [...rule.style].filter(name => name.startsWith('--') && !name.startsWith('--chrome'));
    }
  }
  return [];
}

/** From each color of the page's theme to the sheet's, which is always light. */
export function lightColors(sheet) {
  const page = getComputedStyle(document.documentElement), light = getComputedStyle(sheet);
  const colors = new Map();
  for (const name of tokenNames()) {
    const from = page.getPropertyValue(name).trim(), to = light.getPropertyValue(name).trim();
    if (from !== to && !colors.has(from)) colors.set(from, to);
  }
  const striped = light.getPropertyValue('--h2h-away').trim(), paper = light.getPropertyValue('--paper').trim();
  return (value, ctx) => {
    if (!colors.size) return value;
    if (value instanceof CanvasPattern) return stripesOf(ctx, paper, striped);
    if (colors.has(value)) return colors.get(value);
    // Some charts add an opacity, as two more digits, to a token's color.
    const [, solid, opacity] = /^(#[0-9a-f]{6})([0-9a-f]{2})$/i.exec(value) ?? [];
    return colors.has(solid) ? colors.get(solid) + opacity : value;
  };
}

/** The legend's mark for an away match. */
export function stripedBox(sheet) {
  const light = getComputedStyle(sheet);
  const box = document.createElement('canvas');
  box.className = 'share-stripes'; box.width = 12 * SCALE; box.height = 9 * SCALE;
  const ctx = box.getContext('2d');
  ctx.scale(SCALE, SCALE);
  ctx.fillStyle = stripesOf(ctx, light.getPropertyValue('--paper'), light.getPropertyValue('--h2h-away')); ctx.fillRect(0, 0, 12, 9);
  return box;
}

/**
 * Runs `draw` with the canvas changing each color it is given, and leaving out another
 * site's images, as the painter does: they would stop the browser from reading it.
 */
function recolored(ctx, light, draw) {
  for (const name of ['fillStyle', 'strokeStyle']) {
    const {get, set} = Object.getOwnPropertyDescriptor(CanvasRenderingContext2D.prototype, name);
    Object.defineProperty(ctx, name, {configurable: true, get() { return get.call(ctx); }, set(value) { set.call(ctx, light(value, ctx)); }});
  }
  ctx.drawImage = (image, ...place) => {
    if (image instanceof HTMLImageElement && new URL(image.src).origin !== location.origin) return;
    CanvasRenderingContext2D.prototype.drawImage.call(ctx, image, ...place);
  };
  try { draw(); } finally { delete ctx.fillStyle; delete ctx.strokeStyle; delete ctx.drawImage; }
}

/** A copy of `wrap`, which holds a chart and what the page lays over it. */
export function copyOfChart(wrap, sheet, {width, height, labels, bar, untitled = []}) {
  const canvas = wrap.querySelector('canvas');
  const chart = globalThis.Chart.getChart(canvas);
  const names = wrap.querySelector('.explore-team-labels');
  const picture = document.createElement('canvas');
  // Each update of a chart replaces these objects, so they are looked up each time.
  const titleOf = axis => chart.config.options.scales[axis].title;
  const titles = untitled.filter(axis => titleOf(axis)?.display);
  const thickness = chart.data.datasets.map(dataset => dataset.barThickness);
  let copy;
  // An image has no pointer, so nothing in it is pointed at.
  chart.setActiveElements([]); chart.tooltip.setActiveElements([], {x: 0, y: 0});
  try {
    // The chart leaves as much room as its teams' names take.
    if (names) names.style.width = `${labels}px`;
    if (bar) chart.data.datasets.forEach(dataset => { dataset.barThickness = bar; });
    titles.forEach(axis => { titleOf(axis).display = false; });
    chart.options.devicePixelRatio = SCALE;
    recolored(chart.ctx, lightColors(sheet), () => { chart.resize(width, height); chart.update('none'); });
    picture.width = canvas.width; picture.height = canvas.height;
    picture.getContext('2d').drawImage(canvas, 0, 0);
    copy = copyOf(wrap, true);
  } finally {
    names?.removeAttribute('style');
    if (bar) chart.data.datasets.forEach((dataset, at) => { dataset.barThickness = thickness[at]; });
    titles.forEach(axis => { titleOf(axis).display = true; });
    chart.options.devicePixelRatio = undefined;
    chart.resize(); chart.update('none');
  }
  picture.style.width = `${width}px`; picture.style.height = `${height}px`;
  copy.querySelector('canvas').replaceWith(picture);
  copy.style.height = '';
  return copy;
}
