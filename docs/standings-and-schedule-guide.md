# How standings and schedule difficulty work

Both are calculated on read from cached matches. Neither is stored, and
schedule difficulty never changes the official standings.

## Standings

[`internal/standings`](../internal/standings/standings.go) turns completed
cached matches into a table. Unplayed, postponed and abandoned matches are ignored;
every participating team appears, including teams with zero points. The season
engine has a [second copy](../engine/src/forecast/table.rs) of the current
tiebreak rules, to rank simulated seasons; a test fails if the two differ.

Regular-season pages and the standings CLI apply the source-backed historical
awards and point deductions from the competition exception file before ranking.
Awarded 3–0 matches contribute to P/W/D/L, goals and every tie-break criterion;
point deductions reduce points and PPG. Awards reconcile against observed
full-season match counts, skipping awards already counted by ASA and reporting
inconsistent counts instead of guessing. These adjustments never change cached
matches, results pages or xG (which describes played matches). Results and
matches remain readable when partial cached data cannot reconcile official
standings adjustments; their xG completeness warnings use raw match records.
Other pages fall back to the unadjusted table with a note when reconciliation
fails, rather than failing to render. The standings CLI still reports the error.

`RulesForSeason` selects the regular-season policy by year. Points come first:

- **2013–2019 and 2021:** head-to-head win–loss record (mini-league PPG for
  three or more clubs), overall goal difference, overall goals scored, then
  the same three criteria for away matches and for home matches. If a multi-club
  group shrinks to two, restart at the two-club head-to-head criterion.
- **2022 onward:** goal difference, total wins, goals scored, head-to-head
  points among tied teams, then head-to-head goals scored. Remaining subgroups
  continue with the next criterion, without restarting.

