import { expect, type Locator, type Page } from "@playwright/test";

/** A phone's width, where the bracket page stacks its rounds. */
function isNarrow(page: Page): boolean {
  return page.viewportSize()!.width <= 700;
}

function expectNear(actual: number, expected: number, tolerance: number, what: string): void {
  expect.soft(Math.abs(actual - expected), what).toBeLessThanOrEqual(tolerance);
}

/**
 * Checks where a bracket's matches are, and that lines connect each one to those that its
 * teams come from. It checks the layout, and not sizes, which depend on what's in them.
 * `matchesInRound` is how many matches each round has.
 */
export async function expectBracketLayout(
  page: Page,
  kind: "bracket" | "forecast",
  matchesInRound: number[],
): Promise<void> {
  const bracket = page.locator(kind === "bracket" ? ".bracket" : ".playoff-forecast-bracket");
  const stacked = isNarrow(page) && kind === "bracket";
  if (stacked) await expect(bracket).not.toHaveClass(/bracket-is-laid-out/);
  else await expect(bracket).toHaveClass(/bracket-is-laid-out/);

  const { rounds, lines } = await bracket.evaluate((root) => {
    const box = (element: Element) => {
      const { left, right, top, bottom, height } = element.getBoundingClientRect();
      return { left, right, top, bottom, middle: top + height / 2 };
    };
    return {
      rounds: [...root.querySelectorAll("[data-bracket-round]")].map((round) => ({
        heading: box(round.querySelector("h2")!).top,
        matches: [...round.querySelectorAll<HTMLElement>("[data-bracket-node]")].map((match) => ({
          id: match.dataset.bracketNode!,
          ...box(match),
          sources: [...match.querySelectorAll<HTMLElement>("[data-bracket-source]")].map(
            (source) => ({ id: source.dataset.bracketSource!, middle: box(source).middle }),
          ),
        })),
      })),
      lines: [...root.querySelectorAll<SVGPathElement>(".bracket-connectors path")].map((path) => {
        const at = (length: number) => {
          const { x, y } = path.getPointAtLength(length).matrixTransform(path.getScreenCTM()!);
          return { x, y };
        };
        const { bracketFrom: from, bracketTo: to } = path.dataset;
        return { from: from!, to: to!, start: at(0), end: at(path.getTotalLength()) };
      }),
    };
  });

  expect(rounds.map(({ matches }) => matches.length)).toEqual(matchesInRound);
  for (const { matches } of rounds) {
    const inOrder = matches.toSorted((a, b) => a.middle - b.middle);
    for (const [index, match] of inOrder.entries()) {
      const above = inOrder[index - 1];
      if (!above) continue;
      const gap = match.top - above.bottom;
      expect.soft(gap, `gap above ${match.id}`).toBeGreaterThanOrEqual(15);
    }
  }
  if (stacked) return;

  for (const { heading } of rounds) expectNear(heading, rounds[0]!.heading, 1, "round heading");
  const matches = new Map(
    rounds.flatMap((round) => round.matches).map((match) => [match.id, match]),
  );
  const connections: string[] = [];
  for (const { id, middle, sources: all } of matches.values()) {
    // The forecast's bracket doesn't have the quarterfinals that its first teams come from.
    const sources = all.filter((source) => matches.has(source.id));
    if (sources.length === 0) continue;
    connections.push(...sources.map((source) => `${source.id} to ${id}`));
    const middles = sources.map((source) => matches.get(source.id)!.middle);
    const average = middles.reduce((sum, each) => sum + each, 0) / middles.length;
    expectNear(middle, average, 2, `${id} is midway between its teams' matches`);
  }
  // Every match but the last leads to another.
  expect(connections).toHaveLength(matches.size - 1);
  expect(lines.map(({ from, to }) => `${from} to ${to}`).toSorted()).toEqual(
    connections.toSorted(),
  );
  for (const { from, to, start, end } of lines) {
    const source = matches.get(from)!;
    const target = matches.get(to)!;
    const entry = target.sources.find(({ id }) => id === from)!;
    expectNear(start.x, source.right, 2, `the line leaves ${from}'s edge`);
    expectNear(start.y, source.middle, 2, `the line leaves ${from}'s middle`);
    expectNear(end.x, target.left, 2, `the line reaches ${to}'s edge`);
    expectNear(end.y, entry.middle, 2, `the line reaches the team in ${to}`);
  }
}

/** Checks that each team's numbers on the bracket's cards are level with it, under their headings. */
export async function expectCardColumns(page: Page): Promise<void> {
  const cards = await page.locator(".bracket .bracket-match").evaluateAll((matches) => {
    const box = (element: Element) => {
      const { left, right, top, bottom, height } = element.getBoundingClientRect();
      return { left, right, top, bottom, middle: top + height / 2 };
    };
    return matches.map((match) => ({
      headings: [...match.querySelectorAll(".bracket-match-header > span")].map(box),
      rows: [...match.querySelectorAll(".bracket-team-row")].map((row) => ({
        ...box(row),
        team: box(row.querySelector(".bracket-team-identity")!),
        // A line under the team's name moves it off the row's middle.
        captioned: row.querySelector(".bracket-feeder-label") !== null,
        stats: [...row.querySelectorAll(":scope > [role=cell]")].map(box),
      })),
    }));
  });
  expect(cards).toHaveLength(7);
  for (const [index, { headings, rows }] of cards.entries()) {
    const card = `card ${index + 1}`;
    expect(rows, card).toHaveLength(2);
    if (rows.every(({ stats }) => stats.length === 0)) {
      expect.soft(headings, `${card} has no numbers, so no headings`).toHaveLength(0);
    }
    for (const { team, top, bottom, captioned, stats } of rows) {
      expect.soft(team.top, `${card}: team's top`).toBeGreaterThanOrEqual(top - 1);
      expect.soft(team.bottom, `${card}: team's bottom`).toBeLessThanOrEqual(bottom + 1);
      for (const [column, stat] of stats.entries()) {
        // The first heading is the team's.
        expectNear(stat.right, headings[column + 1]!.right, 1, `${card}: number and heading`);
        expect.soft(team.right, `${card}: team's end`).toBeLessThanOrEqual(stat.left + 1);
        if (!captioned) expectNear(stat.middle, team.middle, 1, `${card}: number and team`);
      }
    }
  }
}

