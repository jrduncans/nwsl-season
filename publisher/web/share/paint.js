// Paints an element that is laid out on the page onto a canvas, so the browser can copy it
// as an image. It reads each part's place and computed style, so the stylesheet decides how
// an image looks. It knows only what the share sheet uses (site.css "Share images"): solid
// backgrounds, straight borders, rounded corners, text with the font's usual figures, images, canvases, and SVG shapes.
// It doesn't draw ::before or ::after, gradients, or shadows.

const isClear = color => color === 'transparent' || /^rgba\(.*, 0\)$/.test(color) || /\/ 0\)$/.test(color);

function roundedBox(rect, style) {
  const path = new Path2D();
  const limit = Math.min(rect.width, rect.height) / 2;
  const radii = ['TopLeft', 'TopRight', 'BottomRight', 'BottomLeft'].map(corner => {
    const value = style[`border${corner}Radius`];
    const size = parseFloat(value) || 0;
    return Math.min(limit, value.endsWith('%') ? size / 100 * rect.width : size);
  });
  path.roundRect(rect.x, rect.y, rect.width, rect.height, radii);
  return path;
}

/** A shape that the stylesheet cuts a box to, such as a diamond. */
function clippedBox(rect, {clipPath}) {
  if (!clipPath.startsWith('polygon')) return undefined;
  const path = new Path2D();
  for (const [, x, y] of clipPath.matchAll(/([\d.]+)(?:%|px)? ([\d.]+)(?:%|px)?/g)) path.lineTo(rect.x + x / 100 * rect.width, rect.y + y / 100 * rect.height);
  return path;
}

function paintBox(ctx, element, style) {
  if (!isClear(style.backgroundColor)) {
    ctx.fillStyle = style.backgroundColor;
    for (const rect of element.getClientRects()) ctx.fill(clippedBox(rect, style) ?? roundedBox(rect, style));
  }
  const rect = element.getBoundingClientRect();
  const sides = ['Top', 'Right', 'Bottom', 'Left'].map(side => ({
    side, width: style[`border${side}Style`] === 'none' ? 0 : parseFloat(style[`border${side}Width`]), color: style[`border${side}Color`],
  }));
  if (!sides.some(side => side.width)) return;
  const [first] = sides;
  const dashed = style.borderTopStyle === 'dashed';
  if ((dashed || parseFloat(style.borderTopLeftRadius)) && sides.every(side => side.width === first.width && side.color === first.color)) {
    const inset = first.width / 2;
    ctx.strokeStyle = first.color; ctx.lineWidth = first.width;
    ctx.setLineDash(dashed ? [first.width * 2, first.width * 1.5] : []);
    ctx.stroke(roundedBox(new DOMRect(rect.x + inset, rect.y + inset, rect.width - first.width, rect.height - first.width), style));
    ctx.setLineDash([]);
    return;
  }
  for (const {side, width, color} of sides) {
    if (!width || isClear(color)) continue;
    ctx.fillStyle = color;
    if (side === 'Top' && dashed) {
      ctx.strokeStyle = color; ctx.lineWidth = width; ctx.setLineDash([width * 2, width * 1.5]);
      ctx.beginPath(); ctx.moveTo(rect.x, rect.y + width / 2); ctx.lineTo(rect.right, rect.y + width / 2); ctx.stroke();
      ctx.setLineDash([]);
    } else if (side === 'Top') ctx.fillRect(rect.x, rect.y, rect.width, width);
    else if (side === 'Bottom') ctx.fillRect(rect.x, rect.bottom - width, rect.width, width);
    else if (side === 'Left') ctx.fillRect(rect.x, rect.y, width, rect.height);
    else ctx.fillRect(rect.right - width, rect.y, width, rect.height);
  }
}

// The browser says where each line of the text starts, after wrapping and alignment. The
// canvas sets the letters of a line, because Safari rounds the places of single ones.
function linesOf(node) {
  const range = document.createRange();
  const placeOf = (start, end) => { range.setStart(node, start); range.setEnd(node, end); return range.getClientRects(); };
  const lines = [];
  const add = (text, rect, space) => {
    if (!rect?.width) return;
    const last = lines.at(-1);
    if (last && Math.abs(last.rect.y - rect.y) < 1 && rect.x >= last.rect.x) last.text += space + text;
    else lines.push({text, rect});
  };
  for (const {0: word, index} of node.data.matchAll(/\S+/g)) {
    const rects = placeOf(index, index + word.length);
    const space = /\s/.test(node.data[index - 1] ?? '') ? ' ' : '';
    if (rects.length === 1) add(word, rects[0], space);
    // A word such as "goals–allowed" can break across lines.
    else [...word].forEach((character, at) => add(character, placeOf(index + at, index + at + 1)[0], at ? '' : space));
  }
  return lines;
}

