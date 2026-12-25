// The season picker in the header of every page. A season's option leads to the same page
// in that season where there is one, so the links are the page's own.
const seasonSelector = document.querySelector("[data-season-selector]");

seasonSelector?.addEventListener("change", () => {
  const destinations = Array.from(document.querySelectorAll("a[data-season-destination]"));
  destinations.find((link) => link.dataset.seasonDestination === seasonSelector.value)?.click();
});

// Back can bring a page back with the season that was picked to leave it.
window.addEventListener("pageshow", () => {
  const rendered = Array.from(seasonSelector?.options ?? []).find((option) => option.defaultSelected);
  if (rendered) seasonSelector.value = rendered.value;
});
