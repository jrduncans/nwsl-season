// Switching the penalties basis is a full server render: follow the hidden
// link that carries the current page state with the chosen basis applied. The
// capture phase keeps Explore's in-page form handlers from also reacting.
document.addEventListener("change", (event) => {
  const select = event.target.closest?.("[data-penalties-selector]");
  if (!select) return;
  event.stopPropagation();
  const links = Array.from(select.closest("label")?.parentElement?.querySelectorAll("a[data-penalties-choice]") ?? []);
  links.find((link) => link.dataset.penaltiesChoice === select.value)?.click();
}, true);

// Back can reload a page rather than restore it from the back/forward cache,
// and the browser then puts earlier form values back after these scripts have
// run, without a change event. Every pageshow (fresh load, reload or cache
// restore) re-syncs controls with the page. The pickers name the page itself,
// so they return to the option the server rendered as selected.
window.addEventListener("pageshow", () => {
  document.querySelectorAll("[data-season-selector], [data-stage-selector]").forEach((select) => {
    const rendered = Array.from(select.options).find((option) => option.defaultSelected);
    if (rendered) select.value = rendered.value;
  });
});

document.addEventListener("change", (event) => {
  const season = event.target.closest("[data-season-selector]");
  if (season) {
    const switcher = season.closest("[data-season-switcher]");
    const destinations = Array.from(switcher?.querySelectorAll("a[data-season-destination]") ?? []);
    const destination = destinations.find((link) => link.dataset.seasonDestination === season.value);
    if (destination) destination.click();
    return;
  }

  const stage = event.target.closest("[data-stage-selector]");
  if (stage) {
    const switcher = stage.closest("[data-stage-switcher]");
    const destinations = Array.from(switcher?.querySelectorAll("a[data-stage-destination]") ?? []);
    const destination = destinations.find((link) => link.dataset.stageDestination === stage.value);
    if (destination) destination.click();
    return;
  }

  const form = event.target.closest("form[data-auto-submit]");
  if (!form || !(event.target.tagName === "SELECT" || event.target.type === "radio")) return;
  form.requestSubmit();
});

// The Stats and Values controls are disabled until this script can apply them.
document.querySelectorAll("[data-standings-control]").forEach((control) => { control.disabled = false; });

// Both outlook views use the same rendered forecast. Keep the table's expanded
// distributions in the DOM when switching, without changing scenario or URL state.
document.querySelectorAll("[data-forecast-view-control]").forEach((control) => {
  const section = control.closest(".forecast-results");
  const panels = section?.querySelectorAll("[data-forecast-view-panel]");
  if (!panels?.length) return;
  const playoffs = section.hasAttribute("data-playoff-forecast");
  const restored = playoffs && Array.from(panels).find((panel) => `#${panel.id}` === location.hash);
  if (restored) control.querySelector(`input[value="${restored.dataset.forecastViewPanel}"]`).checked = true;
  const showView = () => {
    const view = control.querySelector("input:checked")?.value ?? "table";
    panels.forEach((panel) => { panel.hidden = panel.dataset.forecastViewPanel !== view; });
    if (playoffs) {
      // Fragments keep presentation out of forecast inputs. Browsers retain
      // the form's fragment through the scenario's relative 303 redirect.
      const fragment = `#forecast-${view}-panel`;
      document.querySelectorAll("[data-playoff-preserve-view], [data-playoff-scenario], [data-forecast-controls] form").forEach((element) => {
        const attribute = element.tagName === "FORM" ? "action" : "href";
        element.setAttribute(attribute, element.getAttribute(attribute).split("#")[0] + fragment);
      });
    }
  };
  control.addEventListener("change", showView);
  control.disabled = false;
  showView();
  if (restored) requestAnimationFrame(() => section.scrollIntoView({block: "start"}));
});

// Only show a scroll hint when its table actually needs one, at any width.
document.querySelectorAll("[data-playoff-table-scroll]").forEach((scrollport) => {
  const hint = scrollport.previousElementSibling;
  const update = () => { hint.hidden = !scrollport.clientWidth || scrollport.scrollWidth <= scrollport.clientWidth + 1; };
  const observer = new ResizeObserver(update);
  observer.observe(scrollport);
  observer.observe(scrollport.querySelector("table"));
  update();
});

