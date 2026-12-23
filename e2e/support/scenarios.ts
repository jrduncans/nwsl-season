/**
 * Scenarios with past seasons, for Explore
 * (publisher/examples/preview_tests/scenarios.rs).
 */
export const scenarios = {
  teamHistory: "team-history",
  seasonTrend: "season-trend",
  teams: "teams",
  /** The first meeting of Bay and Houston in 2025 has no xG. */
  meetingWithoutXG: "teams-meeting-without-xg",
  single: "single",
  thresholds: "thresholds",
  empty: "empty",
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
  /** Half of the matches have been played (see standings.ts). */
  halfSeason: "half-season",
  /** Only the last matches of teams 0 and 8 are left. */
  lateSeason: "late-season",
  /** Only those of teams 0, 8, and 9, who are close together, so some need a rival's help. */
  lateSeasonNeeds: "late-season-needs",
} as const;

/** The path of the current regular season. */
export const currentStage = "seasons/2026/regular-season";