function paintText(ctx, node, style) {
  if (!node.data.trim()) return;
  ctx.font = `${style.fontStyle} ${style.fontWeight} ${style.fontSize} ${style.fontFamily}`;
  ctx.letterSpacing = style.letterSpacing === 'normal' ? '0px' : style.letterSpacing;
  ctx.fillStyle = style.color;
  ctx.textBaseline = 'alphabetic'; ctx.textAlign = 'left';
  const {fontBoundingBoxAscent: ascent, fontBoundingBoxDescent: descent} = ctx.measureText('x');
  for (const {text, rect} of linesOf(node)) {
    ctx.fillText(style.textTransform === 'uppercase' ? text.toUpperCase() : text, rect.x, rect.y + (rect.height - ascent - descent) / 2 + ascent);
  }
}

function paintImage(ctx, image, style) {
  // Another site's image would stop the browser from reading the canvas. Only a team newer
  // than the site's copies of the logos has one.
  if (image.matches('img') && new URL(image.src).origin !== location.origin) return;
  const width = image.naturalWidth ?? image.width, height = image.naturalHeight ?? image.height;
  if (!width || !height) return;
  const box = image.getBoundingClientRect();
  const inset = side => parseFloat(style[`padding${side}`]) + parseFloat(style[`border${side}Width`]);
  const x = box.x + inset('Left'), y = box.y + inset('Top');
  const w = box.width - inset('Left') - inset('Right'), h = box.height - inset('Top') - inset('Bottom');
  const scale = Math.min(w / width, h / height);
  ctx.imageSmoothingQuality = 'high';
  ctx.drawImage(image, x + (w - width * scale) / 2, y + (h - height * scale) / 2, width * scale, height * scale);
}

function shapePath(shape) {
  const number = name => shape[name].baseVal.value;
  const path = new Path2D(shape.tagName === 'path' ? shape.getAttribute('d') : undefined);
  if (shape.tagName === 'line') { path.moveTo(number('x1'), number('y1')); path.lineTo(number('x2'), number('y2')); }
  else if (shape.tagName === 'rect') path.rect(number('x'), number('y'), number('width'), number('height'));
  else if (shape.tagName === 'circle') path.arc(number('cx'), number('cy'), number('r'), 0, Math.PI * 2);
  else if (shape.tagName === 'polyline' || shape.tagName === 'polygon') {
    for (let at = 0; at < shape.points.numberOfItems; at++) { const {x, y} = shape.points.getItem(at); path.lineTo(x, y); }
    if (shape.tagName === 'polygon') path.closePath();
  }
  return path;
}

function paintShape(ctx, shape, style) {
  const matrix = shape.getScreenCTM();
  const path = new Path2D();
  path.addPath(shapePath(shape), matrix);
  ctx.save();
  if (style.fill !== 'none') {
    ctx.globalAlpha *= parseFloat(style.fillOpacity);
    ctx.fillStyle = style.fill; ctx.fill(path, style.fillRule);
  }
  if (style.stroke !== 'none') {
    const scale = style.vectorEffect === 'non-scaling-stroke' ? 1 : Math.sqrt(Math.abs(matrix.a * matrix.d));
    ctx.strokeStyle = style.stroke; ctx.lineWidth = parseFloat(style.strokeWidth) * scale;
    ctx.lineJoin = style.strokeLinejoin; ctx.lineCap = style.strokeLinecap;
    ctx.setLineDash(style.strokeDasharray === 'none' ? [] : style.strokeDasharray.split(/[ ,]+/).map(parseFloat));
    ctx.stroke(path);
  }
  ctx.restore();
}

const shapes = 'path, line, rect, circle, polyline, polygon';

function paintNode(ctx, node) {
  if (node.nodeType === Node.TEXT_NODE) { paintText(ctx, node, getComputedStyle(node.parentElement)); return; }
  if (node.nodeType !== Node.ELEMENT_NODE) return;
  const style = getComputedStyle(node);
  if (style.display === 'none' || style.visibility === 'hidden' || node.matches('.visually-hidden')) return;
  ctx.save();
  ctx.globalAlpha *= parseFloat(style.opacity);
  if (node.matches(shapes)) paintShape(ctx, node, style);
  else if (!(node instanceof SVGElement)) {
    paintBox(ctx, node, style);
    if (style.overflowX !== 'visible') ctx.clip(roundedBox(node.getBoundingClientRect(), style));
  }
  if (node.matches('img, canvas')) paintImage(ctx, node, style);
  else for (const child of node.childNodes) paintNode(ctx, child);
  ctx.restore();
}

/** A canvas with what `element` looks like, `scale` times larger. */
export async function paint(element, scale) {
  // An image that can't load is left out.
  await Promise.all([...element.querySelectorAll('img')].map(image => image.decode().catch(() => {})));
  const {x, y, width, height} = element.getBoundingClientRect();
  const canvas = document.createElement('canvas');
  canvas.width = Math.round(width * scale); canvas.height = Math.round(height * scale);
  const ctx = canvas.getContext('2d');
  // The sheet can end partway into the last row.
  ctx.fillStyle = getComputedStyle(element).backgroundColor;
  ctx.fillRect(0, 0, canvas.width, canvas.height);
  ctx.scale(scale, scale);
  ctx.translate(-x, -y);
  paintNode(ctx, element);
  return canvas;
}