// Keep the server-rendered grouped winner selector usable without JavaScript.
// With it, choose the match and winner separately; the submitted selection
// still carries both participants so stale scenarios retain their checks.
document.querySelectorAll("[data-playoff-scenario]").forEach((form) => {
  const match = form.querySelector("[data-playoff-match]");
  const winner = form.querySelector("[name=selection]");
  const groups = new Map(Array.from(winner.querySelectorAll("optgroup"), (group) => [group.dataset.playoffMatchId, group]));
  const update = () => {
    const group = groups.get(match.value);
    winner.replaceChildren(...Array.from(group.children, (option) => option.cloneNode(true)));
  };
  match.addEventListener("change", update);
  form.querySelector("[data-playoff-match-field]").hidden = false;
  update();
});

// Both bracket views use their rendered feeder IDs. Measurements make room
// for wrapped names, longer candidate lists, and results that shorten a list.
// The public bracket keeps its round-by-round reading order on phones.
document.querySelectorAll("[data-bracket-layout]").forEach((root, rootIndex) => {
  const rounds = Array.from(root.querySelectorAll("[data-bracket-round]"));
  const columns = rounds.map((round) => Array.from(round.querySelectorAll("[data-bracket-node]")));
  const cards = columns.flat();
  const publicBracket = root.classList.contains("bracket");
  const scrollport = publicBracket ? root : root.closest(".playoff-bracket-scroll");
  const explorer = document.createElement("div");
  explorer.className = "bracket-explorer";
  scrollport.before(explorer);
  const navigation = document.createElement("nav");
  navigation.className = "bracket-round-nav";
  navigation.setAttribute("aria-label", "Jump to bracket round");
  navigation.hidden = true;
  rounds.forEach((round, index) => {
    const heading = round.querySelector("h2");
    heading.id = `bracket-round-${rootIndex}-${index}`;
    const button = document.createElement("button");
    button.type = "button";
    button.textContent = heading.textContent;
    button.setAttribute("aria-controls", heading.id);
    button.addEventListener("click", () => {
      if (publicBracket && matchMedia("(max-width: 700px)").matches) {
        heading.scrollIntoView({block: "start"});
      } else {
        scrollport.scrollTo({left: scrollport.scrollLeft + round.getBoundingClientRect().left - scrollport.getBoundingClientRect().left - scrollport.clientLeft});
      }
    });
    navigation.append(button);
  });
  const hint = document.createElement("p");
  hint.className = "playoff-overflow-hint";
  hint.textContent = "Scroll horizontally to follow the bracket →";
  hint.hidden = true;
  explorer.append(navigation, hint, scrollport);
  const updateNavigation = () => {
    const vertical = publicBracket && matchMedia("(max-width: 700px)").matches;
    const overflow = scrollport.scrollWidth > scrollport.clientWidth + 1;
    navigation.hidden = rounds.length < 2 || !(vertical || overflow);
    hint.hidden = !overflow;
  };
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.classList.add("bracket-connectors");
  svg.setAttribute("aria-hidden", "true");
  root.prepend(svg);
  let pending = false;
  const layout = () => {
    pending = false;
    if (!root.getClientRects().length) return;
    if (publicBracket && matchMedia("(max-width: 700px)").matches) {
      root.classList.remove("bracket-is-laid-out");
      updateNavigation();
      return;
    }
    const nodes = new Map();
    const gap = 24;
    let height = 0;
    columns.forEach((column, roundIndex) => {
      const current = column.map((card, index) => {
        const sources = Array.from(card.querySelectorAll("[data-bracket-source]"), (anchor) => nodes.get(anchor.dataset.bracketSource)).filter(Boolean);
        const fraction = sources.length ? sources.reduce((sum, node) => sum + node.fraction, 0) / sources.length : (index + .5) / column.length;
        return {card, roundIndex, fraction, height: card.getBoundingClientRect().height};
      }).sort((a, b) => a.fraction - b.fraction);
      // In a partially known reseeded round an unknown path may share the
      // known path's lane. Spread that round until its opponents are known.
      if (current.some((node, i) => i > 0 && node.fraction - current[i - 1].fraction < .001)) {
        current.forEach((node, i) => { node.fraction = (i + .5) / current.length; });
      }
      current.forEach((node, i) => {
        height = Math.max(height, node.height / (2 * Math.min(node.fraction, 1 - node.fraction)));
        if (i > 0) {
          const prior = current[i - 1];
          height = Math.max(height, (prior.height / 2 + node.height / 2 + gap) / (node.fraction - prior.fraction));
        }
        nodes.set(node.card.dataset.bracketNode, node);
      });
    });
    height = Math.ceil(height);
    root.style.setProperty("--bracket-height", `${height}px`);
    nodes.forEach((node) => node.card.style.setProperty("--bracket-top", `${node.fraction * height - node.height / 2}px`));
    root.classList.add("bracket-is-laid-out");
    const bounds = root.getBoundingClientRect();
    svg.setAttribute("viewBox", `0 0 ${bounds.width} ${bounds.height}`);
    const paths = [];
    nodes.forEach((target) => {
      const to = target.card.getBoundingClientRect();
      target.card.querySelectorAll("[data-bracket-source]").forEach((anchor) => {
        const source = nodes.get(anchor.dataset.bracketSource);
        if (!source || source.roundIndex >= target.roundIndex) return;
        const from = source.card.getBoundingClientRect();
        const entry = anchor.getBoundingClientRect();
        const x1 = from.right - bounds.left, x2 = to.left - bounds.left;
        const y1 = from.y + from.height / 2 - bounds.top, y2 = entry.y + entry.height / 2 - bounds.top;
        const middle = (x1 + x2) / 2;
        const path = document.createElementNS(svg.namespaceURI, "path");
        path.setAttribute("d", `M${x1},${y1} H${middle} V${y2} H${x2}`);
        path.dataset.bracketFrom = source.card.dataset.bracketNode;
        path.dataset.bracketTo = target.card.dataset.bracketNode;
        paths.push(path);
      });
    });
    svg.replaceChildren(...paths);
    updateNavigation();
  };
  const schedule = () => {
    if (pending) return;
    pending = true;
    requestAnimationFrame(layout);
  };
  const observer = new ResizeObserver(schedule);
  cards.forEach((card) => observer.observe(card));
  observer.observe(scrollport);
  // Visibility changes when the forecast tab opens; card observations also
  // cover font and logo loads without needing to re-run the forecast.
  window.addEventListener("resize", schedule);
  schedule();
});

