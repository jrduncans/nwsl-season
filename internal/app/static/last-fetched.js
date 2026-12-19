// Fills in the footer's "Data last fetched on" time. Every sync moves the
// time, so it lives in a file of its own rather than in each page.
(async () => {
  const line = document.querySelector("[data-last-fetched]");
  if (!line) return;
  // Relative to this script, in static/: Explore can change the page's address
  // before this runs, and the site can be served under a prefix.
  const url = new URL("../last-fetched.json", document.currentScript.src);
  let fetched;
  try {
    const response = await fetch(url);
    if (response.ok) fetched = (await response.json())[line.dataset.lastFetched];
  } catch {
    // Shown as unavailable below.
  }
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
})();
