/**
 * Scenarios with past seasons, for Explore
 * (publisher/examples/preview_tests/scenarios.rs).
 */
export const scenarios = {
  teamHistory: "team-history",
  seasonTrend: "season-trend",
  /** `seasonTrend`, but no match has xG. */
  seasonTrendNoXG: "season-trend-no-xg",
  /** `seasonTrend`, but 2026 has no xPoints, and no stadium is a known one. */
  seasonTrendNoXPoints: "season-trend-no-xpoints",
  teams: "teams",
  /** The first meeting of Bay and Houston in 2025 has no xG. */
  meetingWithoutXG: "teams-meeting-without-xg",
  single: "single",
  thresholds: "thresholds",
  empty: "empty",
  /** Only the first match of 2026 has xG, so no team has all of its own. */
  noXG: "no-xg",
  /** Teams have played different numbers of matches, which changes two places in the table. */
  overview: "overview",
  /** Only 2025. */
  oneSeason: "team-history-one-season",
  /** Each team has played eight matches of 2026. */
  early: "team-history-early",
  /** No match has a penalty split, so non-penalty values are unavailable. */
  noPenaltySplit: "team-history-no-penalty-split",
  /** Portland has only home matches against Washington. */
  portlandHosts: "team-history-portland-hosts",
  /** Portland and Boston Legacy have their first match in the last round. */
  firstMeeting: "team-history-first-meeting",
} as const;

/** Teams' IDs, for Explore's addresses. */
export const seattle = "7vQ7BBzqD1";
export const angelCity = "kRQa8JOqKZ";
export const gotham = "raMyrr25d2";
export const portland = "Pk5LeeNqOW";
export const boston = "odMX2OJqYL";
export const bay = "315VnJ759x";
export const houston = "4JMAk47qKg";
export const washington = "aDQ0lzvQEv";

/**
 * Scenarios whose current regular season is in progress, for `openSite`'s `fromToday`.
 * Its 16 teams are `team-0`, or Team 0 FC, to `team-15`.
 */
export const currentScenarios = {
  /** The schedule is out, and no match has been played. */
  preseason: "preseason",
  /** Half of the matches have been played (see standings.ts). */
  halfSeason: "half-season",
  /** `halfSeason`, but the first match, `game-001`, was postponed, and has no new date. */
  halfSeasonPostponed: "half-season-postponed",
  /** Only the last matches of teams 0 and 8 are left. */
  lateSeason: "late-season",
  /** The same, once team 0 has won its last match. */
  lateSeasonWon: "late-season-won",
  /** `lateSeason`, but half of the matches played have no xG. */
  lateSeasonHalfXG: "late-season-half-xg",
  /** Only those of teams 0, 8, and 9, who are close together, so some need a rival's help. */
  lateSeasonNeeds: "late-season-needs",
} as const;

/** The path of the current regular season. */
export const currentStage = "seasons/2026/regular-season";

/** The path of the current season's matches, its Playoffs' too. */
export const currentMatches = "seasons/2026/matches";

/** The path of the forecast, whatever it is of. */
export const forecast = "forecast";

/**
 * Scenarios whose current regular season has just ended, for `openSite`'s `fromToday`, by
 * how far its Playoffs are. Lower team IDs win every match, so the seeds are in the order
 * of the IDs as text: `team-0`, `team-1`, and then `team-10` to `team-15`.
 */
export const playoffScenarios = {
  /** No match has been listed. */
  waiting: "playoffs-waiting",
  /** Only the last quarterfinal has been listed. */
  partial: "playoffs-partial",
  /** The first quarterfinal has been won, 2–0. */
  played: "playoffs-played",
  /** The first quarterfinal has been won, in a shootout. */
  quarterfinal: "playoffs-quarterfinal",
  /** The first quarterfinal ended level, and nothing says who won. */
  unresolved: "playoffs-unresolved",
  /** Only the final is left, and it hasn't been listed. */
  semifinal: "playoffs-semifinal",
  /** Only the final is left. */
  final: "playoffs-final",
  champion: "playoffs-champion",
} as const;

/** The path of the current Playoffs. */
export const currentPlayoffs = "seasons/2026/playoffs";
