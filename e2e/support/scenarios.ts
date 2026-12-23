/**
 * Scenarios with past seasons, for Explore
 * (publisher/examples/preview_tests/scenarios.rs).
 */
export const scenarios = {
  teamHistory: "team-history",
  seasonTrend: "season-trend",
  single: "single",
  thresholds: "thresholds",
  empty: "empty",
  /** Only 2025. */
  oneSeason: "team-history-one-season",
  /** Each team has played eight matches of 2026. */
  early: "team-history-early",
  /** No match has a penalty split, so non-penalty values are unavailable. */
  noPenaltySplit: "team-history-no-penalty-split",
} as const;

/** Teams' IDs, for Explore's addresses. */
export const seattle = "7vQ7BBzqD1";
export const angelCity = "kRQa8JOqKZ";
export const gotham = "raMyrr25d2";
