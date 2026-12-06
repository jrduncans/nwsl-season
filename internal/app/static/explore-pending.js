// Run while parsing the Explore root, before its server-rendered default can
// be painted. A URL that carries choices (a fragment with a choice, an old
// query or history state) marks the root data-pending, which hides the
// default until explore.js draws the choices and removes the mark.
const exploreRoot = document.currentScript.parentElement;
if (location.hash.includes('=') || location.search || history.state?.explore) exploreRoot.dataset.pending = '';
