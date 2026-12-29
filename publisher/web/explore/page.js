// The page around the views: which one shows, on which basis, and the tabs and links.
import {currentParams, defaultView, documentTitleFor, drawsWith, isExploreLink, isPointsOnly, linkParams, linkTo, navigate, picks, replaceURL, requestedView, update, viewGroups, views, wantsNonPenalty} from './address.js';
import {nameBasis, nonPenalty, switchesBasis} from './basis.js';
import {dismiss} from './charts.js';
import {view as distribution} from './distribution.js';
import {view as headToHead} from './head-to-head.js';
import {view as homeAdvantage} from './home-advantage.js';
import {data, root} from './loaded.js';
import {view as matches} from './matches.js';
import {view as parity} from './parity.js';
import {h2hData, otherBasisLoaded, useBasis, useMatches} from './payloads.js';
import {view as seasonTrend} from './season-trend.js';
import {view as table} from './table.js';
import {view as teamHistory} from './team-history.js';
import {view as teamRankings} from './team-rankings.js';
import {view as teamSeasons} from './team-seasons.js';
import {teamDisplays, teamLink, view as teams} from './teams.js';
import {view as thresholds} from './thresholds.js';
import {view as trend} from './trend.js';

// Each view's key, how to draw it for a selection, and what a click on its links does.
const drawn = [teams, teamRankings, seasonTrend, teamHistory, headToHead, trend, distribution, table, homeAdvantage, thresholds, parity, teamSeasons, matches];
const drawnByKey = new Map(drawn.map(view => [view.key, view]));

// A form's submit (Enter in a field) never leaves the page.
root.addEventListener('submit', event => event.preventDefault());
// Switching the penalties basis swaps in the other basis's payloads and
// redraws in place, once they have loaded (applyURL). The capture phase keeps
// the view forms' in-page change handlers from also reacting.
document.addEventListener('change', event => {
  const checkbox = event.target.closest?.('[data-penalties-selector]');
  if (!checkbox) return;
  event.stopPropagation();
  const params = currentParams();
  if (checkbox.checked) params.set('penalties', 'exclude'); else params.delete('penalties');
  navigate(params);
}, true);

const wantsMatches = () => data.matchViews.has(requestedView(currentParams()));
// Loads the match list the first time a view needs it. data-matches says
// loading, then ready. If it fails while the view still waits, the page
// reloads as an ordinary link would open it: the address already names the
// view, and a new page finds the current files or says that they're missing.
function loadMatches() {
  if (h2hData || root.dataset.matches === 'loading') return;
  root.dataset.matches = 'loading';
  data.loadMatches().then(loaded => {
    useMatches(loaded);
    if (wantsMatches()) applyURL();
  }, error => {
    delete root.dataset.matches;
    console.warn('Explore could not load the match list.', error);
    if (wantsMatches()) location.reload();
  });
}

let waitingForOtherBasis = false;
// What to do once a view is drawn, which may wait for data.
let onceDrawn = null;
let lastExcluded = null;

