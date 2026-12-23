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