document.addEventListener("change", (event) => {
  const button = event.target.closest("[data-standings-mode-value]");
  if (!button) return;

  const display = button.closest("[data-standings]");
  const mode = button.dataset.standingsModeValue;
  if (!display || !["per-game", "total"].includes(mode) || display.dataset.standingsMode === mode) return;

  display.classList.add("is-switching");
  requestAnimationFrame(() => {
    display.dataset.standingsMode = mode;
    sortStandings(display, mode, display.dataset.standingsStat);
    display.querySelectorAll("[data-standings-mode-label]").forEach((label) => {
      label.textContent = mode === "per-game" ? label.dataset.perGame : label.dataset.total;
    });
    updateStandingsValues(display, mode);
    requestAnimationFrame(() => display.classList.remove("is-switching"));
  });
});

document.addEventListener("change", (event) => {
  const button = event.target.closest("[data-standings-stat-value]");
  if (!button) return;

  const display = button.closest("[data-standings]");
  const stat = button.dataset.standingsStatValue;
  if (!display || !["goals", "xg"].includes(stat) || display.dataset.standingsStat === stat) return;

  display.dataset.standingsStat = stat;
  display.querySelectorAll("[data-standings-points-label]").forEach((label) => {
    label.textContent = stat === "xg" ? label.dataset.xgLabel : label.dataset.goalsLabel;
    label.title = stat === "xg" ? "xPoints from ASA's match xG model" : "Official standings points";
  });
  display.querySelectorAll("[data-standings-caption]").forEach((caption) => {
    caption.textContent = stat === "xg" ? caption.dataset.xgLabel : caption.dataset.goalsLabel;
  });
  updateStandingsValues(display, display.dataset.standingsMode);
  sortStandings(display, display.dataset.standingsMode, stat);
});

function updateStandingsValues(display, mode) {
  const stat = display.dataset.standingsStat;
  display.querySelectorAll("[data-standings-value]").forEach((value) => {
    const cell = value.parentElement;
    const key = cell.hasAttribute("data-standings-points") && stat === "xg"
      ? mode === "per-game" ? "xgPerGame" : "xgTotal"
      : mode === "per-game" ? "perGame" : "total";
    value.textContent = cell.dataset[key];
  });
}