/** Checks the page's match outlooks: how many there are, and that their labels fit. */
export async function expectOutlooks(page: Page, count: number): Promise<void> {
  const outlooks = await page.locator(".fixture-outlook-playoff").evaluateAll((all) =>
    all.map((outlook) => {
      const { left, right } = outlook.getBoundingClientRect();
      return {
        left,
        right,
        segments: outlook.querySelectorAll(".fixture-outcome-segment").length,
        labels: [...outlook.querySelectorAll(".fixture-outcome-labels > span")].map((label) => ({
          left: label.getBoundingClientRect().left,
          right: label.getBoundingClientRect().right,
          overflow: label.scrollWidth - label.clientWidth,
        })),
      };
    }),
  );
  expect(outlooks).toHaveLength(count);
  for (const { left, right, segments, labels } of outlooks) {
    expect.soft(segments, "outlook's segments").toBe(3);
    expect(labels).toHaveLength(3);
    for (const [index, label] of labels.entries()) {
      expect.soft(label.overflow, "label's overflow").toBeLessThanOrEqual(1);
      expect.soft(label.left, "label's start").toBeGreaterThanOrEqual(left - 1);
      expect.soft(label.right, "label's end").toBeLessThanOrEqual(right + 1);
      const next = labels[index + 1];
      if (next) expect.soft(label.right, "label's end").toBeLessThanOrEqual(next.left + 1);
    }
  }
}

/** Checks a playoff match in Matches: its teams side by side, and its outlook under them. */
export async function expectUpcomingMatchLayout(page: Page, match: Locator): Promise<void> {
  const { teams, result, outlook, details } = await match.evaluate((item) => {
    const box = (element: Element) => {
      const { left, right, top, bottom, height } = element.getBoundingClientRect();
      return { left, right, top, bottom, middle: top + height / 2 };
    };
    return {
      teams: [...item.querySelectorAll(":scope > .fixture-match-team")].map((team) => ({
        ...box(team),
        name: box(team.querySelector(".fixture-team-identity")!),
        advance: box(team.querySelector(".fixture-team-advance")!),
      })),
      result: box(item.querySelector(".fixture-result")!),
      outlook: box(item.querySelector(".fixture-outlook")!),
      details: box(item.querySelector(".scheduled")!),
    };
  });
  await expect(match.locator(".bracket-match")).toHaveCount(0);
  expect(teams).toHaveLength(2);
  const [home, away] = teams as [(typeof teams)[number], (typeof teams)[number]];
  expect.soft(home.right, "home team's end").toBeLessThanOrEqual(result.left + 1);
  expect.soft(result.right, "result's end").toBeLessThanOrEqual(away.left + 1);
  expectNear(home.middle, away.middle, 1, "the teams are level");
  for (const { name, advance } of teams) {
    expect.soft(advance.top, "Advance is under the team").toBeGreaterThanOrEqual(name.bottom - 1);
  }
  const bottom = Math.max(home.bottom, away.bottom) - 1;
  expect.soft(outlook.top, "the outlook is under the teams").toBeGreaterThanOrEqual(bottom);
  if (isNarrow(page)) {
    expect.soft(details.top, "the details are under the teams").toBeGreaterThanOrEqual(bottom);
  }
}

/** Checks that the forecast's table shows whole teams and numbers, and the first number at once. */
export async function expectForecastTableReadable(page: Page): Promise<void> {
  const { end, champion, cells, teams } = await page
    .locator(".playoffs-forecast-table")
    .evaluate((table) => {
      const box = (element: Element) => {
        const { right, top, width, height } = element.getBoundingClientRect();
        return { right, width, middle: top + height / 2 };
      };
      return {
        end: box(table.closest(".table-scroll")!).right,
        champion: box(table.querySelector("tbody td")!).right,
        cells: [...table.querySelectorAll("th, td")].map((cell) => ({
          text: cell.textContent.trim(),
          overflow: cell.scrollWidth - cell.clientWidth,
        })),
        teams: [...table.querySelectorAll(".playoff-team-identity")].map((team) => ({
          cell: box(team.closest("th")!),
          seed: box(team.querySelector(".bracket-seed")!),
          name: box(team.querySelector(".team-name")!),
          full: box(team.querySelector(".playoff-team-full")!).width,
          code: box(team.querySelector(".playoff-team-mobile")!).width,
        })),
      };
    });
  expect.soft(champion, "Champion's end, without scrolling").toBeLessThanOrEqual(end + 1);
  for (const { text, overflow } of cells) {
    expect.soft(overflow, `"${text}" overflows its cell`).toBeLessThanOrEqual(1);
  }
  expect(teams).toHaveLength(8);
  for (const { cell, seed, name, full, code } of teams) {
    expectNear(seed.middle, name.middle, 1, "the seed is level with its team");
    expect.soft(name.right, "the team's end").toBeLessThanOrEqual(cell.right - 2);
    if (isNarrow(page)) continue;
    expect.soft(full, "the full name's width").toBeGreaterThan(1);
    expect.soft(code, "the code's width").toBe(0);
  }
}
