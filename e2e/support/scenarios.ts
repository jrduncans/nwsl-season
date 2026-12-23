/**
 * Scenarios with past seasons, for Explore
 * (publisher/examples/preview_tests/scenarios.rs).
 */
export const scenarios = {
  teamHistory: "team-history",
  seasonTrend: "season-trend",
  single: "single",
  /** No match has a penalty split, so non-penalty values are unavailable. */
  noPenaltySplit: "team-history-no-penalty-split",
} as const;

/** Seattle's ID, for Explore's head-to-head addresses. */
export const seattle = "7vQ7BBzqD1";
