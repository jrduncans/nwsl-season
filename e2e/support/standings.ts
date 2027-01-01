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
export const halfSeason = { teams: 16, matches: 240, played: 120, matchdaysLeft: 15 };

/** `currentScenarios.lateSeason`, of the same size. */
export const lateSeason = {
  played: 238,
  /** Team 0's only match left, at team 14. */
  matchLeft: "game-233",
};

/** A match between two teams, given by their numbers. */
interface Match {
  round: number;
  home: number;
  away: number;
}

type Score = readonly [home: number, away: number];

/**
 * The matches that publisher/examples/preview_tests/scenarios.rs makes up for a current
 * season, in order. In each round, team 0 stays in place, and the others move around it.
 * In the second half of the season, each pair meets again at the other team's home.
 */
function schedule(): Match[] {
  const { teams, matches } = halfSeason;
  return Array.from({ length: matches }, (_, match) => {
    const round = Math.floor(match / (teams / 2));
    const pair = match % (teams / 2);
    const turn = round % (teams - 1);
    const team = (place: number) => (place === 0 ? 0 : 1 + ((place - 1 + turn) % (teams - 1)));
    const first = team(pair);
    const second = team(teams - 1 - pair);
    const firstIsHome = ((pair + turn) % 2 === 0) === round < teams - 1;
    return firstIsHome
      ? { round, home: first, away: second }
      : { round, home: second, away: first };
  });
}

/**
 * Each team's record, worked out from the matches, and not by the site's code. A match
 * without a score hasn't been played.
 */
function recordsFrom(
  score: (match: Match, index: number) => Score | undefined,
): Map<string, TeamRecord> {
  const records = Array.from({ length: halfSeason.teams }, (_, team) => ({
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
  for (const [index, match] of schedule().entries()) {
    const goals = score(match, index);
    if (!goals) continue;
    add(match.home, goals[0], goals[1]);
    add(match.away, goals[1], goals[0]);
  }
  return new Map(records.map((record) => [record.id, record]));
}

/** Each team's record in `currentScenarios.halfSeason`. */
export function halfSeasonRecords(): Map<string, TeamRecord> {
  const scores = [
    [2, 1],
    [1, 1],
    [0, 1],
  ] as const;
  return recordsFrom((_, index) =>
    index < halfSeason.played ? scores[(((index + 1) % 10) % 3) as 0 | 1 | 2] : undefined,
  );
}

/**
 * Each team's record in `currentScenarios.lateSeason`, or in `lateSeasonWon`, once team 0
 * has won its last match. The stronger team won every match, except that teams 1 and 8
 * drew both of theirs. The comment on `late_season` in
 * publisher/examples/preview_tests/scenarios.rs says what that leaves to decide.
 */
export function lateSeasonRecords({ won = false } = {}): Map<string, TeamRecord> {
  const strongestFirst = [1, 2, 3, 4, 5, 6, 7, 0, 8, 9, 10, 11, 12, 13, 14, 15];
  const place = (team: number) => strongestFirst.indexOf(team);
  return recordsFrom(({ round, home, away }) => {
    const has = (team: number) => home === team || away === team;
    const last = round === 29;
    if (last && (has(8) || (has(0) && !won))) return undefined;
    if (has(1) && has(8)) return [1, 1];
    return place(home) < place(away) ? [1, 0] : [0, 1];
  });
}