See the [historical rules audit](historical-outcomes-audit.md#season-specific-tiebreakers)
for sources. This policy selection applies to season standings, the standings
CLI and historical outcome derivation. It does not enable historical forecasts
or clinching. Future seasons inherit the latest policy unless league rules change.
There was no 2020 regular season.

Two orderings use the selected criteria:

- **Total** ranks by the raw values. It is the official final order, and the
  default for complete and historical seasons. The server renders that order even
  without JavaScript; switching statistics back to Goals restores it.
- **Per match** ranks by each criterion divided by matches played, so the table is
  fair while teams have played different numbers of matches. It is the default
  for an active season.

Above the table, **Stats** (Goals, xG) and **Values** (Per match, Totals) are
segmented controls with their labels beside them, the same control Explore
uses. Only `standings.js` can re-sort the table, so they render disabled and the
script enables them. Both are settings (they change how the same table is
measured), so the chosen option is an ink fill. The Matches page's Results |
Upcoming control names itself, so its legend is visually hidden; it likewise
appears only once the script runs. It is a view (it changes which list you're
looking at), so its chosen option is filled watermelon. See the README's
feature list for the rule.

Match lists (the Matches page and the Clinching page's remaining matches)
don't repeat a date. Under a date heading ("Monday, July 13"), a row shows only
the kickoff time with its time zone; under a matchday, "Results" or "Schedule"
heading, which can span several days, it shows the date too. The script
converts kickoffs to the visitor's time zone, and brings the date back to a
row whose kickoff falls on a different day there than its heading says. The
`<time>` element always carries the full datetime.

Each matchday on the Matches page is an unboxed list under a 3px rule in the
text color, headed by the matchday name; an in-progress matchday adds a small
tinted "In progress" pill. A result shows the score large and bold, with xG
beneath it. Outlook bars split home win (teal), draw (gray), and away win
(deep teal, `--fixture-away`) with small gaps between the segments.

On phones the table scrolls sideways with rank and team pinned on the left and
Pts (xPts in the xG view) pinned on the right, so the ranking value is always
visible. A "Swipe to see every column →" hint sits above it, and teams show as
crest and team code, as on Matches, with full names retained for assistive
technology. Result and qualification badges and the eliminated × stay.

The modern next tiebreaker, least disciplinary points, needs card data that
ASA does not provide. The earlier policy ends at a coin toss or drawing of lots.
Rows still tied at the first unavailable criterion are marked undetermined,
naming the rule and the tied teams. Alphabetical order stabilizes display only;
it never certifies a rank. The clinching guide explains how proofs treat that case.

A playoff line is drawn only when the catalog verifies the playoff place threshold (see the
[competitions guide](competitions-guide.md)).

Safely completed regular seasons link to the same season's playoffs, even
before ASA matches reach the cache. The playoff page shows labeled opening-round
expectations from resolved official total seeds and verified bracket pairs; a
tied seed stays TBD rather than taking its alphabetical display position. The
links are plain links, so they work without JavaScript.

Each qualifying row carries one badge naming the best outcome its place
earned or has clinched; a better outcome implies the lesser ones (a bye seed
also hosts). Labels come from the season's competition `Rules`, so every
season uses the same words. While a season is in progress the badge is the
best outcome clinched so far, marked ✓ (`✓ Shield`, `✓ Home playoff game`,
`✓ Playoffs`). Once it ends, including every past season, a result badge
without ✓ replaces it: `Shield`, `Playoff bye`, `Home playoff game` or
`Playoffs`, by official total place against the rules' place thresholds. The
badge's hover and screen-reader text lists every earned outcome ("Earned the
Shield, a home playoff game, and a playoff spot."). The playoff line still
marks the playoff places. Result badges follow official total places in
per-match mode, hide in the xG view, and skip unresolved ranks. A note lists the season
tie-break order and any official adjustments. In 2022 Houston places fourth
ahead of Kansas City fifth: both have 36 points, but Houston has +8 goal difference to Kansas City’s 0.

## Results delay notice

Cloudflare can serve a season page from a copy it kept while the server was
down or overloaded (README "Runtime and deployment"), and such a copy can be
missing a result. ASA can also take a while to publish one. Either way a match
that should have finished still shows as unplayed, so season pages (standings,
matches, schedule difficulty, clinching, match pages and Forecast Lab) say
results may be delayed.

The server can't decide this, because it doesn't render a copy the edge keeps
serving. Instead each page carries the earliest kickoff among the matches it
treats as unplayed (`resultsDueSince`, `internal/app/results_delay.go`) on a
hidden notice in the shared page header, and `standings.js` shows the notice
once that kickoff is more than 2.5 hours in the past by the visitor's clock. A
match normally finishes and syncs within that time. Unplayed matches that
kicked off more than 72 hours before the render are left out: those were
almost certainly postponed, and would otherwise keep the notice up until ASA
moves them. The wording covers both causes. If the notice shows too often,
raise the 2.5-hour threshold in `standings.js`.

The static site can't write the kickoff into its pages, so it lists each
stage's unplayed kickoffs in `/last-fetched.json` and `last-fetched.js` applies
the same two limits when the page is read
([publisher guide](../publisher/README.md#late-results)). Change both scripts together.

## Remaining schedule difficulty

[`internal/strength`](../internal/strength/strength.go) offers three measures of
a team's remaining regular-season matches, each counting an opponent once per
match:

1. **Raw opponent PPG**: the mean of each remaining opponent's current-season
   points per game.
2. **Venue-adjusted**: raw PPG adjusted by half the league's home/away PPG gap
   (home matches easier, away matches harder), so raw PPG stays the neutral
   midpoint. The gap pools completed matches from the current season and up to
   two previous regular seasons; opponent records stay current-season only.
3. **Schedule-load adjusted** (the primary measure): venue-adjusted PPG scaled
   per match by the same recovery and accumulated-load penalty as the default
   forecast model. The
   [Forecast Lab guide](forecast-lab-guide.md#xg-poisson-schedule-load) defines
   it.

A team with a remaining opponent that has no completed history is shown as
unavailable, not zero.

### Presentation

- The standings `SD` column shows a marker centered on the league baseline.
  Position and shape show direction, so color is never the only signal, and a
  hover or keyboard disclosure gives the exact delta, label, remaining matches
  and home/away split.
- Labels compare the rounded two-decimal delta with ±0.10 PPG: `Harder`,
  `Easier`, or `Near average`.
- `/schedule-difficulty` is one dot plot, sorted hardest first. An **Adjust
  for** segmented control picks the measure: **Venue and load** (the
  schedule-load adjusted default), **Venue only** or **None** (raw opponent
  PPG). It is a setting, filled with ink, since each option measures the same
  schedules another way. The control switches the plot in place and re-sorts
  it, and records
  `#difficulty=venue|raw` so a shared link opens on that measure; the default
  has no fragment. The server always renders the default and never reads the
  measure from the query; without JavaScript the plot stays on the default. Venue
  only and None need a league comparison, so without one the control is
  absent.
- Each measure compares a team with that measure's league baseline or average
  and labels the delta with the same ±0.10 rule. Unavailable teams sort last.
- Each plot row is a disclosure: opening it lists the team's remaining
  opponents, venue and per-match contribution. A "How this is calculated"
  disclosure explains the adjustments. On phones each row puts the team and its
  value on one line, with the track beneath.

`internal/strength` is the only place these values are calculated; view code
formats them and compares the venue-only and raw values with their league
averages. The [publisher](../publisher/README.md) has its own copy in
[`schedule_difficulty.rs`](../engine/src/schedule_difficulty.rs), and
`mise run publisher-check` compares the two pages.

## Season data and eliminations

Every season page starts from one read of the stage's cached data
(`loadSeasonData`: teams, games, xG, venue history and the last sync). A read
costs several queries and decodes each game's raw JSON, and a request can need
it more than once: a match page uses the season for the match and for the page
frame, and a Playoffs match also reads the Regular Season. The server therefore
keeps the last read of each stage together with the cache's page revision
(`internal/app/season_memo.go`). While the revision holds, a request gets a
copy of that read, so a page that sorts or edits what it loaded can't change
what others see; a write from any process moves the revision and the next
request reads again. The revision is read before the data, so a stale read is
never filed under a newer revision. Without a revision (a store that has none)
every call reads.

The standings' "Eliminated" badges and the elimination key need only each
team's proved-out flag from the latest complete scenario batch. They read it
with `EliminatedTeamsForSnapshot`, a query for that one column, instead of
`ScenarioForSnapshot`, which decodes every team's clause JSON (up to about
3 MB late in the season) to find it. Forecast Lab's clinched and eliminated
marks use the same query.

## Playoff match outlooks

The Playoffs bracket and Matches list share the default model's outlooks, fit
once per request on that season's Regular Season data. Forecast availability
for that regular season gates these outlooks. Unresolved or mismatched bracket
facts withhold them. Known expected pairings use the higher seed at home;
published home/away assignments take precedence. The final averages both venue
assignments. The always-visible three-part bar shows each team's 90-minute win
chance around the extra-time chance. Its ends use team codes (for example,
`NJY 48.5% · Extra time 25.0% · SEA 26.5%`) in both the bracket and Matches list.
The bracket's first, top team always owns the left segment. After the first
round the top team is the upper feeder match's winner, even when the published
home/away assignment hosts the other team. Each stacked bracket
row shows its advance chance under one right-aligned Advance header, using the
simulator's relative-win draw rule. The Matches list keeps the usual side-by-side
Home vs Away row, with home on the left and each team's `Advance 59.2%` beneath
its name. The code-labeled bar sits below that row, and the Knockout match tag
stays in the usual match metadata position. There is no paired advance line or
disclosure. Scenarios in Forecast Lab never change these outlooks.

Completed Matches-list rows keep the match score (for example, `2–2`) and show
`Penalties 5–4` beside Knockout match and After extra time when the penalty flag
and both tallies are valid. The tag uses home–away order, matching the score;
matches without a confirmed paired shootout tally have no penalty tag.

Completed bracket cards use the same stacked identities, with separate
right-aligned Goals and xG columns. The xG column appears only when at least one
team has a value; a missing side reads `—`, rather than zero. The header row
appears only when there are stat columns (Goals or Advance), so placeholders
have no lone Team header. That header row shares a light teal band with the
match label and kickoff. The winner is bold and the
loser muted, including shootout decisions. Shootout tallies appear beside each team's goals, for
example `2 (5)` and `2 (4)`, with accessible text identifying the penalty decision
and both tallies. After extra time remains a footnote. Known final regular-season
seeds stay beside the teams in every bracket round and in upcoming and completed
Matches-list rows, including historical results. Both surfaces use the same
safe regular-season completion and resolved official total ranking rule.
Unresolved seeds remain unnumbered. Unknown later entrants name their
feeder match; known entrants retain a feeder caption until the match completes.
One publication note replaces per-card publication and advancement labels.
