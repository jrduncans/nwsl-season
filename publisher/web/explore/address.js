// The visitor's current choices, which the address holds, and how a control or link changes them.
import {common} from './loaded.js';
import {basisPayloads, dataNonPenalty} from './payloads.js';
import {createSelections} from './selections.js';

const selections = createSelections(common, nonPenalty => (basisPayloads[nonPenalty] || basisPayloads[dataNonPenalty]).defaults.defaultTeamSeason);
const {paramsOf, linkParts, hrefFor, isExplorePath} = selections;
export const {views, viewGroups, viewChoices, leadMeasures, defaultView, requestedView, smoothingParam, ruleMatches, isPointsOnly, wantsNonPenalty,
  documentTitleFor} = selections;
export const currentParams = () => paramsOf(location, history.state);
// Draws the view that the address names. page.js says how.
let draw;
export const drawsWith = drawing => { draw = drawing; };
// Every choice changes the URL in place: a new history entry, then a redraw.
// navigate adds a history entry only when the address or kept state
// changes, so choosing what is already shown leaves Back where it was.
export const navigate = params => {
  const {href, state} = linkParts(params);
  const unchanged = new URL(href, location.href).href === location.href && (state?.explore ?? null) === (history.state?.explore ?? null);
  history[unchanged ? 'replaceState' : 'pushState'](state, '', href);
  draw();
};
export const replaceURL = params => {
  const {href, state} = linkParts(params);
  history.replaceState(state, '', href);
};
// A link keeps its whole selection, which a click applies in place; its
// href is the shareable URL.
export const linkTo = (link, selection) => {
  const params = new URLSearchParams(selection);
  link.dataset.selection = params.toString();
  link.href = hrefFor(params);
  link.removeAttribute('rel');
};
export const linkParams = link => link.dataset.selection !== undefined ? new URLSearchParams(link.dataset.selection) : paramsOf(new URL(link.href), null);
export const isExploreLink = url => url.origin === location.origin && isExplorePath(url.pathname);
// A view whose choices depend on each other drops those that no longer apply.
const tidies = [];
export const tidiesChoices = tidy => { tidies.push(tidy); };
export function update(changes) {
  const params = currentParams();
  Object.entries(changes).forEach(([key, value]) => { if (value === null) params.delete(key); else params.set(key, value); });
  tidies.forEach(tidy => tidy(params));
  navigate(params);
}
// The choices that a link makes, of those named.
export const picks = (link, names) => { const params = linkParams(link); return Object.fromEntries(names.map(name => [name, params.get(name)])); };
