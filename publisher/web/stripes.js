// The fill of an away match's bar. Explore's charts draw it, and so do copied images of them.

/** Diagonal stripes of `ink` on `paper`. */
export function stripesOf(ctx, paper, ink) {
  // A high-resolution tile keeps the prescribed 3.4px spacing and 1.5px
  // stripe width at 45 degrees at every device pixel ratio.
  const tile = document.createElement('canvas'); tile.width = tile.height = Math.round(340 * Math.SQRT2);
  const brush = tile.getContext('2d');
  brush.fillStyle = paper; brush.fillRect(0, 0, tile.width, tile.height);
  brush.strokeStyle = ink; brush.lineWidth = 150;
  for (const offset of [-tile.width, 0, tile.width]) {
    brush.beginPath(); brush.moveTo(offset - tile.width, -tile.height); brush.lineTo(offset + 2 * tile.width, 2 * tile.height); brush.stroke();
  }
  const stripes = ctx.createPattern(tile, 'repeat'); stripes.setTransform(new DOMMatrix().scale(.01));
  return stripes;
}