function formatLocalTime(utc) {
  const date = new Date(utc);
  if (Number.isNaN(date.getTime())) return null;
  const datePart = new Intl.DateTimeFormat(undefined, {
    weekday: "short",
    month: "short",
    day: "numeric",
  }).format(date);
  const timePart = new Intl.DateTimeFormat(undefined, {
    hour: "numeric",
    minute: "2-digit",
    timeZoneName: "short",
  }).format(date);
  return `${datePart} at ${timePart}`;
}

function localizeTimes() {
  document.querySelectorAll("[data-local-time]").forEach((element) => {
    if (element.tagName === "OPTION") return;
    const localTime = formatLocalTime(element.dataset.localTime);
    if (!localTime) return;
    element.textContent = localTime;
  });
  document.querySelectorAll("[data-local-date]").forEach((element) => {
    const date = new Date(element.dataset.localDate);
    if (Number.isNaN(date.getTime())) return;
    element.textContent = new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric" }).format(date);
  });
}

function updateForecastOutcomeLabels() {
  const fixture = document.querySelector("#forecast-fixture");
  const selected = fixture?.selectedOptions[0];
  if (!selected) return;
  const home = document.querySelector('[data-forecast-outcome="h"]');
  const away = document.querySelector('[data-forecast-outcome="a"]');
  if (home) home.textContent = `${selected.dataset.homeTeam} win`;
  if (away) away.textContent = `${selected.dataset.awayTeam} win`;
}

function formatForecastFixtureLabel(option, teamID) {
  const localTime = formatLocalTime(option.dataset.localTime) ?? option.dataset.kickoffFallback;
  let label = option.dataset.fixtureLabel;
  if (teamID === option.dataset.homeTeamId) label = option.dataset.homeLabel;
  if (teamID === option.dataset.awayTeamId) label = option.dataset.awayLabel;
  option.textContent = `${localTime} · ${label}`;
}

function forecastOutcomeLabel(option, outcome) {
  if (outcome === "h") return `${option.dataset.homeTeam} win`;
  if (outcome === "a") return `${option.dataset.awayTeam} win`;
  return "Draw";
}

function setupForecastAssumptionBuilder() {
  const builder = document.querySelector("form[data-assumption-builder]");
  const team = document.querySelector("#forecast-team");
  const fixture = document.querySelector("#forecast-fixture");
  const outcomes = Array.from(builder?.querySelectorAll('input[name="outcome"]') ?? []);
  const addButton = builder?.querySelector('button[type="submit"]:not([form])');
  const updateButton = document.querySelector("#forecast-update-button");
  const empty = document.querySelector("#forecast-fixture-empty");
  const pendingSection = document.querySelector("#forecast-pending");
  const pendingList = document.querySelector("#forecast-pending-list");
  const pendingStatus = document.querySelector("#forecast-pending-status");
  const pendingValues = document.querySelector("#forecast-pending-values");
  const allFixtures = document.querySelector("#forecast-all-fixtures");
  if (!builder || !team || !fixture || outcomes.length === 0 || !addButton || !updateButton || !empty || !pendingSection || !pendingList || !pendingStatus || !pendingValues || !allFixtures) return;

  const options = Array.from(allFixtures.content.querySelectorAll("option"));
  const pending = new Map();

  const renderPending = () => {
    pendingList.replaceChildren();
    pendingValues.replaceChildren();
    pending.forEach(({ option, outcome: result }, fixtureID) => {
      const input = document.createElement("input");
      input.type = "hidden";
      input.name = "p";
      input.value = `${fixtureID}:${result}`;
      pendingValues.append(input);

      const item = document.createElement("li");
      const description = document.createElement("span");
      const resultLabel = document.createElement("strong");
      resultLabel.textContent = forecastOutcomeLabel(option, result);
      description.append(resultLabel, ` · ${option.textContent}`);
      const remove = document.createElement("button");
      remove.type = "button";
      remove.dataset.removeAssumption = fixtureID;
      remove.textContent = "Remove";
      item.append(description, remove);
      pendingList.append(item);
    });
    const hasPending = pending.size > 0;
    pendingSection.hidden = !hasPending;
    updateButton.disabled = !hasPending;
    updateButton.textContent = hasPending ? `Apply scenario (${pending.size})` : "Apply scenario";
    pendingStatus.textContent = hasPending ? `${pending.size} new ${pending.size === 1 ? "assumption" : "assumptions"} ready to apply.` : "";
  };

  const updateFixtures = () => {
    const selectedValue = fixture.value;
    const teamID = team.value;
    const visible = options.filter((option) => {
      return !pending.has(option.value) && (!teamID || option.dataset.homeTeamId === teamID || option.dataset.awayTeamId === teamID);
    });
    visible.forEach((option) => formatForecastFixtureLabel(option, teamID));
    fixture.replaceChildren(...visible);
    if (visible.some((option) => option.value === selectedValue)) fixture.value = selectedValue;
    else if (visible.length > 0) fixture.value = visible[0].value;

    const hasFixtures = visible.length > 0;
    fixture.disabled = !hasFixtures;
    outcomes.forEach((outcome) => { outcome.disabled = !hasFixtures; });
    addButton.disabled = !hasFixtures;
    empty.hidden = hasFixtures;
    updateForecastOutcomeLabels();
  };

  builder.addEventListener("submit", (event) => {
    event.preventDefault();
    const option = fixture.selectedOptions[0];
    const outcome = builder.querySelector('input[name="outcome"]:checked');
    if (!option || !outcome || !["h", "d", "a"].includes(outcome.value)) return;
    pending.set(option.value, { option, outcome: outcome.value });
    renderPending();
    updateFixtures();
  });
  pendingList.addEventListener("click", (event) => {
    const button = event.target.closest("button[data-remove-assumption]");
    if (!button) return;
    pending.delete(button.dataset.removeAssumption);
    renderPending();
    updateFixtures();
  });
  team.addEventListener("change", updateFixtures);
  fixture.addEventListener("change", updateForecastOutcomeLabels);
  renderPending();
  updateFixtures();
}

