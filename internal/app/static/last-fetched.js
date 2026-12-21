// Fills in the footer's "Data last fetched on" time. Every sync moves the
// time, so it lives in a file of its own rather than in each page.
//
// The static site also lists each stage's unplayed kickoffs in the file, under
// "unfinished", and marks its late-results notice with the stage
// (data-results-due-in), because when a result is late depends on the time,
// which a page can't know when it's built. The Go server writes the earliest
// kickoff in the notice itself (data-results-due), and standings.js handles
// that, so its pages have neither and this does nothing more for them.
(async () => {
  const line = document.querySelector("[data-last-fetched]");
  const notice = document.querySelector("[data-results-due-in]");
  if (!line && !notice) return;
  // Relative to this script, in static/: Explore can change the page's address
  // before this runs, and the site can be served under a prefix.
  const url = new URL("../last-fetched.json", document.currentScript.src);
  let file;
  try {
    const response = await fetch(url);
    if (response.ok) file = await response.json();
  } catch {
    // Shown as unavailable below.
  }
  if (line) showFetched(line, file?.[line.dataset.lastFetched]);
  if (notice) notice.hidden = !hasLateResult(file?.unfinished?.[notice.dataset.resultsDueIn]);
})();

function showFetched(line, fetched) {
  const date = new Date(fetched);
  if (Number.isNaN(date.getTime())) {
    line.textContent = "Data fetch time unavailable";
  } else {
    const day = new Intl.DateTimeFormat(undefined, { weekday: "short", month: "short", day: "numeric" }).format(date);
    const time = new Intl.DateTimeFormat(undefined, { hour: "numeric", minute: "2-digit", timeZoneName: "short" }).format(date);
    const element = line.querySelector("time");
    element.dateTime = fetched;
    element.textContent = `${day} at ${time}`;
  }
  line.hidden = false;
}

// Whether a match should have finished by now, as for the Go server's notice
// (docs/standings-and-schedule-guide.md, "Results delay notice"): one kicked
// off more than 2.5 hours ago, but not more than 72, which is almost certainly
// postponed.
function hasLateResult(kickoffs) {
  if (!Array.isArray(kickoffs)) return false;
  const hour = 60 * 60 * 1000;
  return kickoffs.some((kickoff) => {
    const since = Date.now() - new Date(kickoff).getTime();
    return since >= 2.5 * hour && since <= 72 * hour;
  });
}
