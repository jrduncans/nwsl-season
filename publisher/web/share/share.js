// Copy image: puts an image of a table or chart on the clipboard, to paste into a chat or
// a post. Each kind of button makes its own sheet, and the rest is the same for all.
import {bracket} from './bracket.js';
import {clinching, clinchingFinish, clinchingTeam} from './clinching.js';
import {evaluation} from './evaluation.js';
import {explore, exploreSeason} from './explore.js';
import {forecast, forecastComparison, forecastMatch} from './forecast.js';
import {home} from './home.js';
import {match, matchBefore, matchPassing, matchTimeline} from './match.js';
import {matchday} from './matchday.js';
import {paint} from './paint.js';
import {race, raceTeam} from './race.js';
import {widen} from './sheet.js';
import {difficulty, standings} from './standings.js';
import {team} from './team.js';

const kinds = {
  bracket, clinching, 'clinching-finish': clinchingFinish, 'clinching-team': clinchingTeam, difficulty, evaluation,
  explore, 'explore-season': exploreSeason, forecast, 'forecast-comparison': forecastComparison, 'forecast-match': forecastMatch,
  home, match, 'match-before': matchBefore, 'match-passing': matchPassing, 'match-timeline': matchTimeline, matchday, race, 'race-team': raceTeam, standings, team,
};
/** Sharp on high-density screens, and when opened at full size. */
const SCALE = 3;

async function imageFor(button) {
  let sheet;
  try {
    sheet = kinds[button.dataset.share](button);
    delete sheet.dataset.unfinished;
  } catch (error) {
    document.querySelector('.share-sheet[data-unfinished]')?.remove();
    throw error;
  }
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

// Apart from the buttons, so that putting a button's words back is not announced too.
const status = document.createElement('div');
status.className = 'visually-hidden';
status.setAttribute('role', 'status');
if (document.querySelector('[data-share]')) document.body.append(status);

// The buttons stay out of a visitor's own screenshot. The shortcuts for one start with
// Command and Shift on a Mac, and with Windows and Shift on Windows, which the page sees
// before the system takes the rest. They return with the next sign of use, but not as the
// keys are let go, when the visitor may still be choosing what to capture.
const isShortcut = event => event.metaKey && event.shiftKey;
const page = document.documentElement;
for (const type of ['keydown', 'pointermove', 'pointerdown', 'focusin']) {
  document.addEventListener(type, event => {
    if (isShortcut(event)) page.dataset.capturing = ''; else delete page.dataset.capturing;
  }, {passive: true, capture: true});
}

const labels = new WeakMap();
document.addEventListener('click', async event => {
  const button = event.target.closest('[data-share]');
  if (!button || button.getAttribute('aria-disabled')) return;
  const label = button.querySelector('[data-share-label]') ?? button;
  button.setAttribute('aria-disabled', 'true');
  const image = imageFor(button);
  // It can fail before share() waits for it, which reports it.
  image.catch(() => {});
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
  status.textContent = result === 'Copied' ? 'Image copied' : result === 'Downloaded' ? 'Image downloaded' : 'The image couldn’t be copied';
  button.dataset.shared = result;
  labels.set(button, {text, timer: setTimeout(() => { label.textContent = text; status.textContent = ''; delete button.dataset.shared; labels.delete(button); }, 2500)});
});