function setupForecastControls() {
  const controls = document.querySelector("[data-forecast-controls]");
  const form = controls?.querySelector("form[data-forecast-model-form]");
  const model = document.querySelector("#forecast-model");
  const comparison = document.querySelector("#forecast-comparison");
  const status = controls?.querySelector("[data-forecast-control-status]");
  if (!controls || !form || !model || !comparison) return;

  const syncComparison = () => {
    Array.from(comparison.options).forEach((option) => {
      option.disabled = Boolean(option.value) && option.value === model.value;
    });
    if (comparison.value === model.value) comparison.value = "";
  };

  const updateForecast = () => {
    controls.setAttribute("aria-busy", "true");
    if (status) status.textContent = "Updating forecast…";
    form.requestSubmit();
  };

  model.addEventListener("change", () => {
    syncComparison();
    updateForecast();
  });
  comparison.addEventListener("change", updateForecast);
  syncComparison();
}

function setupScenarioCopy() {
  const link = document.querySelector("[data-copy-scenario]");
  const label = link?.querySelector("[data-copy-scenario-label]");
  const status = document.querySelector("[data-scenario-copy-status]");
  if (!link || !label || !status || !navigator.clipboard?.writeText) return;

  link.addEventListener("click", async (event) => {
    event.preventDefault();
    try {
      await navigator.clipboard.writeText(new URL(link.href, window.location.href).href);
      status.textContent = "Scenario link copied to the clipboard.";
      const labelText = label.textContent;
      label.textContent = "Copied";
      window.setTimeout(() => {
        label.textContent = labelText;
      }, 1800);
    } catch {
      status.textContent = "Could not copy the scenario link. Open the link to copy it manually.";
      window.location.assign(link.href);
    }
  });
}

function setupFixtureTeamFilter() {
  const filter = document.querySelector("[data-fixture-team-filter]");
  const fixtures = Array.from(document.querySelectorAll("[data-fixture-home-team]"));
  const sections = Array.from(document.querySelectorAll("[data-fixture-filter-section]"));
  const summary = document.querySelector("[data-fixture-filter-summary]");
  if (!filter || fixtures.length === 0) return;

  const update = () => {
    const teamID = filter.value;
    const visibleFixtures = fixtures.filter((fixture) => !teamID || fixture.dataset.fixtureHomeTeam === teamID || fixture.dataset.fixtureAwayTeam === teamID);
    fixtures.forEach((fixture) => { fixture.hidden = !visibleFixtures.includes(fixture); });
    sections.forEach((section) => {
      section.hidden = Boolean(teamID) && !visibleFixtures.some((fixture) => section.contains(fixture));
    });
    if (!summary) return;
    if (!teamID) {
      summary.textContent = "";
      return;
    }
    const teamName = filter.selectedOptions[0]?.textContent ?? "this team";
    const label = visibleFixtures.length === 1 ? "match" : "matches";
    summary.textContent = `Showing ${visibleFixtures.length} ${label} for ${teamName}.`;
  };

  filter.addEventListener("change", update);
  // Keep a team the browser restored after Back, and show its matches.
  window.addEventListener("pageshow", update);
  update();
}

