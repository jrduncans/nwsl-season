// Copy image: puts an image of a table or chart on the clipboard, to paste into a chat or
// a post. Each kind of button makes its own sheet, and the rest is the same for all.
import {clinching, clinchingFinish, clinchingTeam} from './clinching.js';
import {explore} from './explore.js';
import {forecast} from './forecast.js';
import {match} from './match.js';
import {paint} from './paint.js';
import {race, raceTeam} from './race.js';
import {widen} from './sheet.js';

const kinds = {clinching, 'clinching-finish': clinchingFinish, 'clinching-team': clinchingTeam, explore, forecast, match, race, 'race-team': raceTeam};
/** Sharp on high-density screens, and when opened at full size. */
const SCALE = 3;

async function imageFor(button) {
  const sheet = kinds[button.dataset.share](button);
  try {
    widen(sheet);
    const canvas = await paint(sheet, SCALE);
    // Not toBlob(): Chrome leaves that until the page is idle, which can take seconds.
    const [, encoded] = canvas.toDataURL('image/png').split(',');
    return new Blob([Uint8Array.from(atob(encoded), character => character.charCodeAt(0))], {type: 'image/png'});
  } finally {
    sheet.remove();
  }
}

function download(blob) {
  const link = document.createElement('a');
  link.href = URL.createObjectURL(blob);
  link.download = `${document.title.split(' · ')[0].replace(/[^\p{L}\p{N}]+/gu, '-').toLowerCase()}.png`;
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 60_000);
}

// Safari allows a copy only during the click, so the clipboard gets a promise of the image.
async function share(image) {
  try {
    await navigator.clipboard.write([new ClipboardItem({'image/png': image})]);
    return 'Copied';
  } catch {
    download(await image);
    return 'Downloaded';
  }
}

const labels = new WeakMap();
document.addEventListener('click', async event => {
  const button = event.target.closest('[data-share]');
  if (!button || button.getAttribute('aria-disabled')) return;
  const label = button.querySelector('[data-share-label]') ?? button;
  button.setAttribute('aria-disabled', 'true');
  const image = imageFor(button);
  let result;
  try {
    result = await share(image);
  } catch (error) {
    console.warn('The image could not be made.', error);
    result = 'Couldn’t copy';
  }
  button.removeAttribute('aria-disabled');
  const pending = labels.get(button);
  clearTimeout(pending?.timer);
  const text = pending?.text ?? label.textContent;
  label.textContent = result;
  button.dataset.shared = result;
  labels.set(button, {text, timer: setTimeout(() => { label.textContent = text; delete button.dataset.shared; labels.delete(button); }, 2500)});
});
