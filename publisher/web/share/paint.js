// Paints an element that is laid out on the page onto a canvas, so the browser can copy it
// as an image. It reads each part's place and computed style, so the stylesheet decides how
// an image looks. It knows only what the share sheet uses (site.css "Share images"): solid
// backgrounds, straight borders, rounded corners, text with the
// font's usual figures and its shadow, images, canvases, and SVG shapes, text, and images.
// It doesn't draw ::before or ::after, gradients, or the shadows of boxes.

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

/** The dashes of a border, as long as the browser's are, or none if it is solid. */
const dashes = (line, width) => line === 'dashed' ? [width * 2, width * 1.5] : line === 'dotted' ? [width, width] : [];

function paintBox(ctx, element, style) {
  if (!isClear(style.backgroundColor)) {
    ctx.fillStyle = style.backgroundColor;
    for (const rect of element.getClientRects()) ctx.fill(clippedBox(rect, style) ?? roundedBox(rect, style));
  }
  const rect = element.getBoundingClientRect();
  const sides = ['Top', 'Right', 'Bottom', 'Left'].map(side => ({
    side, width: parseFloat(style[`border${side}Width`]), color: style[`border${side}Color`], pattern: dashes(style[`border${side}Style`], parseFloat(style[`border${side}Width`])),
  }));
  if (!sides.some(side => side.width)) return;
  const [first] = sides;
  if ((first.pattern.length || parseFloat(style.borderTopLeftRadius)) && sides.every(side => side.width === first.width && side.color === first.color)) {
    const inset = first.width / 2;
    ctx.strokeStyle = first.color; ctx.lineWidth = first.width;
    ctx.setLineDash(first.pattern);
    ctx.stroke(roundedBox(new DOMRect(rect.x + inset, rect.y + inset, rect.width - first.width, rect.height - first.width), style));
    ctx.setLineDash([]);
    return;
  }
  for (const {side, width, color, pattern} of sides) {
    if (!width || isClear(color)) continue;
    const isAcross = side === 'Top' || side === 'Bottom';
    const near = {Top: rect.y, Left: rect.x, Bottom: rect.bottom - width, Right: rect.right - width}[side];
    if (pattern.length) {
      ctx.strokeStyle = color; ctx.lineWidth = width; ctx.setLineDash(pattern);
      ctx.beginPath();
      if (isAcross) { ctx.moveTo(rect.x, near + width / 2); ctx.lineTo(rect.right, near + width / 2); } else { ctx.moveTo(near + width / 2, rect.y); ctx.lineTo(near + width / 2, rect.bottom); }
      ctx.stroke(); ctx.setLineDash([]);
      continue;
    }
    ctx.fillStyle = color;
    if (isAcross) ctx.fillRect(rect.x, near, rect.width, width); else ctx.fillRect(near, rect.y, width, rect.height);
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

/** The text of an SVG, on one line. Safari gives a range in it the wrong place. */
function paintLabel(ctx, label, style) {
  const {a, b, c, d, e, f} = label.getScreenCTM();
  const {x, y} = label.getStartPositionOfChar(0);
  ctx.save();
  ctx.transform(a, b, c, d, e, f);
  ctx.fillStyle = style.fill;
  ctx.fillText(label.textContent.trim(), x, y);
  ctx.restore();
}

/** The outline that text-shadow gives a label on a chart, without the text. */
function paintShadow(ctx, text, x, y, {textShadow}) {
  if (textShadow === 'none') return;
  const {a: scale} = ctx.getTransform();
  // The text itself is drawn off the canvas. Its shadow's place and blur ignore the scale.
  const away = 10_000;
  ctx.save();
  ctx.fillStyle = '#000';
  for (const [, color, across, down, blur] of textShadow.matchAll(/(\w+\([^)]*\)) ([-\d.]+)px ([-\d.]+)px ([\d.]+)px/g)) {
    ctx.shadowColor = color; ctx.shadowBlur = blur * scale;
    ctx.shadowOffsetX = (away + Number(across)) * scale; ctx.shadowOffsetY = down * scale;
    ctx.fillText(text, x - away, y);
  }
  ctx.restore();
}

function paintText(ctx, node, style) {
  if (!node.data.trim()) return;
  ctx.font = `${style.fontStyle} ${style.fontWeight} ${style.fontSize} ${style.fontFamily}`;
  ctx.letterSpacing = style.letterSpacing === 'normal' ? '0px' : style.letterSpacing;
  ctx.textBaseline = 'alphabetic'; ctx.textAlign = 'left';
  if (node.parentElement instanceof SVGElement) { paintLabel(ctx, node.parentElement, style); return; }
  ctx.fillStyle = style.color;
  const {fontBoundingBoxAscent: ascent, fontBoundingBoxDescent: descent} = ctx.measureText('x');
  for (const {text, rect} of linesOf(node)) {
    const line = style.textTransform === 'uppercase' ? text.toUpperCase() : text;
    const y = rect.y + (rect.height - ascent - descent) / 2 + ascent;
    paintShadow(ctx, line, rect.x, y, style);
    ctx.fillText(line, rect.x, y);
  }
}

/** The pictures of SVG image elements, which a canvas can't draw themselves. */
const pictures = new WeakMap();

function paintImage(ctx, element, style) {
  const image = pictures.get(element) ?? element;
  // Another site's image would stop the browser from reading the canvas. Only a team newer
  // than the site's copies of the logos has one.
  if (image.matches('img') && new URL(image.src).origin !== location.origin) return;
  const width = image.naturalWidth ?? image.width, height = image.naturalHeight ?? image.height;
  if (!width || !height) return;
  const box = element.getBoundingClientRect();
  const inset = side => (parseFloat(style[`padding${side}`]) || 0) + (parseFloat(style[`border${side}Width`]) || 0);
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
  const opacity = ctx.globalAlpha;
  if (style.fill !== 'none') {
    ctx.globalAlpha = opacity * parseFloat(style.fillOpacity);
    ctx.fillStyle = style.fill; ctx.fill(path, style.fillRule);
  }
  if (style.stroke !== 'none') {
    const scale = style.vectorEffect === 'non-scaling-stroke' ? 1 : Math.sqrt(Math.abs(matrix.a * matrix.d));
    ctx.globalAlpha = opacity * parseFloat(style.strokeOpacity);
    ctx.strokeStyle = style.stroke; ctx.lineWidth = parseFloat(style.strokeWidth) * scale;
    ctx.lineJoin = style.strokeLinejoin; ctx.lineCap = style.strokeLinecap;
    ctx.setLineDash(style.strokeDasharray === 'none' ? [] : style.strokeDasharray.split(/[ ,]+/).map(parseFloat));
    ctx.stroke(path);
  }
  ctx.restore();
}

const shapes = 'path, line, rect, circle, polyline, polygon';

function paintNode(ctx, node) {
  if (node.nodeType === Node.TEXT_NODE) {
    if (!node.parentElement.matches('title')) paintText(ctx, node, getComputedStyle(node.parentElement));
    return;
  }
  if (node.nodeType !== Node.ELEMENT_NODE) return;
  const style = getComputedStyle(node);
  if (style.display === 'none' || style.visibility === 'hidden' || node.matches('.visually-hidden')) return;
  ctx.save();
  ctx.globalAlpha *= parseFloat(style.opacity);
  if (node.matches(shapes)) paintShape(ctx, node, style);
  else if (!(node instanceof SVGElement)) {
    paintBox(ctx, node, style);
    if (style.overflowX !== 'visible') ctx.clip(roundedBox(node.getBoundingClientRect(), style));
  } else if (node.matches('svg') && style.overflowX !== 'visible') ctx.clip(roundedBox(node.getBoundingClientRect(), style));
  if (node.matches('img, canvas, image')) paintImage(ctx, node, style);
  else for (const child of node.childNodes) paintNode(ctx, child);
  ctx.restore();
}

/** A canvas with what `element` looks like, `scale` times larger. */
export async function paint(element, scale) {
  // An image that can't load is left out.
  element.querySelectorAll('svg image').forEach(image => pictures.set(image, Object.assign(new Image(), {src: image.href.baseVal})));
  await Promise.all([...element.querySelectorAll('img, svg image')].map(image => (pictures.get(image) ?? image).decode().catch(() => {})));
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