function setupFixtureViews() {
  const toggle = document.querySelector("[data-fixture-view-toggle]");
  const buttons = Array.from(document.querySelectorAll("[data-fixture-view-button]"));
  const views = Array.from(document.querySelectorAll("[data-fixture-view]"));
  if (!toggle || buttons.length === 0 || views.length === 0) return;

  const results = views.find((view) => view.dataset.fixtureView === "results");
  const upcoming = views.find((view) => view.dataset.fixtureView === "upcoming");
  if (!results || !upcoming) return;

  const now = new Date();
  const isToday = (date) => date.getFullYear() === now.getFullYear() &&
    date.getMonth() === now.getMonth() && date.getDate() === now.getDate();
  const groups = Array.from(upcoming.querySelectorAll("[data-fixture-group-start]"));
  const activeGroups = groups.filter((group) => {
    const kickoffs = Array.from(group.querySelectorAll("[data-local-time]")).map((fixture) => new Date(fixture.dataset.localTime));
    return kickoffs.some((kickoff) => !Number.isNaN(kickoff.getTime()) && (kickoff <= now || isToday(kickoff)));
  });
  activeGroups.forEach((group) => {
    const status = group.querySelector("[data-fixture-group-status]");
    if (status) {
      const hasStarted = Array.from(group.querySelectorAll("[data-local-time]")).some((fixture) => {
        const kickoff = new Date(fixture.dataset.localTime);
        return !Number.isNaN(kickoff.getTime()) && kickoff <= now;
      });
      status.textContent = hasStarted ? "In progress" : "Today";
      status.hidden = false;
    }
    results.prepend(group);
  });

  const show = (selected) => {
    views.forEach((view) => { view.hidden = view.dataset.fixtureView !== selected; });
    buttons.forEach((button) => { button.checked = button.dataset.fixtureViewButton === selected; });
  };

  toggle.addEventListener("change", (event) => show(event.target.value));
  toggle.hidden = false;
  show("results");
  // Keep the view the browser restored after Back, so the list matches the
  // checked button (and the restored scroll position).
  window.addEventListener("pageshow", () => show(toggle.querySelector("input:checked")?.value ?? "results"));
}

// Schedule difficulty: the measure switcher re-plots and re-sorts the rows
// in place. Each row carries "value|delta|label|direction|position|sort" for
// every measure, and the plot carries "baseline label|position".
function setupDifficultyMeasure() {
  const plot = document.querySelector("[data-difficulty]");
  const controls = plot?.querySelector("[data-difficulty-controls]");
  const list = plot?.querySelector("[data-difficulty-rows]");
  if (!controls || !list) return;
  const datasetKey = (prefix, key) => prefix + key[0].toUpperCase() + key.slice(1);

  controls.addEventListener("change", (event) => {
    const key = event.target.value;
    const measure = plot.dataset[datasetKey("measure", key)];
    if (!measure) return;
    const [baselineLabel, baselinePosition] = measure.split("|");
    plot.querySelectorAll("[data-difficulty-note]").forEach((note) => {
      note.classList.toggle("is-inactive", note.dataset.difficultyNote !== key);
    });
    const baseline = plot.querySelector("[data-difficulty-baseline]");
    if (baseline) {
      baseline.textContent = baselineLabel;
      baseline.style.left = `${baselinePosition}%`;
    }

    const rows = Array.from(list.querySelectorAll("[data-difficulty-row]"));
    const values = new Map(rows.map((row) => [row, row.dataset[key]?.split("|")]));
    rows.forEach((row) => {
      const value = values.get(row);
      if (!value) return;
      const [text, delta, label, direction, position] = value;
      row.querySelector("[data-difficulty-value]").textContent = text;
      row.querySelector("[data-difficulty-label]").textContent = `${delta} · ${label}`;
      const dot = row.querySelector(".schedule-dot");
      if (dot) {
        dot.className = `schedule-dot schedule-dot-${direction}`;
        dot.style.left = `${position}%`;
      }
      const marker = row.querySelector(".schedule-baseline");
      if (marker) marker.style.left = `${baselinePosition}%`;
    });
    // Match the server: hardest first on unrounded values, ties and
    // unavailable rows in the original order.
    rows.sort((left, right) => {
      const leftValue = values.get(left), rightValue = values.get(right);
      if (!leftValue !== !rightValue) return leftValue ? -1 : 1;
      const bySort = leftValue ? Number(rightValue[5]) - Number(leftValue[5]) : 0;
      return bySort || Number(left.dataset.order) - Number(right.dataset.order);
    });
    list.append(...rows);

    const url = new URL(window.location.href);
    if (key === "adjusted") url.searchParams.delete("difficulty");
    else url.searchParams.set("difficulty", key);
    window.history.replaceState(null, "", url);
  });
}

