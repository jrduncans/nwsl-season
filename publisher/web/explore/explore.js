// Explore starts here: it waits for the page's data, adds the panels that the page doesn't
// hold, and starts page.js.
import {data, receive, root} from './loaded.js';

(async () => {
  if (!root) return;
  // The page links its data (explore-start.js) instead of embedding it.
  // data-loading marks the page until it loads. explore-start.js marks a
  // URL with choices data-pending, which hides the page's own default
  // until page.js first draws them.
  root.dataset.loading = '';
  let common, rendered, sharedViews, initialMatches;
  try {
    [common, rendered, sharedViews, initialMatches] = await data.ready;
  } catch (error) {
    root.querySelector('[data-explore-unavailable]').hidden = false;
    delete root.dataset.loading;
    delete root.dataset.pending;
    console.warn('Explore could not load its data.', error);
    return;
  }
  // The page holds only its own view. Add the others, hidden, so switching
  // views draws them in place.
  const added = document.createElement('template');
  added.innerHTML = sharedViews;
  const ownView = root.querySelector('[data-panel]').dataset.panel;
  [...added.content.children].filter(panel => panel.dataset.panel !== ownView).forEach(panel => {
    panel.hidden = true;
    root.querySelector('#explore-chart-help').before(panel);
  });
  Object.assign(root.dataset, common.defaults, {defaultTeamSeason: rendered.defaultTeamSeason});
  receive({common, rendered, initialMatches});
  // The other modules read the data and the panels as they start, so they start only now.
  // The bundler puts them in this same file: nothing more is fetched.
  const {start} = await import('./page.js');
  await start();
  delete root.dataset.loading;
  delete root.dataset.pending;
})();
