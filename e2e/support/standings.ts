import type { Page } from "@playwright/test";

/** What the standings show for a team. */
export interface TeamRecord {
  id: string;
  played: number;
  wins: number;
  draws: number;
  losses: number;
  goalsFor: number;
  goalsAgainst: number;
  points: number;
}

/** The standings' rows, in order. Goals and points are totals, whichever values it shows. */
export function readStandings(page: Page): Promise<TeamRecord[]> {
  return page.locator("table.standings tbody tr").evaluateAll((rows) =>
    (rows as HTMLTableRowElement[]).map((row) => {
      const total = (selector: string) =>
        row.querySelector<HTMLElement>(selector)!.dataset.total!.split("/").map(Number);
      const [, played, wins, draws, losses] = [...row.querySelectorAll("td")].map((cell) =>
        Number(cell.textContent),
      );
      const [goalsFor, goalsAgainst] = total('[data-standings-stat-column="goals"]');
      const [points] = total("[data-standings-points]");
      return {
        id: row.dataset.teamId!,
        played: played!,
        wins: wins!,
        draws: draws!,
        losses: losses!,
        goalsFor: goalsFor!,
        goalsAgainst: goalsAgainst!,
        points: points!,
      };
    }),
  );
}

/** The size of `currentScenarios.halfSeason`. */
export const halfSeason = { teams: 16, matches: 240, played: 120 };

/**
 * Each team's record in `currentScenarios.halfSeason`, worked out from the matches that
 * publisher/examples/preview_tests/scenarios.rs makes up, and not by the site's code. In
 * each round, team 0 stays in place, and the others move around it.
 */
export function halfSeasonRecords(): Map<string, TeamRecord> {
  const { teams, played } = halfSeason;
  const records = Array.from({ length: teams }, (_, team) => ({
    id: `team-${team}`,
    played: 0,
    wins: 0,
    draws: 0,
    losses: 0,
    goalsFor: 0,
    goalsAgainst: 0,
    points: 0,
  }));
  const add = (team: number, scored: number, allowed: number) => {
    const record = records[team]!;
    record.played += 1;
    record.goalsFor += scored;
    record.goalsAgainst += allowed;
    if (scored > allowed) record.wins += 1;
    else if (scored === allowed) record.draws += 1;
    else record.losses += 1;
    record.points = 3 * record.wins + record.draws;
  };
  const scores = [
    [2, 1],
    [1, 1],
    [0, 1],
  ] as const;
  for (let match = 0; match < played; match++) {
    const round = Math.floor(match / (teams / 2));
    const pair = match % (teams / 2);
    const team = (place: number) => (place === 0 ? 0 : 1 + ((place - 1 + round) % (teams - 1)));
    const sides = [team(pair), team(teams - 1 - pair)] as const;
    const [home, away] = (pair + round) % 2 === 0 ? sides : [sides[1], sides[0]];
    const [homeGoals, awayGoals] = scores[(((match + 1) % 10) % 3) as 0 | 1 | 2];
    add(home, homeGoals, awayGoals);
    add(away, awayGoals, homeGoals);
  }
  return new Map(records.map((record) => [record.id, record]));
}