localizeTimes();
setupDifficultyMeasure();
setupForecastControls();
setupForecastAssumptionBuilder();
setupScenarioCopy();
setupFixtureTeamFilter();
setupFixtureViews();

function sortStandings(display, mode, stat) {
  const tbody = display.querySelector("[data-standings-table] tbody");
  if (!tbody) return;

  const rows = Array.from(tbody.rows);
  let playoffCutoff;
  if (stat === "xg") {
    const dataKey = mode === "per-game" ? "xgPerGame" : "xgTotal";
    const officialDataKey = mode === "per-game" ? "perGame" : "total";
    const officialCutoffRow = rows.find((row) => row.dataset[`${officialDataKey}PlayoffLine`] === "true");
    playoffCutoff = Number(officialCutoffRow?.querySelector("[data-standings-position]")?.dataset[officialDataKey]);
    rows.sort((left, right) => {
      const leftPoints = Number(left.querySelector("[data-standings-points]").dataset[dataKey]);
      const rightPoints = Number(right.querySelector("[data-standings-points]").dataset[dataKey]);
      const leftValue = Number.isNaN(leftPoints) ? -Infinity : leftPoints;
      const rightValue = Number.isNaN(rightPoints) ? -Infinity : rightPoints;
      if (leftValue !== rightValue) return rightValue - leftValue;
      const byName = left.dataset.teamName.localeCompare(right.dataset.teamName);
      if (byName !== 0) return byName;
      return left.dataset.teamId.localeCompare(right.dataset.teamId);
    });
  } else {
    const dataKey = mode === "per-game" ? "perGame" : "total";
    rows.sort((left, right) => Number(left.querySelector("[data-standings-position]").dataset[dataKey]) - Number(right.querySelector("[data-standings-position]").dataset[dataKey]));
  }
  rows.forEach((row) => tbody.append(row));
  rows.forEach((row, index) => {
    const position = row.querySelector("[data-standings-position]");
    if (stat === "xg") {
      position.textContent = index + 1;
      row.classList.toggle("playoff-line", index + 1 === playoffCutoff);
    } else {
      const dataKey = mode === "per-game" ? "perGame" : "total";
      position.textContent = position.dataset[dataKey];
      row.classList.toggle("playoff-line", row.dataset[`${dataKey}PlayoffLine`] === "true");
    }
  });
}

// Focus the existing seeding matrix locally; scenario and forecast state stay
// in the server forms. CSS restores the full matrix above the mobile breakpoint.
document.querySelectorAll("[data-seeding-focus-control]").forEach((control) => {
  const select = control.querySelector("select");
  const grid = control.parentElement.querySelector(".seeding-grid");
  if (!select || !grid) return;
  const update = () => {
    grid.classList.toggle("seeding-grid-focused", select.value !== "all");
    grid.querySelectorAll("[data-seeding-column]").forEach((cell) => {
      cell.classList.toggle("seeding-column-unfocused", select.value !== "all" && cell.dataset.seedingColumn !== select.value);
    });
  };
  select.addEventListener("change", update);
  control.hidden = false;
  update();
});

// A match normally finishes, and its result reaches the cache, within about
// two and a half hours of kickoff. Past that, an unfinished match means this
// page is a copy the edge kept while the server was down, or the source has
// not published the result yet, so say results may be delayed.
const resultsDueAfterMs = 2.5 * 60 * 60 * 1000;
document.querySelectorAll("[data-results-due]").forEach((notice) => {
  const kickoff = new Date(notice.dataset.resultsDue);
  if (Number.isNaN(kickoff.getTime())) return;
  notice.hidden = Date.now() - kickoff.getTime() < resultsDueAfterMs;
});
