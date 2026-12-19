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
  document.querySelectorAll("[data-season-selector], [data-stage-selector], [data-navigate] select").forEach((select) => {
    const rendered = Array.from(select.options).find((option) => option.defaultSelected);
    if (rendered) select.value = rendered.value;
  });
  document.querySelectorAll("[data-navigate] input[type=radio]").forEach((input) => { input.checked = input.defaultChecked; });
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

});

// The Stats and Values controls are disabled until this script can apply them.
document.querySelectorAll("[data-standings-control]").forEach((control) => { control.disabled = false; });

// Both outlook views use the same rendered forecast. Keep the table's expanded
// distributions in the DOM when switching, without changing scenario or URL
// state. The scenario client keeps the chosen view when it swaps in a new
// scenario.
function setupForecastViews() {
  document.querySelectorAll("[data-forecast-view-control]").forEach((control) => {
    const section = control.closest(".forecast-results");
    const panels = section?.querySelectorAll("[data-forecast-view-panel]");
    if (!panels?.length) return;
    const showView = () => {
      const view = control.querySelector("input:checked")?.value ?? "table";
      panels.forEach((panel) => { panel.hidden = panel.dataset.forecastViewPanel !== view; });
    };
    control.addEventListener("change", showView);
    control.disabled = false;
    showView();
  });
}

// Only show a scroll hint when its table actually needs one, at any width.
function setupPlayoffScroll() {
  document.querySelectorAll("[data-playoff-table-scroll]").forEach((scrollport) => {
    const hint = scrollport.previousElementSibling;
    const update = () => { hint.hidden = !scrollport.clientWidth || scrollport.scrollWidth <= scrollport.clientWidth + 1; };
    const observer = new ResizeObserver(update);
    observer.observe(scrollport);
    observer.observe(scrollport.querySelector("table"));
    update();
  });
}

// Choose the match and winner separately. The selection carries both
// participants, so a stale scenario still fails its checks. Applying it adds
// the winner to the scenario through the scenario endpoint.
function setupPlayoffScenario() {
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
    form.addEventListener("submit", (event) => {
      event.preventDefault();
      const selection = winner.value;
      if (!selection) return;
      const slot = selection.split(":")[0];
      const state = scenarioState();
      const values = state.getAll("p").filter((value) => value.split(":")[0] !== slot);
      state.delete("p");
      [...values, selection].forEach((value) => state.append("p", value));
      applyScenario(canonicalScenario(state));
    });
  });
}

// Both bracket views use their rendered feeder IDs. Measurements make room
// for wrapped names, longer candidate lists, and results that shorten a list.
// The public bracket keeps its round-by-round reading order on phones.
function setupBrackets() {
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
}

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

// A row under a date heading passes that date as headingDate (YYYY-MM-DD) and
// gets the time alone, unless the visitor's clock puts kickoff on another day.
function formatLocalTime(utc, headingDate) {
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
  const localDate = [date.getFullYear(), date.getMonth() + 1, date.getDate()]
    .map((part) => String(part).padStart(2, "0")).join("-");
  return localDate === headingDate ? timePart : `${datePart} at ${timePart}`;
}

function localizeTimes() {
  document.querySelectorAll("[data-local-time]").forEach((element) => {
    if (element.tagName === "OPTION") return;
    const localTime = formatLocalTime(element.dataset.localTime, element.dataset.headingDate);
    if (!localTime) return;
    element.textContent = localTime;
  });
  document.querySelectorAll("[data-local-date]").forEach((element) => {
    const date = new Date(element.dataset.localDate);
    if (Number.isNaN(date.getTime())) return;
    // The end of a range repeats the month only when it differs from the start.
    const from = element.dataset.localDateFrom ? new Date(element.dataset.localDateFrom) : null;
    const sameMonth = from && from.getMonth() === date.getMonth();
    element.textContent = new Intl.DateTimeFormat(undefined, sameMonth ? { day: "numeric" } : { month: "short", day: "numeric" }).format(date);
  });
}