function applyURL() {
  const params = currentParams();
  const requested = requestedView(params);
  const view = views.has(requested) ? requested : defaultView;
  // A view that needs the match list opens at once, and is drawn when it loads.
  const awaitsMatches = data.matchViews.has(view) && !h2hData;
  if (awaitsMatches) loadMatches();
  // Excluding penalties is a choice for the whole visit: a points-only
  // selection keeps it but draws all shots, and a selection the script can't
  // draw without penalties drops it.
  let wanted = wantsNonPenalty(params);
  // Until the other basis loads, what the page shows stays. The address already
  // holds this choice, so later ones add to it, and all are drawn together.
  if (wanted && !views.get(view).bothBases && root.dataset.otherBasis === 'loading') {
    if (!waitingForOtherBasis) {
      waitingForOtherBasis = true;
      otherBasisLoaded.then(() => { waitingForOtherBasis = false; applyURL(); });
    }
    return;
  }
  if (wanted && !views.get(view).bothBases && !switchesBasis(params)) {
    params.delete('penalties');
    replaceURL(params);
    wanted = false;
  }
  if (!views.get(view).bothBases) useBasis(wanted);
  nameBasis(wanted);
  const excluded = params.get('penalties') === 'exclude';
  // The page's own text on both bases follows the named basis (CSS shows
  // data-basis-only content for it); accessible names carry both variants.
  root.dataset.basis = nonPenalty ? 'non-penalty' : 'all';
  root.querySelectorAll('[data-penalties-selector]').forEach(checkbox => { checkbox.checked = excluded; });
  // Every in-page link carries the penalties choice.
  if (excluded !== lastExcluded) {
    lastExcluded = excluded;
    root.querySelectorAll('a[href]').forEach(link => {
      if (!isExploreLink(new URL(link.href))) return;
      const selection = linkParams(link);
      if ((selection.get('penalties') === 'exclude') === excluded) return;
      if (excluded) selection.set('penalties', 'exclude'); else selection.delete('penalties');
      linkTo(link, selection);
    });
  }
  root.querySelectorAll('[data-aria-all]').forEach(element => element.setAttribute('aria-label', nonPenalty ? element.dataset.ariaNp : element.dataset.ariaAll));
  dismiss();
  root.querySelectorAll('[data-panel]').forEach(panel => { panel.hidden = panel.dataset.panel !== view; });
  root.querySelector(`[data-panel="${view}"]`).toggleAttribute('data-awaits-matches', awaitsMatches);
  root.querySelector('[data-matches-loading]').hidden = !awaitsMatches;
  // Views with their own penalties control render no generic selector.
  const select = root.querySelector(`[data-panel="${view}"] [data-penalties-selector]`);
  if (select) select.closest('label').hidden = isPointsOnly(params);
  const {group} = views.get(view);
  root.querySelectorAll('[data-group-views]').forEach(nav => { nav.hidden = nav.dataset.groupViews !== group; });
  root.querySelectorAll('[data-team-display]').forEach(link => {
    const selected = view === 'teams' && link.dataset.teamDisplay ===
      (teamDisplays.includes(params.get('display')) ? params.get('display') : teamDisplays[0]);
    if (selected) link.setAttribute('aria-current', 'page'); else link.removeAttribute('aria-current');
    linkTo(link, teamLink({display: link.dataset.teamDisplay}));
  });
  root.querySelectorAll('[data-group-choice]').forEach(link => {
    if (link.dataset.groupChoice === group) link.setAttribute('aria-current', 'page');
    else link.removeAttribute('aria-current');
  });
  root.querySelectorAll('[data-view-choice]').forEach(link => {
    if (link.dataset.viewChoice === view) link.setAttribute('aria-current', 'page');
    else link.removeAttribute('aria-current');
  });
  document.title = documentTitleFor(params);
  if (!awaitsMatches) drawnByKey.get(view).draw(params);
  root.querySelectorAll('[data-view-choice], [data-group-choice]').forEach(link => {
    const target = link.dataset.viewChoice || viewGroups.find(group => group.key === link.dataset.groupChoice).views[0].key;
    const selection = new URLSearchParams(params); selection.set('view', target);
    linkTo(link, selection);
  });
  if (!awaitsMatches) {
    if (onceDrawn?.view === view) onceDrawn.run();
    onceDrawn = null;
  }
}
drawsWith(applyURL);

// What a plain click on a link does in place. A click that asks for a new tab or window is
// the browser's.
const linkClicks = [
  ...drawn.flatMap(view => view.links || []),
  ['[data-team-season-link]', link => {
    // As a new page would open: at its top, and with the link out of focus.
    onceDrawn = {view: 'season-trend', run: () => {
      const heading = root.querySelector('[data-panel="season-trend"] h2');
      heading.tabIndex = -1; heading.focus({preventScroll: true});
    }};
    navigate(linkParams(link));
    window.scrollTo(0, 0);
  }],
  ['[data-view-choice], [data-group-choice]', link => update(picks(link, ['view']))],
];
root.addEventListener('click', event => {
  if (event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
  for (const [selector, choose] of linkClicks) {
    const link = event.target.closest(selector);
    if (link) { event.preventDefault(); choose(link); }
  }
});
document.addEventListener('pointerdown', event => { if (!event.target.closest('[data-chart]')) dismiss(false); });
document.addEventListener('keydown', event => { if (event.key === 'Escape') dismiss(); });
root.addEventListener('error', event => {
  if (event.target.matches('.team-logo, .explore-scatter-logo')) event.target.style.visibility = 'hidden';
}, true);
window.addEventListener('popstate', applyURL);

export async function start() {
  if (currentParams().get('penalties') === 'exclude') await otherBasisLoaded;
  applyURL();
}
