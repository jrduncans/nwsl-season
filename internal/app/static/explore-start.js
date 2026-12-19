// Run while parsing the Explore root, before its server-rendered default can
// be painted.
{
  const root = document.currentScript.parentElement;
  // A URL that carries choices (a fragment with a choice, an old query or
  // history state) marks the root data-pending, which hides the default until
  // explore.js draws the choices and removes the mark.
  if (location.hash.includes('=') || location.search || history.state?.explore) root.dataset.pending = '';
  // Every page shares its data (explore_data.go), so it links one small file
  // that names the current data files. Fetch them here, while the charts'
  // scripts download. explore.js awaits them. (A preload link wouldn't help:
  // Safari doesn't reuse one for fetch, so it would request the file twice.)
  const loadJSON = url => fetch(url).then(response => response.ok ? response.json() : Promise.reject(new Error(`${url}: HTTP ${response.status}`)));
  const versionsURL = new URL(root.dataset.versionsUrl, location.href);
  const files = loadJSON(versionsURL);
  const load = async part => loadJSON(new URL((await files)[part], versionsURL));
  window.NWSLExploreData = {
    ready: Promise.all(['shared', 'all', 'views'].map(load)),
    // The other basis loads once the page is ready.
    loadNonPenalty: () => load('non-penalty'),
    // The page whose links the shared views were rendered with.
    viewsURL: new URL('../../explore', versionsURL),
  };
  // explore.js reports a failure; until then it isn't unhandled.
  window.NWSLExploreData.ready.catch(() => {});
}
