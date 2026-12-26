// Run while parsing the Explore root, before the page's own default can
// be painted.
{
  const root = document.currentScript.parentElement;
  // A URL that carries choices (a fragment with a choice, or history
  // state) marks the root data-pending, which hides the default until
  // explore.js draws the choices and removes the mark.
  if (location.hash.includes('=') || history.state?.explore) root.dataset.pending = '';
  // Every page shares its data (publisher/src/build/explore.rs), so it links one small file
  // that names the current data files. Fetch them here, while the charts'
  // scripts download. explore.js awaits them. (A preload link wouldn't help:
  // Safari doesn't reuse one for fetch, so it would request the file twice.)
  const loadJSON = async url => {
    const response = await fetch(url);
    if (!response.ok) throw Object.assign(new Error(`${url}: HTTP ${response.status}`), {status: response.status});
    return response.json();
  };
  // A new version of the static site takes a few seconds to reach all of
  // Cloudflare. Until then the small file can name one that isn't there yet, so
  // wait a moment and load again, twice at most.
  const retryMissing = async (load, tries = 2) => {
    try {
      return await load();
    } catch (error) {
      if (error.status !== 404 || tries === 0) throw error;
      await new Promise(resolve => setTimeout(resolve, 2000));
      return retryMissing(load, tries - 1);
    }
  };
  const versionsURL = new URL(root.dataset.versionsUrl, location.href);
  let files;
  const load = part => loadJSON(new URL(files[part], versionsURL));
  // Only the three match-level views need the full match list at startup.
  const initialParts = ['shared', 'all', 'views'];
  if (['season-trend', 'matches', 'head-to-head'].includes(root.dataset.view)) initialParts.push('matches');
  let matchesPromise = null;
  window.NWSLExploreData = {
    // These must match each other, so a retry reads the names again and loads
    // them all.
    ready: retryMissing(async () => {
      files = await loadJSON(versionsURL);
      return Promise.all(initialParts.map(load));
    }),
    // The other basis loads once the page is ready. It must match them too, so
    // its name stays.
    loadNonPenalty: () => retryMissing(() => load('non-penalty')),
    // Loaded on demand when switching from another view to a match-level view.
    loadMatches: () => {
      const pending = matchesPromise ??= retryMissing(() => load('matches'));
      pending.catch(() => { if (matchesPromise === pending) matchesPromise = null; });
      return pending;
    },
  };
  // explore.js reports a failure; until then it isn't unhandled.
  window.NWSLExploreData.ready.catch(() => {});
}