function updateForecastOutcomeLabels() {
  const fixture = document.querySelector("#forecast-fixture");
  const selected = fixture?.selectedOptions[0];
  if (!selected) return;
  const sides = [
    ["h", selected.dataset.homeTeam, selected.dataset.homeCode],
    ["a", selected.dataset.awayTeam, selected.dataset.awayCode],
  ];
  sides.forEach(([outcome, name, code]) => {
    const label = document.querySelector(`[data-forecast-outcome="${outcome}"]`);
    if (!label) return;
    label.querySelector(".team-full").textContent = name;
    label.querySelector(".team-code").textContent = code;
  });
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
  const allFixtures = document.querySelector("#forecast-all-fixtures");
  if (!builder || !team || !fixture || outcomes.length === 0 || !addButton || !updateButton || !empty || !pendingSection || !pendingList || !pendingStatus || !allFixtures) return;

  const options = Array.from(allFixtures.content.querySelectorAll("option"));
  const pending = new Map();

  const renderPending = () => {
    pendingList.replaceChildren();
    pending.forEach(({ option, outcome: result }, fixtureID) => {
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
  // Applying adds the new results to the scenario's.
  updateButton.addEventListener("click", () => {
    const state = scenarioState();
    pending.forEach(({ outcome: result }, fixtureID) => state.append("p", `${fixtureID}:${result}`));
    applyScenario(canonicalScenario(state));
  });
  team.addEventListener("change", updateFixtures);
  fixture.addEventListener("change", updateForecastOutcomeLabels);
  renderPending();
  updateFixtures();
}

// The model is in the page's path, so changing it opens that model's page,
// keeping the scenario after #. The comparison is part of the scenario.
function setupForecastControls() {
  const controls = document.querySelector("[data-forecast-controls]");
  const model = document.querySelector("#forecast-model");
  const comparison = document.querySelector("#forecast-comparison");
  const status = controls?.querySelector("[data-forecast-control-status]");
  if (!controls || !model || !comparison) return;

  const syncComparison = () => {
    Array.from(comparison.options).forEach((option) => {
      option.disabled = Boolean(option.value) && option.value === model.value;
    });
    if (comparison.value === model.value) comparison.value = "";
  };

  model.addEventListener("change", () => {
    syncComparison();
    const state = scenarioState();
    if (state.get("c") === model.value) state.delete("c");
    const query = canonicalScenario(state);
    controls.setAttribute("aria-busy", "true");
    if (status) status.textContent = "Updating forecast…";
    window.location.assign(model.selectedOptions[0].dataset.path + (query ? `#${query}` : ""));
  });
  comparison.addEventListener("change", () => {
    const state = scenarioState();
    if (comparison.value) state.set("c", comparison.value);
    else state.delete("c");
    applyScenario(canonicalScenario(state));
  });
  syncComparison();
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

    window.history.replaceState(null, "", key === "adjusted" ? window.location.pathname : `#difficulty=${key}`);
  });
  const shown = new URLSearchParams(window.location.hash.slice(1)).get("difficulty");
  const input = shown && controls.querySelector(`input[value="${CSS.escape(shown)}"]`);
  if (input && !input.checked) {
    input.checked = true;
    input.dispatchEvent(new Event("change", { bubbles: true }));
  }
}

// The Championship match page carries its body for each venue choice and
// shows the one #venue= names, the actual venue by default.
function setupVenueControl() {
  const control = document.querySelector("[data-venue-control]");
  if (!control) return;
  const actual = control.querySelector("input[data-actual]")?.value;
  const show = (venue) => {
    document.querySelectorAll("[data-venue-variant]").forEach((variant) => { variant.hidden = variant.dataset.venueVariant !== venue; });
  };
  control.addEventListener("change", (event) => {
    const venue = event.target.value;
    show(venue);
    window.history.replaceState(null, "", venue === actual ? window.location.pathname : `#venue=${venue}`);
  });
  const chosen = new URLSearchParams(window.location.hash.slice(1)).get("venue");
  const input = chosen && control.querySelector(`input[value="${CSS.escape(chosen)}"]`);
  if (input) {
    input.checked = true;
    show(chosen);
  }
}

// initPage sets up the controls in a page's content. The scenario client runs
// it again after swapping in a scenario's root.
function initPage() {
  localizeTimes();
  setupForecastViews();
  setupPlayoffScroll();
  setupPlayoffScenario();
  setupBrackets();
  setupForecastControls();
  setupForecastAssumptionBuilder();
}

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

// A control that chooses between pages ([data-navigate]) opens the chosen
// option's data-path, carrying the scenario values named in
// data-navigate-keep from the current address.
document.addEventListener("change", (event) => {
  const container = event.target.closest?.("[data-navigate]");
  if (!container) return;
  const path = event.target.tagName === "SELECT" ? event.target.selectedOptions[0]?.dataset.path : event.target.dataset.path;
  if (!path) return;
  const kept = new URLSearchParams();
  const keep = (container.dataset.navigateKeep ?? "").split(" ").filter(Boolean);
  scenarioState().forEach((value, key) => { if (keep.includes(key)) kept.append(key, value); });
  const query = canonicalScenario(kept);
  window.location.assign(path + (query ? `#${query}` : ""));
});

// Scenario client. Forecast Lab and clinching team pages come from a fixed
// list of paths; the scenario (a comparison, fixed results or assumed results)
// travels after # in the endpoint's own query spelling. Forecast Lab's
// regular-season and playoff pages and clinching team pages calculate the
// scenario in this browser (scenario-worker.js), and ask the scenario endpoint
// (the page's path under api/) if that isn't enabled or fails. Either way the
// page swaps its [data-scenario-root] for the answer. It shows its baseline
// until then, and keeps it, saying why, when the endpoint is busy or the
// scenario is out of date.

function scenarioRoot() {
  return document.querySelector("[data-scenario-root][data-scenario-api]");
}

// scenarioState is the current scenario: the address's fragment when it
// holds one, otherwise the root's rendered state.
function scenarioState() {
  const fragment = window.location.hash.slice(1);
  if (fragment.includes("=")) return new URLSearchParams(fragment);
  return new URLSearchParams(scenarioRoot()?.dataset.scenarioState ?? "");
}

// canonicalScenario writes the one spelling the endpoint accepts: keys in
// order, fixed results sorted by match (or bracket slot), Go's escaping.
function canonicalScenario(params) {
  const encode = (value) => encodeURIComponent(value).replace(/[!'()*]/g, (c) => `%${c.charCodeAt(0).toString(16).toUpperCase()}`).replace(/%20/g, "+");
  const keys = [...new Set(params.keys())].sort();
  const parts = [];
  keys.forEach((key) => {
    let values = params.getAll(key).filter((value) => value !== "");
    if (key === "p") {
      const byID = new Map(values.map((value) => [value.split(":")[0], value]));
      values = [...byID.keys()].sort().map((id) => byID.get(id));
    }
    values.forEach((value) => parts.push(`${encode(key)}=${encode(value)}`));
  });
  return parts.join("&");
}

let scenarioBaseline = null;
let scenarioRequest = 0;
const scenarioAnswers = new Map();

// scenarioStatus shows message in the status box. clear offers "assumptions"
// (drop fixed results, keep the comparison) or "scenario" (back to the plain
// page, which needs no request).
function scenarioStatus(message, { retry = false, clear = null } = {}) {
  const status = document.querySelector("[data-scenario-status]");
  if (!status) return;
  status.hidden = !message;
  status.querySelector("[data-scenario-message]").textContent = message ?? "";
  status.querySelector("[data-scenario-retry]").hidden = !retry;
  const button = status.querySelector("[data-scenario-clear]");
  button.hidden = !clear;
  if (clear) {
    button.dataset.scenarioClear = clear;
    button.textContent = clear === "assumptions" ? "Clear assumptions" : "Clear scenario";
  }
}

function scenarioURL(attribute) {
  const root = scenarioRoot();
  return new URL(root.dataset[attribute], window.location.href);
}

function onScenarioBase() {
  return scenarioURL("scenarioBase").pathname === window.location.pathname;
}

// applyScenario makes query (canonical; empty for none) the page's scenario,
// adding a history entry. A page other than the scenario's own base page
// opens that page with the scenario instead.
function applyScenario(query) {
  if (!scenarioRoot()) return;
  const base = scenarioURL("scenarioBase");
  if (!onScenarioBase() || (!query && !scenarioBaseline)) {
    window.location.assign(base.pathname + (query ? `#${query}` : ""));
    return;
  }
  window.history.pushState(null, "", query ? `#${query}` : window.location.pathname);
  showScenario(query);
}

// The worker that calculates scenarios, and the requests it hasn't answered.
const scenarioWorker = { worker: null, next: 0, waiting: new Map() };

function scenarioWorkerFailed(error) {
  scenarioWorker.worker?.terminate();
  scenarioWorker.worker = null;
  scenarioWorker.waiting.forEach(({ reject }) => reject(error));
  scenarioWorker.waiting.clear();
}

// askScenarioWorker starts the worker if needed. It resolves to the worker's
// answer, or to nothing without a scenario, which only readies the worker.
async function askScenarioWorker(scenario) {
  if (!scenarioWorker.worker) {
    const worker = new Worker(scenarioURL("scenarioWorker"));
    worker.addEventListener("message", ({ data }) => {
      const request = scenarioWorker.waiting.get(data.id);
      scenarioWorker.waiting.delete(data.id);
      if (data.error) request?.reject(new Error(data.error));
      else request?.resolve(data);
    });
    worker.addEventListener("error", (event) => scenarioWorkerFailed(new Error(event.message)));
    scenarioWorker.worker = worker;
  }
  const message = { id: ++scenarioWorker.next, engine: scenarioURL("scenarioEngine").href, data: scenarioURL("scenarioData").href, scenario };
  return new Promise((resolve, reject) => {
    if (scenario) scenarioWorker.waiting.set(message.id, { resolve, reject });
    else resolve();
    scenarioWorker.worker.postMessage(message);
  });
}

// calculateScenario answers as the scenario endpoint does, with a status and
// the root's HTML or a message. It answers null when this page, or this
// browser, can't calculate scenarios.
async function calculateScenario(query) {
  const root = scenarioRoot();
  if (!root.dataset.scenarioWorker) return null;
  const params = new URLSearchParams(query);
  try {
    const { html, refused } = await askScenarioWorker({
      kind: root.dataset.scenarioKind,
      model: root.dataset.scenarioModel,
      comparison: params.get("c") ?? "",
      team: root.dataset.scenarioTeam,
      assumed: params.getAll("p"),
    });
    if (refused) return { status: 409, text: refused };
    const replacement = root.cloneNode(false);
    ["aria-busy", "class"].forEach((name) => replacement.removeAttribute(name)); // while loading
    replacement.dataset.scenarioState = query;
    replacement.innerHTML = html;
    return { status: 200, text: replacement.outerHTML };
  } catch (error) {
    console.warn("Couldn't calculate the scenario in this browser; asking the server instead.", error);
    return null;
  }
}

// requestScenario asks the scenario endpoint, unless a newer scenario replaces
// this one while it waits for a Turnstile token.
async function requestScenario(query, request) {
  const headers = {};
  const siteKey = scenarioSiteKey();
  if (siteKey) headers["X-Turnstile-Token"] = await turnstileToken(siteKey);
  if (request !== scenarioRequest) return null;
  const response = await fetch(`${scenarioURL("scenarioApi").href}?${query}`, { headers, credentials: "same-origin" });
  return { status: response.status, text: await response.text() };
}

// showScenario shows query's scenario without changing history.
async function showScenario(query) {
  const request = ++scenarioRequest;
  if (!query) {
    if (scenarioBaseline) replaceScenarioRoot(scenarioBaseline.cloneNode(true));
    scenarioStatus(null);
    return;
  }
  const root = scenarioRoot();
  root.setAttribute("aria-busy", "true");
  root.classList.add("scenario-loading");
  scenarioStatus("Loading scenario…");
  let answer, unverified = false;
  try {
    let html = scenarioAnswers.get(query);
    if (html === undefined) {
      answer = await calculateScenario(query);
      if (request !== scenarioRequest) return;
      answer ??= await requestScenario(query, request);
      if (request !== scenarioRequest) return;
      if (answer.status === 200) {
        html = answer.text;
        scenarioAnswers.set(query, html);
      }
    }
    if (request !== scenarioRequest) return;
    if (html !== undefined) {
      const template = document.createElement("template");
      template.innerHTML = html;
      const replacement = template.content.querySelector("[data-scenario-root]");
      if (replacement) {
        replaceScenarioRoot(replacement);
        scenarioStatus(null);
        return;
      }
    }
  } catch (error) {
    if (request !== scenarioRequest) return;
    unverified = error instanceof TurnstileError;
  }
  const current = scenarioRoot();
  current.removeAttribute("aria-busy");
  current.classList.remove("scenario-loading");
  // A scenario the server refused for its own content keeps its comparison
  // when it has assumptions to drop. Otherwise (busy, unverified, or nothing
  // but a comparison) clearing returns to the plain page, which needs no
  // request and so can't fail the same way again.
  if (unverified || answer?.status === 403) {
    scenarioStatus("Couldn't verify this browser. Try again, or reload the page if that doesn't work.", { retry: true, clear: "scenario" });
  } else if (answer?.status === 409 || answer?.status === 400) {
    const assumptions = [...new URLSearchParams(query).keys()].some((key) => key !== "c");
    scenarioStatus(`${answer.text.trim()} Showing the page without your scenario.`, { clear: assumptions ? "assumptions" : "scenario" });
  } else {
    scenarioStatus("Scenarios are busy right now. Showing the page without your scenario; try again in a moment.", { retry: true, clear: "scenario" });
  }
}

// replaceScenarioRoot swaps in a new root, keeping the chosen outlook view
// and open settings, and sets up its controls.
function replaceScenarioRoot(replacement) {
  const current = scenarioRoot();
  const view = current.querySelector("[data-forecast-view-control] input:checked")?.value;
  const open = Array.from(current.querySelectorAll("details[data-keep-open]"), (details) => details.open);
  current.replaceWith(replacement);
  if (view) {
    const input = replacement.querySelector(`[data-forecast-view-control] input[value="${CSS.escape(view)}"]`);
    if (input) input.checked = true;
  }
  replacement.querySelectorAll("details[data-keep-open]").forEach((details, index) => { if (open[index]) details.open = true; });
  initPage();
}

// The scenario endpoint's Cloudflare Turnstile check, on when the root names
// a site key. The widget is Managed and interaction-only: most visitors see
// nothing, and a visitor Cloudflare is unsure about gets a checkbox inside
// the scenario status box. The check starts on the visitor's first use of the
// scenario controls, so visitors who never try a scenario don't load
// Cloudflare's script. Tokens are single use, so each uncached scenario
// request takes a new one.
class TurnstileError extends Error {}

// turnstileWaitMs bounds how long a scenario request waits for a token while
// Cloudflare isn't asking the visitor anything. An interactive challenge has
// its own timeout (timeout-callback).
const turnstileWaitMs = 30000;

// scenarioSiteKey is the Turnstile site key, once any scenario root has shown
// one. A root swapped in from an answer the edge cached before the check was
// on has none, and must not turn the check off for the rest of the visit.
let turnstileSiteKey = "";
function scenarioSiteKey() {
  const key = scenarioRoot()?.dataset.turnstileSitekey;
  if (key) turnstileSiteKey = key;
  return turnstileSiteKey;
}

const turnstile = {
  loaded: null, // resolves once the widget is rendered
  id: null,
  token: null, // an unused token, from the first check or an automatic refresh
  running: false, // a check is under way
  spent: false, // the widget holds a used or failed token, and needs a reset
  interactive: false, // Cloudflare is showing the checkbox
  waiter: null, // the scenario request waiting for a token
};

function turnstileWidget(siteKey) {
  if (!turnstile.loaded) {
    turnstile.loaded = new Promise((resolve, reject) => {
      const script = document.createElement("script");
      script.src = "https://challenges.cloudflare.com/turnstile/v0/api.js?render=explicit";
      script.async = true;
      script.onload = () => {
        try {
          turnstile.id = window.turnstile.render(document.querySelector("[data-scenario-challenge]"), {
            sitekey: siteKey,
            execution: "execute",
            appearance: "interaction-only",
            "refresh-expired": "auto",
            retry: "never",
            callback: turnstilePassed,
            "error-callback": () => { turnstileFailed(); return true; },
            "timeout-callback": turnstileFailed,
            "expired-callback": () => { turnstile.token = null; },
            "before-interactive-callback": () => {
              turnstile.interactive = true;
              if (turnstile.waiter) turnstilePrompt();
            },
            "after-interactive-callback": () => {
              turnstile.interactive = false;
              if (turnstile.waiter) {
                scenarioStatus("Loading scenario…");
                turnstileWait();
              }
            },
          });
          resolve();
        } catch (error) {
          turnstile.loaded = null;
          reject(new TurnstileError(String(error)));
        }
      };
      script.onerror = () => {
        script.remove();
        turnstile.loaded = null;
        reject(new TurnstileError("Turnstile's script didn't load"));
      };
      document.head.append(script);
    });
  }
  return turnstile.loaded;
}

function turnstileRun() {
  if (turnstile.running) return;
  turnstile.running = true;
  turnstile.token = null;
  if (turnstile.spent) window.turnstile.reset(turnstile.id);
  turnstile.spent = false;
  window.turnstile.execute(turnstile.id);
}

// A token arrived: from a check, or from Cloudflare refreshing an unused
// token that expired.
function turnstilePassed(token) {
  turnstile.running = false;
  turnstile.interactive = false;
  turnstile.spent = true;
  const waiter = turnstile.waiter;
  if (waiter) {
    turnstileSettle();
    waiter.resolve(token);
  } else {
    turnstile.token = token;
  }
}

function turnstileFailed() {
  turnstile.running = false;
  turnstile.interactive = false;
  turnstile.spent = true;
  turnstile.token = null;
  const waiter = turnstile.waiter;
  if (waiter) {
    turnstileSettle();
    waiter.reject(new TurnstileError("Turnstile check failed"));
  }
}

function turnstileSettle() {
  clearTimeout(turnstile.waiter?.timer);
  turnstile.waiter = null;
}

// turnstilePrompt asks the visitor to tick Cloudflare's checkbox, which
// appears below the message. The wait for a token pauses meanwhile.
function turnstilePrompt() {
  clearTimeout(turnstile.waiter?.timer);
  scenarioStatus("Confirm you're human to load this scenario.");
}

function turnstileWait() {
  const waiter = turnstile.waiter;
  clearTimeout(waiter.timer);
  waiter.timer = setTimeout(() => {
    if (turnstile.waiter !== waiter) return;
    // The next request starts over with a reset widget.
    turnstile.running = false;
    turnstile.spent = true;
    turnstileSettle();
    waiter.reject(new TurnstileError("Turnstile check timed out"));
  }, turnstileWaitMs);
}

// warmTurnstile starts the check before the first scenario request, so its
// token is usually ready by the time the visitor applies a scenario.
function warmTurnstile() {
  const siteKey = scenarioSiteKey();
  if (!siteKey) return;
  turnstileWidget(siteKey).then(() => {
    if (!turnstile.token && !turnstile.running) turnstileRun();
  }, () => {});
}

// turnstileToken resolves to a new token for one scenario request, or
// rejects with a TurnstileError when the check fails or times out. A newer
// request takes over the wait from an older one.
async function turnstileToken(siteKey) {
  await turnstileWidget(siteKey);
  if (turnstile.token) {
    const token = turnstile.token;
    turnstile.token = null;
    return token;
  }
  const previous = turnstile.waiter;
  if (previous) {
    turnstileSettle();
    previous.reject(new TurnstileError("superseded"));
  }
  return new Promise((resolve, reject) => {
    turnstile.waiter = { resolve, reject, timer: null };
    if (turnstile.interactive) turnstilePrompt();
    else turnstileWait();
    turnstileRun();
  });
}

function setupScenarios() {
  const root = scenarioRoot();
  if (!root) return;
  if (root.dataset.scenarioWorker || scenarioSiteKey()) {
    // The first use of a scenario control readies the browser's worker, or
    // starts the Turnstile check on a page that asks the endpoint:
    // opening or using a section marked data-scenario-controls (Forecast
    // settings, the scenario builder, the playoff scenario form, clinching's
    // assumed results) or a button that applies a scenario. View switches,
    // season pickers and explainers don't.
    const start = (event) => {
      if (!event.target.closest?.("[data-scenario-root] :is([data-scenario-controls] :is(button, input, select, textarea, summary), button[data-scenario-state])")) return;
      ["pointerdown", "keydown", "focusin"].forEach((type) => document.removeEventListener(type, start, true));
      if (root.dataset.scenarioWorker) askScenarioWorker().catch(() => {});
      else warmTurnstile();
    };
    ["pointerdown", "keydown", "focusin"].forEach((type) => document.addEventListener(type, start, true));
  }
  document.addEventListener("click", (event) => {
    const button = event.target.closest?.("[data-scenario-state]");
    if (button && button.tagName === "BUTTON") {
      applyScenario(button.dataset.scenarioState);
      return;
    }
    if (event.target.closest?.("[data-scenario-retry]")) {
      scenarioAnswers.clear();
      showScenario(canonicalScenario(scenarioState()));
      return;
    }
    const clear = event.target.closest?.("[data-scenario-clear]");
    if (clear?.dataset.scenarioClear === "scenario") {
      applyScenario("");
      return;
    }
    if (clear) {
      // Clearing assumptions keeps a model comparison.
      const kept = new URLSearchParams();
      const comparison = scenarioState().get("c");
      if (comparison && document.querySelector(`#forecast-comparison option[value="${CSS.escape(comparison)}"]`)) kept.set("c", comparison);
      applyScenario(canonicalScenario(kept));
    }
  });
  const fragment = window.location.hash.slice(1);
  const state = fragment.includes("=") ? canonicalScenario(new URLSearchParams(fragment)) : "";
  if (!onScenarioBase()) {
    // A deeper page has no scenario of its own; open its base page with it.
    if (state) window.location.replace(scenarioURL("scenarioBase").pathname + `#${state}`);
    return;
  }
  if (state) {
    if (state !== fragment) window.history.replaceState(null, "", `#${state}`);
    showScenario(state);
  }
  // Back, Forward, and opening a scenario link while on its page.
  window.addEventListener("popstate", () => {
    const hash = window.location.hash.slice(1);
    const query = hash.includes("=") ? canonicalScenario(new URLSearchParams(hash)) : "";
    if (query && query !== hash) window.history.replaceState(null, "", `#${query}`);
    showScenario(query);
  });
}

// Capture the clean server-rendered scenario root before initPage() mutates
// controls (such as playoff match <optgroup>s and bracket wrappers).
function captureScenarioBaseline() {
  const root = scenarioRoot();
  if (root && onScenarioBase()) scenarioBaseline = root.cloneNode(true);
}

// Set up the page last, once every declaration above has run.
captureScenarioBaseline();
initPage();
setupDifficultyMeasure();
setupVenueControl();
setupFixtureTeamFilter();
setupFixtureViews();
setupScenarios();
