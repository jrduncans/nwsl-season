# How Explore works

Explore (`/explore`) charts recorded regular-season results across the
archive. The publisher works every view out from the match records when it builds the
site, in [`publisher/src/build/explore`](../publisher/src/build/explore). It writes the
pages, and the data files that `explore.js` draws other choices from.

Each view has an internal key, which the code,
the payloads and `explore.js` use, and a readable path (see "View paths"
below); Season by season keeps its original `team-history` key.

## Views

| Group | Scope | Tab | URL |
|---|---|---|---|
| Compare teams | Every team, one season | Actual vs expected (paired dots) | `/explore` (`display=chart`) |
| | | Gap to expected | `/explore#display=gap` |
| | | Outlier plot | `/explore#display=scatter` |
| | | Scored vs allowed | `/explore#display=quadrant` |
| | | Passing | `/explore#display=passes` |
| | | Table | `/explore#display=table` |
| Team profile | One team | Rankings | `/explore/rankings` |
| | | Match by match | `/explore/match-by-match` |
| | | Season by season | `/explore/season-by-season` |
| | | Head to head | `/explore/head-to-head` |
| League trends | League, across seasons | Scoring trend | `/explore/scoring-trend` |
| | | Goal distribution | `/explore/goal-distribution` |
| | | Home advantage | `/explore/home-advantage` |
| | | Parity | `/explore/parity` |
| | | Shield and playoff thresholds | `/explore/playoff-thresholds` |
| | | Scoring table | `/explore/scoring-table` |
| Records | Every team-season or match, ranked | Team-seasons (ranking or actual-vs-expected scatter) | `/explore/team-seasons` |
| | | Matches | `/explore/matches` |

An omitted view opens Actual vs expected.
The view registry, `groups` in
[`views.rs`](../publisher/src/build/explore/views.rs),
lists every view and Compare teams display in tab order with its label and view
group, and holds each view's selection rules: points-only selection, points
note, whether it carries both scoring bases (so switching basis needs no
reload), its path segments and its sort parameters. The build
makes the addresses and tabs from it, and sends it in the common payload (`views`) so
`explore.js` applies the same rules in place. Explore uses the current season's
navigation with Explore marked active.

The view, its teams and a past season live in the path; every other choice
lives in the URL fragment (see [View paths](#view-paths)). Reload and
Back/Forward restore both. Scatter point identification is transient and
clears on navigation or reload.
A page has only its path's default selection; an unsupported choice in the fragment
draws the view's default. Visitors run JavaScript, so `explore.js` draws every other selection
from its payloads and switches views and choices in place, with no request
per choice but one for the match list, the first time a view needs it (see
[Browser payloads](#browser-payloads)). Without script a
visitor, or a crawler, sees each path's default chart, table and notes. The
payloads carry every view's data, so they are kept compact. Each regular-season match is stored
once, in the match list (`matches`); team records list their matches as
indexes into it, and `explore.js` expands them on the page's basis
(`linkExploreTeamMatches`). [`payload.rs`](../publisher/src/build/explore/payload.rs)
rounds fractional numbers to six decimal places.

The publisher and `explore.js` each draw the default, so a change to one often needs the same
change in the other. A page's numbers come from the rounded values too (`rounded` and `fixed` in
`payload.rs`), so they don't change when the script draws them again.
[`explore-agreement.spec.ts`](../e2e/tests/explore-agreement.spec.ts) compares the two for every
view, and lists what only one of them shows.

[Explore's pages](../publisher/README.md#explores-pages) in the publisher guide says
which pages there are, and which of them a new result draws again.

### Browser payloads

Every page shares its chart data, which changes with any result, so a page
neither embeds nor names it: one result would change every Explore page. A page
holds only its own view and links one small file,
`/explore/data/current.json`, that names the current version of each part
([`explore.rs`](../publisher/src/build/explore.rs)):

- `common`: payloads that carry both bases or none and that every view loads:
  Team-seasons (`teamSeasons`), thresholds, parity, team names, the
  default selections, and the view registry.
- `matches`: the canonical match list (`teams`, `seasons`, `fixtures`) shared by
  Match by match, Matches, and Head to head.
- `all` and `non-penalty`: one basis's Scoring trend and Goal distribution
  records (`chartData`), team records (`teamSeasons`), Season by season's
  league context and Home advantage, and the season an unspecified season takes
  on that basis.
- `views`: the HTML of every view's default, as `/explore` would have it, for
  the views the page doesn't hold.

A part's name carries a hash of its content (`all.<hash>.json`), so it changes
exactly when the data does, and it is served
`Cache-Control: public, max-age=31536000, immutable`. An old version stays for
[24 hours](../publisher/README.md#publishing), and browsers check `current.json` each
time.

`explore-start.js`, right after the root's opening tag, fetches `current.json`
and then the `common`, `all` and `views` parts, while Chart.js downloads. A page of
Match by match, Matches, or Head to head also fetches `matches` then. If one is
missing (`404`), it waits two seconds and loads them all again, from `current.json`
on, twice at most: a new version of the [static site](../publisher/README.md#publishing)
takes a few seconds to reach all of Cloudflare. `explore.js` awaits them, adds the other views to the page
hidden, so switching views draws them in place, and only then draws anything.
It then fetches the other basis in the background;
`data-other-basis` reports that fetch as `loading`, `ready` or `failed`, and
browser tests wait for it. A page whose URL asks for **Exclude penalties**
waits for the other basis too. Until the data arrives the page marks itself
`data-loading` and its controls do nothing. Choosing **Exclude penalties** on a page
that is ready, before the other basis is, changes the address at once and leaves the
view as it is until the basis loads; choices made in the meantime are drawn with it. If it still fails to load, the page says
so and keeps its own view's default, and the other views' tabs
work as ordinary links.

Other pages fetch `matches` only when someone switches to one of its three views. The
address, tabs, title, and view change at once, and "Loading matches…" stands in for
the view until the list arrives (`data-matches` says `loading`, then `ready`). If the
list can't load, the page reloads at the view's address, as an ordinary link would
open it. It doesn't look for a newer list, because the other parts name matches by their
places in this one.

Crawlers that don't run script see each page's own view
and never request the data.

What a view renders decides which results change its page. Keep anything that
changes with every result, and that the script draws anyway, out of a page
about something else: Head to head's opponent picker gets its meeting counts
from `explore.js` for that reason. [`tests/rebuild.rs`](../publisher/tests/rebuild.rs)
and its folder check which pages a result changes: no past season's, and only its own pair's Head
to head.

A page has its path's default, so a link that carries choices would
flash that default before the script draws the selection.
`explore-start.js`, which is synchronous (the CSP allows only same-origin
scripts), marks the root
`data-pending` when the fragment or history state holds choices. CSS
hides everything but the header while the mark is set, and reveals the page
after 5 seconds in case the script never runs. `explore.js` removes the mark
once it has drawn the selection, or when the data fails to load.

The script is several modules in
[`publisher/web/explore`](../publisher/web/explore), which `mise run build-assets`
bundles into one `explore.js`. Each view has a module, named for its key in the view
registry. It ends with a `view`: the key, how to draw it for a visitor's choices, and
what a click on its links does. `page.js` lists the views. To add one, write its module and
add it to that list. `teams.js` draws three of its displays from `team-scatter.js`,
`team-quadrant.js`, and `team-passes.js`.

What the views share:

| Module | What it does |
|---|---|
| `explore.js` | Starts here: waits for the data, adds the other views' panels, and starts `page.js` |
| `loaded.js` | The page, and the data loaded for it |
| `page.js` | Shows a view, on a basis, with its tabs and links |
| `address.js` | Reads the current choices, and changes them |
| `payloads.js` | The data in use: the basis's payloads, and the match list |
| `basis.js` | The basis that the page names, and the labels that follow it |
| `charts.js` | Colors, fonts, tooltips, and keyboard and pointer access for every chart |
| `trend-lines.js` | The goals and xG lines of Scoring trend and Season by season |
| `match-bars.js` | The tiles and a bar for each match of Match by match and Head to head |
| `team-values.js` | A team's values, and their order in a table |
| `elements.js` | Small pieces of the page |

These keep no state and touch no page, so tests call them without a browser:

| Module | What it does |
|---|---|
| `selections.js` | Reads a visitor's choices from an address, and writes the address for them |
| `geometry.js` | Where a chart's marks, axes, and logos go |
| `margins.js` | Totals and stories of a team's matches |
| `labels.js` | Labels on each basis |
| `numbers.js` | Numbers as the page shows them |

A module reads the page and its data as it starts, so the order they start in matters. The
lint step fails when modules import each other in a circle. Only the module that exports a
value changes it; the others see the change.

Chart.js and its datalabels plugin are bundled by `publisher/web/` into
`publisher/dist/chart.js` (`mise run build-assets`), registering only the
controllers, elements, scales, and plugins the site uses.

### View paths

Each view has its own page, so search engines can index it under its own title
and description (`Title` and `Description` in the view registry,
[`views.rs`](../publisher/src/build/explore/views.rs)). The path names the
view, `/explore/<slug>`, with the default view, Compare teams, at bare
`/explore`. Compare teams' six displays share `/explore`.

The team views (Rankings, Match by match, Season by season and Head to head)
also give each team a page: `/explore/season-by-season/portland-thorns`, and
for Head to head `/explore/head-to-head/portland-thorns/seattle-reign`, team
first and opponent second. Each order is its own page, since the view shows
the first team's side. A team view without a team in its path shows its
default team, and Head to head with only a team shows that team's most-met
opponent. A team page's title and description name its teams (`team_title`,
`pair_title` and their descriptions in the view registry).

Compare teams and Match by match (`season_segment` in the registry) also give
each past season a page, with the year last: `/explore/2024` and
`/explore/match-by-match/portland-thorns/2024`. The default season has no
year, and Match by match takes a year only after its team. Their titles and
descriptions name the season (`season_title`, `team_season_title`). A year these
views don't show has no page.

- Team slugs live in
  [`explore_paths.rs`](../publisher/src/build/explore_paths.rs). Each
  belongs to one ASA team ID, never to a club across IDs, so the Boston
  Breakers and Boston Legacy, or the Western New York Flash and North Carolina
  Courage, have separate pages. `FIXED` has each known team's
  slug; a team missing there, such as a new expansion club, takes one derived
  from its newest name (lowercase words joined by hyphens, without a trailing
  "FC"). A slug that changes needs a redirect from the old one in
  [`redirects.rs`](../publisher/src/build/redirects.rs), so old links and indexed pages
  keep working. There are none yet.
- An unknown team slug, a team on a view without team pages, more teams than
  the view takes, or a year on a view without season pages is "Page not found".
- The tabs link each view's path, and from
  a team's page the other team views link that team's page.
- A page can't read a query string, so every query gets the same page.

Every other choice lives in the fragment, as form-encoded pairs:
`/explore/season-by-season/portland-thorns#measure=points&series=actual`.
Every pair has an `=`, so the fragment never reads as an element id. A link
omits each choice at its view's default (`viewChoices` in `selections.js`), so
the default view's link is its bare path. A link reproduces the chart: it
carries the view's own choices and nothing else, and data may update under
it.

- `explore.js` keeps the view, team, opponent and season among its parameters
  and converts only at the URL boundary: `paramsOf` reads a URL (the path,
  then the fragment, then history state), `linkParts` and `hrefFor` write one,
  and `navigate` pushes it with `history.pushState` and draws it in place
  without a request. Changing the season, view or team pushes a new path too,
  and sets the page's title. The common payload carries each team's slug
  (`teams`).
- What a view doesn't read stays in `history.state` (`explore`), not in the
  address: choices made on other views, and the table sorts of the view on
  screen (`sort_params` in the view registry). Back and reload restore them,
  but a shared link carries neither. Another view's sorts are dropped, so a
  table goes back to its default sort after switching away.
- **Exclude penalties** is a choice for the visit. It stays on across views;
  on a view it can't change (points-only or `bothBases` aside, see
  [Penalties basis](#penalties-basis)), it moves to `history.state` and
  comes back to the address on a view it applies to. It isn't saved between
  visits.
- Forms carry no `view` and no `action`, and `explore.js` cancels every
  submit; the controls apply through the script.

Search engines should index each view's page, not every combination of
choices. Like every page, a view's page names its own path as
`<link rel="canonical">`, and its links carry choices only after `#`, which
crawlers ignore. The sitemap lists every view's page, each single-team view's
page for every team in an official team-comparison season, Head to head for
every pair that has met, in both orders, and each past season's Compare teams
and Match by match pages for the teams that played it
([`listed.rs`](../publisher/src/build/explore/listed.rs)). Match pages link their pair's
Head to head page, once both teams have a regular-season result.

### Principles for every view

Explore exists so visitors can notice patterns, unusual team-seasons and
comparisons for themselves. Views show the data and leave the conclusion to the
reader.

Data:

- Compare actual results and expected values over the same selected matches;
  a chart and its table use the same values and population.
- An xG aggregate needs complete xG and an xPoints aggregate needs complete
  xPoints; neither implies the other. Missing values are null, never zero, and
  actual results stay visible when expected data is absent.
- Never derive xPoints from xG, and keep ASA's retrospective xPoints
  separate from forecast projections.
- Each view owns its eligibility rule; there is no global sample threshold. An
  active season is legitimate data, shown as a current pace with its matches
  played, and is never presented as its final place in history.
- Per-match rates adjust for matches played, not for opponents or scoring era,
  so a statistical extreme is not a judgment of the best team.
- Regular season, playoffs and cups stay separate unless a view explains why
  it combines them.
- A maximum or minimum names its eligible population. Ties are decided before
  display rounding, one rule serves chart and table, and selecting a team never
  changes the population. The archive starts in 2016, so claims say "since
  2016" or "in the available archive", never "all-time".
- Official outcomes such as Shield winners come from verified history, not
  today's ranking code. Earned points are `3 × wins + draws`, kept apart from
  sanctions. Distinct ASA team IDs stay separate; franchise lineage is not
  inferred.
- Ideas that need data we don't load (event timing, lineups, minutes,
  pre-match odds) wait for that data rather than approximating it.

Presentation:

- Curate a few useful views with a good default, and add a control only when
  it reveals a meaningful alternative. Explore is not a chart builder; a new
  analysis joins an existing group with sub-controls rather than adding a
  top-level tab. Records became a group because ranking team-seasons and matches
  shows no trend across seasons.
- Lead with a chart, keep an exact-value table available, and give each chart
  an accessible description. **Use the bundled Chart.js for Explore charts**,
  with the shared options and interaction helpers in `charts.js`, so styling,
  tooltips, touch and keyboard behavior stay consistent across views. Do not
  add SVG trend charts or a separate chart engine. SVG is reserved for existing
  supplementary geometry such as the Parity team strip, not new trend charts.
- Show individual-match goals, goals allowed, goal margins and points, and
  totals of those counts, as whole numbers. Keep two decimals for xG, xPoints,
  rolling averages, per-match rates and differences involving expected values.
- Label values, units and reference lines directly. Over-performance views use
  a zero line and a consistent favorable direction. Color is never the only
  signal; no dual axes, unexplained composite scores, or one line per team.
- Describe gaps as above or below expected, not luck; finishing, goalkeeping,
  match state, model error and randomness all contribute.
- Put coverage and sample notes next to the result they qualify.
- Every data table on the site shares one structure: no box, the caption
  above a 3px rule in the text color, small uppercase muted column heads above
  a 1px text-color rule, and hairlines between rows. Sortable headers show a faint ↕ until sorted, then ↓ or ↑ (the
  Thresholds table hides the unsorted mark on phones). Explore table captions
  are small and muted. A closed disclosure labeled "Table: all N matches",
  "Table: all N seasons" (or similar) holds each view's values table, so the
  label says what opens and how many rows it has.
- Headings name what a view shows, not its competition stage. Each view says
  which matches it uses in a line below its heading (a note, caption or status
  line, such as "Per regular-season match"), so a view that later adds
  playoffs changes only that line.
- A heading that only repeats the sub-tab name above it (Actual vs expected,
  Scored vs allowed, Rankings, Season by season, Match by match) is visually
  hidden. It stays in the page, so it still names the section for assistive
  technology.
- Essential detail works by touch and keyboard without hover; on narrow screens
  selected detail goes below the chart.
- A chart of single matches (every chart in Match by match and Head to head) opens
  the match's page by a click, a second tap on the match that a first tap inspected,
  or Enter on the match that the keyboard inspects; Ctrl, Command, or Shift opens it in a new
  tab or window. The tooltip's last line says which applies. On a rolling average, the page is
  that of the window's last match, which the tooltip names. `opensMatches` in `charts.js`
  does this for both views. Their tables link each Score to the same page, which also
  works without JavaScript.
- URLs share the view and its selections, not a frozen answer; data may update.
- Controls follow Match by match. Choosing what to look at (Season, Team,
  Opponent) stays in the row above as selects, since those lists are long or
  vary. Everything that changes how the chart is drawn sits in a
  **chart card**, an unboxed section under a 3px rule in the text color: a segmented chart picker heads it when the view has several
  charts, and an options row follows with labeled segmented controls, then a
  column of switches. A short fixed choice is a segmented control with a
  visible label (the `segmented` template over an `exploreSegmentGroup`), never
  a select; an on/off choice is a switch, never a plain checkbox. A segmented
  control in the row above has its label beside it, like the selects
  (`Inline`: a visible span, since Safari lays out a legend outside the row,
  with the legend visually hidden). Controls
  apply as soon as they change, with no submit button.
- Navigation and selected states. The section tabs (Compare teams, Team
  profile, League trends, Records) sit at the bottom of the title band: white for the
  current one with a 4px watermelon underline, the others in the band's
  secondary text color, and no stripe under the band, since the tabs end it.
  At phone width they wrap onto a second row. Each section's views
  (Rankings, Match by match, …) are a tab row on the page, the current one
  underlined in watermelon. Tab rows sit a level above a card's controls. In
  a card, the control that picks what the chart or table is **about** is a
  **subject picker**, filled watermelon (`Subject` on the
  `exploreSegmentGroup`): the stat or question, or, where the tab already
  fixes the stat, whether it is plotted as actual, expected, or both. A card
  shows at most one, first among its controls; where a card has both a stat
  picker and an actual/expected choice, the stat picker is the subject. The
  subject pickers are the **Chart** picker on Match by match and Head to
  head, **Compare** on Compare teams and Season by season, **Show** on
  Scored vs allowed (Goals / xG / Goals and xG, shown in place of the hidden
  Compare), **Show** on Passing (Share of passes / Final-third passes / Pass completion, in the same place), **Measure** on Team-seasons, **Measure** on Matches, **Show** on Scoring trend, and
  **Outcome** in Shield and playoff thresholds' table. Every other segmented
  control is a **setting**, filled with ink: it changes how the same subject
  is drawn or counted, by chart form (Team-seasons' Ranking | Scatter), an
  actual/expected choice on a card whose subject is picked elsewhere (Show on
  Season by season and Match by match), an added line beside the ones always
  shown (Parity's Points | Points and xPoints), the other axis (**Compare with** on Passing), units (Values), smoothing, or
  filters (Goals per match, Rank by). Switches that are on are teal. The site-wide rule is in the README's
  feature list.
  A chart in a card fills the card's width; outside a card, charts stop at
  58rem. Square scatter and quadrant plots keep their own sizing.

A new view needs a registry entry and a row in the table above, a matching
`data-panel` section (the registry test checks tabs and panels agree), a pure
calculation over the records, canonical URL state, publisher
tests, and browser checks at desktop width and 390px.

### Copy image

One **Copy image** icon, outside the panels, copies the open view: its team or title, the
season and the options chosen, its legend, and its charts, or its table where that is all it
shows. Parity and the thresholds leave out the one season's detail below their charts, which
has a button of its own (`exploreSeason`). Values in a closed **Table** are never in the
image. Compare teams' Passing leaves out its two tables, which are below the chart. A
new view needs its blocks in `parts`, and a chart that the usual height doesn't
suit needs its own in `sizeOf`, both in
[`publisher/web/share/explore.js`](../publisher/web/share/explore.js). See
[README "Copied images"](../README.md#copied-images).

## Shared data rules

### Matches and seasons

`summaries` in [`archive.rs`](../publisher/src/build/explore/archive.rs) takes every
regular season in the catalog and keeps a row for every season,
including unloaded ones, sorted by season. Cups and playoffs are rejected.

A match is played only when its status is `FullTime` and both scores are
present and nonnegative. `Abandoned` has its own terminal count; a malformed
`FullTime` match counts as an invalid completed result, not a score; other
statuses are pending. Team views orient home and away appearances to each team
(points are 3/1/0) and require distinct, nonempty team IDs per match.

Regular-season views treat an active source scope as complete once the verified
fixture inventory is satisfied and every fixture has a valid final score or
is abandoned. This works during playoffs and is independent of xG coverage.

### Expected values

xG and xPoints join a played match by match ID and matching home/away teams,
and need xG from ASA. xG must be finite and
nonnegative; xPoints must be finite and between 0 and 3. Zero is valid. Coverage
is counted separately for each. A league or team xG rate exists only when every
counted match has valid xG; the same holds for xPoints.

### Season eligibility

A season is plotted only with at least 20 valid played matches.
The publisher takes a season's matches only when
their number fits the catalog, so a past season is always whole.
Known awards count toward it: the 118 played matches plus two awards in 2021 form a complete
season. Played-match scoring distributions and xG denominators remain 118,
while official record and threshold calculations include the awards.
Team views use the same checks with a one-result minimum. Partial xG never excludes a season's goals.

Exclusion codes, in order: `source_unavailable`, `lifecycle_unknown`,
`upcoming`, `inventory_incomplete`, `historical_results_incomplete`,
`invalid_completed_results`, `incomplete_non_penalty_data` (non-penalty basis
only), `below_minimum_matches`.

### Penalties basis

Penalties are included by default; `penalties=exclude` in the fragment
excludes them. The control is an **Exclude penalties** switch (a checkbox with
`role="switch"`), off by default. Excluding penalties is a choice for the
visit: it stays on as the visitor moves between views, and a link carries it
while it is on, but it isn't saved between visits. Points-only selections hide
the control, keep the choice in `history.state` rather than the address and
its links, and show no points note: Compare teams on Points except Table and
Scored vs allowed and Passing; Season by season on Points and the three about passes; Match by match on Points vs
xPoints, Comebacks and leads, Share of passes, and Benchmarks showing Points or xPoints; Head to head on Points vs
xPoints; Parity; Shield and playoff thresholds; Matches on Biggest wins, Most goals, and Points vs xPoints; and Team-seasons
on Points. The
choice returns to the address on the next selection that can use it. Parity
always uses all-shots eligibility, and Shield and playoff thresholds has
no Penalties control. Mixed views keep the control and the points note when they
show points: Compare teams' Table, Home advantage, and Head to head's views
other than Points vs xPoints. These rules are the registry's `PointsOnly` and
`PointsNote` rules (`points_only` and `points_note` in `views.rs`), which the browser
reads from the common payload.
The other views change goals and xG while official results and points stay fixed.
The switch is last in each view's data-control row and never
in the navigation; in a view with a chart card (Compare teams, Scoring trend,
Goal distribution, Home advantage, Team-seasons, Match by match, Season by
season, Head to head) it heads the card's column of switches. A chart card's
switch joins its row's form through the `form` attribute (`PenaltiesSwitch`
names the form); views with no other selection wrap it in a form of its own.

Every page is built on the all-shots basis, and the data files carry
both bases, so the checkbox switches basis in place in every view:

- The payloads that change with the basis (Scoring trend and Goal distribution
  records, team records, Season by season's league context and Home
  advantage) have a part for each basis (`all` and `non-penalty`).
  `explore.js` fetches them after the page is ready, swaps them in and
  redraws.
- A page's text that names the basis is there on both bases: labels and notes through
  [`text.rs`](../publisher/src/build/explore/text.rs), and sentences such as
  "Penalty kicks excluded." as `data-basis-only` spans. The Scoring table,
  Goal distribution and Home advantage tables hold both bases' rows, each
  tagged `data-basis-only`, so sorting works on either. CSS
  shows the root's `data-basis`, which the page starts with and the script
  updates; accessible names carry both variants (`data-aria-all`,
  `data-aria-np`) for the script to apply.
- Every in-page link and every Exclude penalties checkbox follows the URL's
  basis.

A browser test compares each switch with the new link opened in a fresh
page. A selection the non-penalty basis can't draw (a league view whose
non-penalty records lack its chart data, or a team view whose season has no
teams on that basis) keeps penalties included and drops the choice. Head to
head, Team-seasons, and Matches carry both bases in their own payloads. `explore.js`
keeps three bases apart: the one the page was built with (`renderedNonPenalty`,
always all shots), the one whose payloads are in use (`dataNonPenalty`) and
the one it names (`nonPenalty`, also `data-basis`).

`Basis` selects the arithmetic for every consumer. On the
non-penalty basis, per side: non-penalty goals = goals − penalty goals, and
non-penalty xG = max(0, xG − penalty xG). A match counts toward goals and xG
only with available xG and a consistent ASA penalty split; without a split its
non-penalty goals are unknown. A season with any played match outside that
coverage gets `incomplete_non_penalty_data`. Team match records keep the
official score beside the basis goals.

Official points, ASA xPoints, benchmark groups and forecasts never change with the
basis (ASA publishes no non-penalty xPoints). Mixed views that combine points
with non-penalty goals or xG show the note "Points include penalties; ASA
publishes no non-penalty xPoints." Labels follow the basis (`xG` → `npxG`, `Goals` →
`Non-penalty goals`, `xGD` → `npxGD`) through `text.rs` and `T` in
`explore.js`. A sortable column head that names the basis holds both labels
and hides the inactive one, so switching basis keeps column widths. Match results show xG under the score as home value, `xG`, away value, and add an `npxG` line the same way when a match had penalty xG; the match page uses the same lines. Each page that has an `npxG` line says once, in visible text, that it is xG without penalties.

## League trends

Every line chart with seasons along the x-axis (Scoring trend, one Goal
distribution bin, Home advantage, Parity and Season by season) draws an
in-progress season as a hollow point with a dashed segment from the season
before it, so it reads as a pace rather than a result. Finished seasons are
solid. Thresholds marks only seasons with final results.

**Scoring trend** plots goals and xG per played match for eligible seasons,
with Goals, xG, Both, and Goals − xG (`metric=goals|xg|compare|gap`, default `compare`). Goals − xG
uses signed bars around zero, with a hollow, dashed-outline bar for an
in-progress season;
seasons without complete xG have no xG mark.
Missing calendar years, including 2020, are gaps. An eligible active season is
plotted and noted as in progress through N matches. A chart card holds a **Show**
segmented control and the Exclude penalties switch. Only `explore.js` draws the
chart, so Show's radios join no form and the script checks the URL's metric.

**Goal distribution** counts played matches by combined goals in five bins (0,
1, 2, 3, 4+), which always sum to the played count. The default is a 100%
stacked bar per season; `distribution-bin=0|1|2|3|4` instead plots one bin's
share by season on a shared percentage axis. A collapsed values table gives
counts and one-decimal shares, sorted by exact share with newest season first
on ties. A chart card holds a **Goals per match** segmented control (All, 0, 1,
2, 3, 4+) and the Exclude penalties switch; the values table sits below it.

**Home advantage** plots, per eligible season, how much better home sides did
than away sides per played match: goals against xG and points against xPoints, as
two small multiples that share the season axis. Each mark is home minus away,
so above the labeled zero line the home side did better. Each panel's axis ends
on a labeled gridline, with equal steps (`steppedAxis`). There are no dual
axes, and missing calendar years, including 2020, are gaps. Each panel's
expected mark needs complete coverage of its own metric (xG for goals, xPoints
for points), so one can be missing while the other and the actual values remain;
a note names the seasons without each. An eligible active season is plotted and
noted as in progress through N matches. One chart card holds the Exclude
penalties switch, both panels and their notes; the values table follows it. The table lists season, matches,
home-minus-away goals, xG, points and xPoints per match, and the home win, draw and
loss share, sorted from unrounded values (`home-sort=season|matches|goals|xg|points|xpoints|results`,
`home-order=asc|desc`, default season descending, with unavailable values last). `penalties=exclude` switches the goals panel to
non-penalty goals against npxG; points and xPoints never change and carry the
standard points note. Eligibility is the Scoring trend's, including the
non-penalty coverage rule. The calculation is `home_advantage` in
[`league.rs`](../publisher/src/build/explore/league.rs). "Home" is ASA's home
designation: ASA has no neutral-site flag, so alternate-venue and neutral
matches count as home matches. The view describes a home-minus-away gap, not its
cause.

**Parity** shows how evenly matched each eligible season was, and what made it
so. The trend plots the spread of team points per game (PPG), measured as the
population standard deviation across every team, over a shaded region from
zero to the spread chance alone would give. That chance level assumes equally
good teams: each match is a draw at the season's observed draw rate *d* and
otherwise a 50/50 win or loss, so one match's points vary by
σ² = 4.5(1 − *d*) + *d* − (1.5(1 − *d*) + *d*)², and the chance spread is
σ / √*n* for *n* mean matches per team. Drawing it on the same axis replaces
the Noll-Scully ratio (actual ÷ chance), which would be an unexplained
composite. PPG is earned points (`3 × wins + draws`) over each team's played
matches.

Below the chart a strip places the selected season's teams on a fixed 0–3 PPG
axis, with the top-to-bottom gap (best minus worst PPG) bracketed and the
middle half (interquartile range) shaded; a sentence names every team tied at
either end. Overlapping marks stack into rows using `stripRows` in
`geometry.js`. `season` selects the strip (default: the newest
completed eligible season; the active season is selectable) and is shared with
Compare teams, so a catalog year without parity values falls back to the
default with a note. Selecting a season on the chart
(click, or arrow keys then Enter), the select or a table link updates the strip
in place. The Season select stays above the chart; a chart card around the
trend holds a **Show** segmented control (Points, Points and xPoints) for
`parity-series=actual|both` (default `actual`; not `series`, which
Season by season already owns) adds the xPPG spread series and each team's
xPPG mark. The xPPG spread needs every team's xPoints for every played match,
otherwise that season has no xPPG mark and an `xPoints incomplete` note. An active
season is noted as in progress; its
chance level uses matches played so far, so it is wider. The values table lists
season, teams, matches per team, PPG spread, chance level, xPPG spread, gap and
IQR, sorted from unrounded values (`parity-sort=season|teams|matches|spread|chance|xspread|gap|iqr`,
`parity-order=asc|desc`, default season descending, unavailable values last).
Quartiles use linear interpolation between closest ranks (`quantile`,
R and NumPy's default), and the chart receives them in the data. Points
never change with `penalties`; Parity has no Penalties control and always uses
all-shots eligibility, even when Exclude penalties is on. The
calculation is `records` in [`parity.rs`](../publisher/src/build/explore/parity.rs).

### Shield and playoff thresholds

`/explore/playoff-thresholds` leads with four series on a shared 0–3 PPG axis, since 2016:
Shield, Home playoff game, Playoff bye and Playoffs, in a chart card with the
intro and legend; the season cards follow it, chosen by a **Season** select in
the heading row, like Parity's. The series use distinct
line patterns and markers as well as color. The intro explains what a mark is:
the points per match of the last team to qualify. The tooltip title shows the
year, playoff places and bye count (or **No byes**). The chart's keyboard hint
is screen-reader-only (`aria-describedby`), and the view has no chart note. Each tooltip row is one line:
outcome, team name and PPG; points and match counts live in the
season cards and outcome-specific table. Missing values and 2020 split
lines. Active seasons have no final mark.

[`thresholds.rs`](../publisher/src/build/explore/thresholds.rs) derives records from
the regular season's results. The catalog's `League` supplies the playoffs, home playoff
game and bye place thresholds, and its bracket names the opening round. No standings,
W–D–L records or season formats are duplicated in a list of thresholds.

Official records are ranked with the shared season-specific standings policy:
head-to-head first through 2021, goal difference first from 2022. The historical
policy includes multi-team mini-league PPG, restart for a remaining pair, and
away/home criteria. Awarded scores contribute to wins, goals and head-to-head
records; deductions change official points before ranking. See the
[standings guide](standings-and-schedule-guide.md) and
[rules audit](historical-outcomes-audit.md#season-specific-tiebreakers).

A season needs every result, which the build makes sure of for a past season. If the
rules can't separate the teams on both sides of a cutoff, that outcome says the
finishing order is ambiguous, and only that one. No season has such a tie.

The [catalog](../publisher/src/catalog.rs) contains
only facts absent from ASA: awarded matches and deductions.
Deductions change official points while preserving the played-match record.
See [the exception audit](historical-outcomes-audit.md).

PPG is **official points / official matches**, including awarded forfeits and
point deductions. Unrounded ratios are shared by chart, cards and table;
three-decimal display does not break ties. Portland's 2021 Shield value is 44/24,
not its played-match 41/23. Details explicitly label equal official points at a
boundary and disclose differences from the played-match record.

No xG, xPoints, penalty split or forecast is required; carried Penalties has no
effect and there is no Penalties control (the view is points-only, so the
"Excluding removes penalty kicks…" help text is not shown).

The Season select and Chart.js marks select details below the chart by touch or keyboard
(`threshold-season`, default newest eligible season). JavaScript updates the URL
and detail visibility in place, restoring reload and Back/Forward. Without
scripts, the select's Show season button, the table's season links, the outcome
form and sortable table headers all work. The
selected season is headed "2025 · 8 playoff teams · no byes" and uses compact
outcome cards with two lines each: **Last in** and **First out** (for the Shield,
**Winner** and **Runner-up**). A line reads "Orlando Pride · 4th · 40 pts · 1.54",
with PPG to two decimals; match counts appear only in the table. Equal-points
boundaries have a visible badge. Outcomes that did not apply have no empty card.
A disclosure, "Format, record notes and sources", holds a one-line format such as
"8 playoff teams · top 4 host · no byes", forfeit and deduction notes (one sentence
per team, only in seasons that have them) and the sources line.

The comparison table, headed **All seasons**, shows one outcome at a time (`threshold-outcome`: `shield`,
`home`, `bye` or `playoffs`, default `playoffs`). Each row is one season's verified
threshold team, official points, official matches and PPG. Non-applicable and unavailable
thresholds have no rows. A bye comparison therefore contains only bye seasons.
Headers sort by `threshold-sort` (`season`, `team`, `points`, `played`, `ppg`)
and `threshold-order` (`asc` or `desc`, default newest season first); PPG sorting
uses the unrounded ratio, with newest season breaking ties. **Outcome** is a
segmented control with its label beside it. Outcome selection and
sorting update the URL in place and restore on reload and Back/Forward. The five
columns fit desktop and 390px without horizontal scrolling. Season links lead to
the full adjacent-team comparison. Formats show qualification places, home playoff game
threshold and relevant round, and bye threshold. Hosting means a seed's entitlement
subject to venue exceptions, excluding neutral finals and hosting conditional on
an earlier win.
Historical thresholds are observations, never future guarantees. PPG normalizes
matches played, not opponents or era.

**Scoring table** lists eligible seasons with matches, goals/match, xG/match,
and goals − xG/match, sorted from unrounded values. Each goals/match and
xG/match cell shows the number, then a bar on the same line, scaled to the
largest value shown; every bar starts at the same point in its column.

## Records

Records ranks team-seasons and single matches against all the others in the archive,
where League trends follows the whole league from season to season.

### Team-seasons

`/explore/team-seasons` ranks every eligible ASA team-season since 2016 on Points,
Goals scored, Goals allowed or Goal differential, by Actual, Expected or Gap, or on
Points won from behind or Points dropped from ahead.
The default display is Ranking on actual points per match. Ranking bars and table rows are plain content:
there is no selection, highlighting, detail panel, Team select or Season select. On the two
measures of who led, each team-season is a link to its Comebacks and leads in Match by
match.

The heading follows Rank by: "Points per match, since 2016" for Actual,
"Expected points per match, since 2016" for Expected, and "Points compared with
expected, per match, since 2016" for Gap. The same wording applies to the three
goals measures and their non-penalty labels, including the chart's accessible
label.

[Points won from behind and dropped from ahead](../GLOSSARY.md) have no expected value to
compare with, so Rank by, Chart, Exclude penalties, the legend, and the table's Expected and
Gap columns are hidden. A choice of Rank by or Scatter is ignored, left out of the link, and
kept for the other measures. Fewest dropped ranks first, as for goals allowed. They count
the same matches as Match by match's Comebacks and leads. A team-season with a match whose
goals can't be put in order has no value, and isn't ranked: it says `shots incomplete`.

A horizontal list shows the ten highest and ten lowest team-seasons. Both end
labels always appear, including for populations of twenty or fewer, where the
rows are split between the two ends without duplicating a team-season. Above
twenty, a labelled "N more team-seasons in the table" break separates the ends.
With JavaScript that break is a button that opens the table and moves focus to
it; before the script runs it is plain text. Chart identities show rank, then the
logo beside the team name. The rank has a fixed-width gutter with right-aligned,
tabular figures, so logos and names line up even for in-progress rows. The logo
also accompanies the left-aligned, plain-text table name, using `teamName` and
`clubLogoURL`, with decorative `alt=""`. ASA's image for that ID is shared across
seasons, including folded clubs; no historic-logo lineage is inferred.

Actual and Expected use the ranked value as the bar and the other value as a
labelled thin tick on the same scale. The legend uses the same purple tick;
its narrow outline leaves close bar ends visible. The legend names the
bar's value after a short bar sample for each bar color drawn: teal above zero,
purple below, so both in Gap and in a signed goal differential. Gap uses one diverging bar;
gap and goal differential have a labelled zero line. The scale starts at zero
(or centers on zero for signed values), with round bounds; points per match
uses 0–3. Narrow rows place identity and values together, with the bar beneath.
Gap always means actual − expected, with positive above expected and negative
below expected. Rank 1 is favorable-first: highest for points, goals scored
and differential, lowest for goals allowed (including gap), matching Compare
teams' Gap to expected. End labels name the measure, never best/worst.

`team_seasons` in [`team_seasons.rs`](../publisher/src/build/explore/team_seasons.rs)
uses the same summaries and integrity checks. Completed seasons need no
extra minimum. An active season enters only once **every team has played at
least ten valid matches**, including roster teams without results. This gate
applies in all modes. Active bars are hollow and rows say "in progress through
N matches". Distinct ASA IDs remain separate, with names from that season's
team list; franchise lineage is not inferred.

Points per match are earned points divided by played matches; xPoints per match
use ASA xPoints divided by the same count. All measures use unrounded values
for competition ranks and sorting. Ties order newest season first, then team
name, then ID. Actual rankings require no expected data. Expected and Gap
require complete coverage of their own metric: xPoints for Points, xG for
goals. These are independent. Unrankable team-seasons appear last in the table
for every sort, labelled `xPoints incomplete` or `xG incomplete`; their actual
values remain visible. The coverage note above the chart gives only the count,
since the table names those rows. The only other notes above the chart are gap
direction (when ranking by Gap) and the points note when Points appears beside
a penalty-sensitive measure. On Points, Penalties is hidden, carried
exclusions are ignored, and there is no points note. One short note below the chart combines the standing
qualifications: per-match rates do not adjust for opponents or era and do not
judge the best team, and active seasons use the ten-match rule.

A chart card's controls are **Measure** (the subject picker), then a
**Chart** setting, **Ranking | Scatter** (`team-seasons-display=ranking|scatter`),
then **Rank by** and the Exclude penalties switch; the values table sits below
the card. Chart draws the same team-seasons another way, kept in the card
rather than a third row of tabs. Both displays show the same
eligible population. Scatter plots expected per-match values on
x against actual on y, with equal numeric axes and a labelled dashed parity
diagonal. Points uses fixed 0–3 axes; goals measures fit both series with round
bounds, including negatives for differential. Rank by is hidden and ignored in
Scatter, even when carried in the URL. Measure and goals' Penalties still apply.
The table uses actual ranks in Scatter; its sort and order are shared with Ranking.

Each complete team-season is a plain dot; in-progress seasons are hollow.
Click or tap a dot, or use arrow keys followed by Enter, to show the logo, team,
season and the chosen measure's Actual, Expected and Gap below the plot.
Coincident dots list every team-season at that point. Identification does not
change the URL and clears on reload, Back/Forward or a control/display change;
Escape or empty plot space also clears it. There is no detail panel or default
highlight. A coverage count beside the plot reports rows without the chosen
measure's expected data; their actual values remain in the table. For goals
allowed, above the diagonal means more goals allowed than expected. Without
JavaScript, Scatter falls back to the same table and GET controls.

The table is a `<details>` disclosure, collapsed by default, whose summary is
"Table: all N team-seasons". N counts every eligible row for the current measure
and basis, including rows missing expected values. A sort or order parameter
opens it, matching Parity. Columns are Rank, Team (logo and text), Season,
Matches and the current measure's Actual, Expected and Gap. Only the column
headers are links; sorting keeps unrankable rows last in either direction.

| Parameter | Values | Default |
|---|---|---|
| `team-seasons-display` | `ranking`, `scatter` | `ranking` (omitted from links) |
| `team-seasons-measure` | `points`, `for`, `against`, `difference`, `won-from-behind`, `dropped-from-ahead` | `points` |
| `team-seasons-rank-by` | `actual`, `expected`, `gap` | `actual` |
| `team-seasons-sort` | `rank`, `team`, `season`, `played`, `actual`, `expected`, `gap` | `rank` |
| `team-seasons-order` | `asc`, `desc` | `asc` |
| `penalties` | `include`, `exclude` (goals measures only) | `include` |

The sort keys refer to the current measure. Controls, basis and sorting switch in place
from the same payload (which includes logo URLs), with no data request, and
restore through reload and Back/Forward. Without script the page's bars and
collapsed table show the default ranking.

For goals measures, `penalties=exclude` switches to non-penalty goals and npxG
through `basisText`, including `incomplete_non_penalty_data` season eligibility.
For Points the checkbox is absent and penalties never change values or the
population. A carried `exclude` is accepted and ignored without a note.
Changing measure drops stale penalties from forms and links. The scatter remains
a follow-up.

### Matches

`/explore/matches` ranks single regular-season matches. **Measure** is its subject picker:

- **Biggest xG edge without a win**, the default: the matches that the team with more xG drew
  or lost, by its xG margin. Draws and losses share the list. A match whose teams had the
  same xG isn't in it.
- **Biggest xG edge**: the xG margin, whatever the result.
- **Most xG**: both teams' xG.
- **Biggest wins**: goal margin, then the winner's goals.
- **Most goals**: both teams' goals.
- **Points vs xPoints**: how far one team's points were from ASA's own xPoints for it, above
  or below. A match is there once, for the team that was further away, or the one above its
  xPoints if both were as far. The two teams' xPoints add up to between 2 and 3, so in a win
  that's the winner, and in a draw it's the team with more xPoints, whose gap is negative.

Season is All seasons by default, then each season that Compare teams has, newest first.
Tied matches, by their unrounded values, share a rank, and the newest comes first. A
measure leaves out a match without the xG or xPoints that it needs, and a note counts those
of the chosen season. A list
without a match says so.

The first measure is the one that brings out unusual draws. A draw is at most 2 points from
xPoints, and a win can be 3, so wins fill a list by that distance. Big wins fill one by the
distance between goal margin and xG margin.

**Exclude penalties** changes the three measures of xG to npxG. Results stay official, and a
note says so. The others use official scores and points, so they hide the switch.

The chart lists the first ten matches, one to a row, with the home team first and a link to
the match's page. For an xG edge, text names the team with more xG, whether it won, drew, or lost,
and its margin. For Most xG, it gives the total. Under it, a track joins the two teams' xG, and a key below the track labels each
number with its team and mark: filled for the team with more, and hollow for the other. Both
are purple because both are expected. Every row has the same scale, from 0 to the first whole number that
holds the list's most xG. For Points vs xPoints, the track is from 0 to 3, and
joins the team's xPoints (a purple diamond) to its points (a teal circle), with a legend.
The goals measures need only the labeled value. The closed
table of every ranked match has each team's xPoints and xG in columns of their own.

`rank` in [`matches.rs`](../publisher/src/build/explore/matches.rs) ranks the default list
for the page, and every measure but Points vs xPoints for [match pages](forecast-lab-guide.md#match-page).
`rankMatches` in `matches.js` ranks any measure, season, and basis by the same rules, from the
match list (`matches`). The page has the first ten matches and leaves out the table,
which `matches.js` draws when it's opened. A result then changes the page only if it changes
those ten, the count of matches without xG, or the seasons.

| Parameter | Values | Default |
|---|---|---|
| `matches-measure` | `edge`, `any-edge`, `xg`, `wins`, `goals`, `points` | `edge` |
| `matches-season` | `all`, or a season | `all` |

## Compare teams

`/explore` (Compare teams) compares every team's actual and expected values in one season.

| Parameter | Values | Default |
|---|---|---|
| `season` | Catalog year | Newest eligible season |
| `measure` | `for`, `against`, `difference`, `points` | `difference` |
| `units` | `per-match`, `total` | `per-match` |
| `display` | `chart`, `gap`, `scatter`, `quadrant`, `passes`, `table` | `chart` |
| `team-sort` | `name`, `played`, or `<measure>-actual\|expected\|gap` | `difference-gap` |
| `team-order` | `asc`, `desc` | `desc` |
| `quadrant-data` | `goals`, `xg`, `both` | `goals` |
| `passes-show` | `share`, `final-third`, `completion` | `share` |
| `passes-data` | `xg`, `allowed` | `xg` |

Gap always means actual − expected. Each team needs xG for every one of its
played matches to show xG and goal gaps, and xPoints for every match to show
xPoints and the points gap; another team's gaps never hide its values. Teams
without coverage sort last in both directions, appear last with an
`xG incomplete` or `xPoints incomplete` label on the gap chart, and are named in a
note on the scatter plots.

When `measure=points` selects a points-only chart (Actual vs expected, Gap to
expected or Outlier plot), the Exclude penalties checkbox and points note are absent.
A carried `penalties=exclude` is ignored and dropped from the generated URL,
forms and links. Table and Scored vs allowed are mixed views and retain the
control and the points note when the basis is excluded.

Season is the only select above the chart. A chart card holds **Compare**
(hidden for Table, Scored vs allowed, and Passing), **Show** (Scored vs allowed and
Passing, each with its own), **Compare with** (Passing only), and **Values** (hidden for Passing)
segmented controls, then switches: Exclude penalties and, on the Outlier plot, Scored vs
allowed, and Passing, **Team logos** (overlapping logos are
hidden). The units and points notes, the chart and the table sit inside the
card. The display row stays as navigation, since those are the group's views.

- **Gap to expected** ranks teams by gap, favorable first: positive for goals
  scored, differential and points; negative for goals allowed. Teal is above
  expected and purple below.
- **Outlier plot** puts expected on x and actual on y with equal axes and a
  parity diagonal. Clicking a point pins its details below the plot.
- **Scored vs allowed** plots scored against allowed, with the allowed axis
  reversed so up and right are better. Dividers mark the league average:
  per-match averages divide summed totals by summed appearances, so uneven
  played counts weight correctly. The xG average uses fully covered teams.
- **Passing** plots each team's share of passes, [share of final-third
  passes](#share-of-final-third-passes), or [pass completion](#pass-completion) against its xG
  or its xG allowed, per match, with the xG allowed axis reversed so up is better. Dashed lines
  mark half of the passes, or the league's pass completion, and the average xG. Below it, every
  team is ranked by the one shown, beside the other two and both xG columns. A second table has
  where each team's own passes started, by third of the field, and how many it completed from
  there. The page makes no claim that more or better passing wins matches.

### Share of passes

A team's share of passes is the passes it tried, completed or not, out of both teams' in its
matches: the two teams of one match always add up to 100%. It sums the passes of the whole
season before dividing, so a match with more passes counts for more. It counts passes tried
and not time on the ball, so never call it possession.

The counts are ASA's, from [its pass data](asa-source-data.md#passes). A team has a share
only when every match it played has both teams' counts, as with xG, and is
"Unavailable" otherwise. Penalties don't change it, nor do the units: a total of shares
means nothing, so Rankings shows the same share under Per match and Totals.
`TeamScoring::share_of_passes` in
[`archive.rs`](../publisher/src/build/explore/archive.rs) works it out. Compare teams,
Rankings, Season by season, and Match by match show it.

### Share of final-third passes

The same share, counting only the passes that started in each team's final third, the third
it attacks. Within a season, from 2016 to 2026, it goes with xG much more than the share of
all passes does: the correlation with xG is 0.57 instead of 0.21, and with xG allowed −0.60
instead of −0.34.

### Pass completion

The passes a team completed, out of those it tried. It counts every pass alike, so short and
safe passes raise it, which the page says. Within a season it has almost no correlation with
xG (−0.03), and the league's rose from 69% in 2016 to 77% in 2026, so compare it only within a
season.

Both need every match's passes by third, and are "Unavailable" otherwise, though the share of
all passes may not be: matches kept before the site asked for thirds have only the whole
until they are asked for again. Compare teams,
Rankings, and Season by season show both, and a [match's
page](forecast-lab-guide.md#match-page) has its own. Match by match has neither.

Plot sizing, point radii and logo placement are pure functions in
`publisher/web/explore/geometry.js`, tested by `e2e/tests/geometry.spec.ts`.
Change geometry there, not in the views' modules.

## Team profile

The team picker lists ASA team IDs with eligible results across the archive,
using each ID's newest name; headings and opponents use names from the selected
season. The default is Portland Thorns FC (`Pk5LeeNqOW`), the site owner's team,
falling back to the first team by name. Team choices always follow the all-shots
archive, so excluding penalties keeps the same identities even when that basis
has no eligible season for a club. A team with no results in the selected
season stays selected with an empty state.

### Rankings

`/explore/rankings` ranks one team's goals scored, goals allowed, goal
differential, xG, xG allowed, xG differential, [share of passes](#share-of-passes), [share of
final-third passes](#share-of-final-third-passes) and [pass completion](#pass-completion) among every eligible team in the season, using `season` and `units`. Lower is better for the two allowed
stats. Ties share competition rank (1 + the number of strictly better values),
and later ranks skip places. League xG ranks are withheld for everyone if any
team's xG coverage is incomplete, and ranks by any of the three about passes if any team's are;
goal ranks remain. Season and Team selects
come first, then the team name and status line, then a card holding a
**Values** segmented control (Per match, Totals), the Exclude penalties switch
and the rank cards. The options stay visible when the team has no results.
Each stat's card shows its rank ("Tied 4th of 16"), value and a marker on a
track. Small muted labels under every track name its ends, "1st" at the left
and the season's last place ("16th") at the right, on every card because cards
stack on phones. The rank text carries the meaning, so the page adds no tie
explanation.

Match pages compare both teams with the same ranking rules, as of kickoff; see
[the forecast guide](forecast-lab-guide.md#match-page).

### Match by match

`/explore/match-by-match` follows one team's played matches in a season.

| Parameter | Values | Default |
|---|---|---|
| `trend-view` | `balance` (Scoring balance), `compare` (Goals vs xG), `difference` (Margins), `points` (Points vs xPoints), `relative` (Benchmarks), `comebacks` (Comebacks and leads), `passes` (Share of passes) | `balance` |
| `smoothing` | `none`, `3`, `5`, `10` (N-match rolling average), on every chart except Comebacks and leads and Share of passes | `5` |
| `comebacks-smoothing`, `passes-smoothing` | the same, on Comebacks and leads, and on Share of passes | `none` |
| `trend-sort` | `match`, `venue`, `result`, `goal-margin`, `xg-margin`, `points-gap`, `won-from-behind`, `dropped-from-ahead`, `share-of-passes`, `scored-gap`, `allowed-gap`, `adjusted-goals-for`, `adjusted-goals-against`, `adjusted-xg-for`, `adjusted-xg-against`, `adjusted-points`, `adjusted-xpoints` (derived columns depend on the chart and the opponent adjustment) | `match` |
| `trend-order` | `asc`, `desc` | `asc` |
| `average-series` | `goals`, `xg`, `points`, `xpoints` (Benchmarks) | `goals` |
| `average-reference` | `team`, `league`, `playoff`, `top-four`, `shield`, `best` | `league` |
| `opponents` | `adjusted` (Scoring balance, Margins and Points vs xPoints) | absent (official values) |

The section has a visually hidden “Match by match” heading. Season and Team
selects come first; the team name follows, with a status line such as “2026
regular season · In progress · 27 played”. The status line appends “·
non-penalty” and “· adjusted for opponents”, emphasized, while those switches
are on, so the chart's basis shows without reading the controls.

Everything that changes how the chart is drawn sits in the **chart
card** above it. The chart choice picks a view of the same matches, kept in
the card as a segmented control rather than a third row of tabs. It
heads the card without a visible label, since its options name themselves; its
legend, “Chart”, is visually hidden. A rule separates it from the options row
below, where every other segmented control has a small muted label above it.
**Smoothing** offers None, 3, 5 or 10 (each number's accessible name is
“N-match average”). A divider spanning the row's full height sets off a column
of switches, one per line and bottom-aligned with the controls: Exclude
penalties and, where offered, Adjust for opponents. Benchmarks adds a labeled **Show** segmented control (Goals, xG,
Points, xPoints) before Smoothing, since it picks the data drawn. Its Benchmark
choice sits in the chart's legend instead, beside the line it draws: a dotted
“Team average” key, then “Compared with [League average ▾]” keyed in the shown
series' color. At phone width the legend's select shrinks to fit. Segments are radio groups, so arrow keys move between them. The card's
controls sit outside the form and join it through the `form` attribute; they
apply immediately. At
phone width the Chart segments wrap inside the card. The note
above the chart says only what the controls and panel titles do not: the
rolling window (“Each point averages the last 5 matches, including that one.”),
Benchmarks' reference lines (plus “Expected means use available matches.”
when the selected expected series has gaps), the xPoints definition on Points
vs xPoints, and the opponent adjustment's method. The status line, not the
note, states the penalties basis. With none of these,
the note is hidden. Unsmoothed panel titles carry no “Each match” suffix;
rolling titles end in “· N-match average”. Direction notes state only the
above-zero or upward meaning, in sentence case (for example “Up: win · Zero:
draw · Down: loss”).

Scoring balance always shows both Goals and xG. A carried `series` parameter
belongs to Season by season and is ignored here; it stays in the form and links
so switching views restores that selection. Benchmarks defaults to Goals even
when a saved URL carries `series=xg`; set `average-series=xg` to select xG.

Matches are numbered by kickoff instant (`fixtures.ParseKickoff` handles both
RFC 3339 and ASA timestamps), with match ID breaking ties; a missing kickoff
sorts last with a warning.

Every chart's tooltip and keyboard description starts with the match number,
venue-local date, venue, opponent, official score and result (Win, Draw or Loss).
The result follows the official score even when penalties are excluded.

With smoothing off, Scoring balance, Goals vs xG, Margins, Points vs
xPoints, Comebacks and leads, and Share of passes draw each opponent's logo under every panel's plot, centered on its
slot, with the match numbers below the logos. Rolling
charts and Benchmarks have no logos, since a rolling point spans several
opponents. Each match carries `opponentId`, and the logo comes from that
team's record in the same season payload, so the URL is not repeated per
match. The row appears only when every slot is at least about 16px wide
(logos up to 20px); narrower charts, such as on phones, keep the plain axis
rather than thinning logos, and the choice is remade on resize. Each chart
grows by the row's height so its plot keeps its height. Logos are decorative and not inspectable, because inspection already
names the opponent; one that fails to load leaves its slot blank. Logos and
match numbers are drawn before the tooltip, so a tooltip always covers them. Head to head
uses the same bar chart without logos.

A rolling average includes the current match and resets each season. Until the
window fills it averages all matches so far (`min(played, window)`), drawn as a
dotted lead-in. The legend has no key for the lead-in; the dotting and the
tooltip's window description explain it. An xG or xPoints average needs every observation in its exact
window, so missing expected data breaks that line until it leaves the window;
it is never interpolated.

The match table (**Table: all N matches**) always shows individual matches, whatever the chart
or smoothing selection: Match, Date (venue local), Venue, Opponent, official
Score, Result, Points, xG for, xG against and xPoints. Excluding penalties adds
Non-penalty goals and changes xG to npxG, following the selected basis; official
scores, results and points retain penalties. Missing values say `Unavailable`.
Margins adds per-match Goal margin and xG margin; Goals vs xG adds Goals − xG
and Goals allowed − xG allowed; Points vs xPoints adds Points − xPoints;
Comebacks and leads adds Won from behind and Dropped from ahead; Share of passes adds its
share.
The opponent adjustment adds its own columns, described below.
Scoring balance and Benchmarks add no derived columns. With smoothing on, the
chart's rolling-average columns follow all per-match columns, labeled with the
window. The caption describes the trailing window and its expanding lead-in.

Sorting works for Match (played order), Venue,
Result (ordered by points) and the selected chart's derived columns. They use
exact values before display rounding, with newest-first ties. Undated matches
stay last, and unavailable values follow available ones in either direction.
`trend-sort` and `trend-order` keep the sort in history state. Sorting never changes the
chronological chart or the population used for rolling averages. Smoothing
changes retain the sort. Switching charts retains shared sorts; a derived sort
that no longer exists falls back to match order and drops both sort parameters
from the URL. The native `<details>` opens
when either parameter is present and is otherwise closed. The table scrolls
inside its container on phones, with a scroll hint. The browser renderer also
falls back to played order if restored history names a column absent from the
current chart, keeping the sort indicator and form controls consistent.

Except for the points gap bars, Comebacks and leads, and Share of passes, described below, each chart's y axis is round
and labels its own ticks (`trendAxis` in `geometry.js`), rather than leaving tick choice to Chart.js, which
thins ticks on these short panels: a 1, 2, 2.5 or 5 step, two or three ticks
each side of zero for symmetric bar charts and rolling Margins (two to four
above zero otherwise), ending on a tick at least 15% beyond the largest value. Whole-number data, such as
per-match goals, keep whole-number steps; labels carry only the decimals the
step needs.

**Scoring balance** (`trend-view=balance`) always shows Goals and xG. With
smoothing off (`smoothing=none`), both panels use mirrored bars in the same
match slot: scored up from zero, allowed down. The notes read “Up: scored ·
Down: allowed” and “Up: xG for · Down: xG allowed”. Both bars use the match's
venue encoding: home solid blue (`#1F6FA8`), away orange (`#CF7424`) stripes on
paper with an orange outline. Direction distinguishes scored from allowed.
The panels share one symmetric rounded `marginAxis`, sized to the largest
scored or allowed value in either panel, with at least 15% headroom. Tick labels
show absolute counts on both sides of zero. Missing xG leaves an empty slot;
both panels remain visible even if every xG value is unavailable. Excluding
penalties uses non-penalty goals and npxG.

The same All / Home / Away tiles as Margins show W–D–L, points per match,
goals for–against, xG for–against, matches and coverage. Tiles appear only with
smoothing off; Home and Away swatches are the venue legend. With penalties
excluded, the official-result note also applies. Each slot is one inspectable
mark covering both bars: tooltip and keyboard content include the match,
official score and result, xG for and xG against, plus non-penalty goals when
selected. Rolling Scoring balance keeps its scored and allowed lines.

**Goals vs xG** (`trend-view=compare`) keeps its two Scored and Allowed
line panels in rolling mode. With smoothing off (`smoothing=none`), it shows
two gap-bar panels: **Scored · Goals − xG** and **Allowed · Goals allowed − xG
allowed**. Above zero means more scored than xG in Scored, and more conceded
than xG allowed in Allowed; each panel states its direction. Both share one
symmetric rounded axis with at least 15% headroom, sized to the largest gap
across both panels using `marginAxis`. Home is solid blue and away striped
orange, using the same venue helper as Head to head and Points vs xPoints.
Missing xG or a missing penalty split retains its chronological slot with no
bar; zero remains a short mark. Penalties excluded compares non-penalty goals
with npxG.

Three equal All / Home / Away tiles above the panels show both sides, each as
a heading, totals and gap on their own lines (for example “Scored”, “45 vs
42.35 xG”, “2.65 above”), so narrow tiles wrap between those parts rather than
inside them. There is no netted headline. Home and Away swatches are the
venue legend. Coverage appears only when incomplete. Headings stay “Scored” and
“Allowed” when penalties are excluded; the npxG value and panel titles carry
the basis. Incomplete xG withholds its
total and gap; incomplete penalty splits withhold the non-penalty goal total
and state split coverage. Gaps smaller than 0.005 in magnitude read “matched
expected”, consistent with the signed table and tooltip precision. Empty venues
show only “No matches” (“No meetings” in Head to head), without coverage lines.
These tiles appear only with smoothing off. Tooltips and keyboard descriptions
include the match, official score, selected-basis goals, xG and signed gaps at
both ends.

With smoothing off, **Margins** (`trend-view=difference&smoothing=none`)
uses the same two bar panels and All / Home / Away record tiles as Head to
head. The tiles summarize the selected team's season and appear only in
unsmoothed mode. The goal and xG panels share a symmetric rounded scale,
venue patterns, match slots, and the full match description for tooltips and
keyboard inspection. Missing xG leaves an empty slot. Rolling Margins keeps
two lines and uses “Margins · N-match average”, with a “Margin per match”
axis; it has no venue tiles. When penalties
are excluded, the unsmoothed tiles carry
“W–D–L and points use official results, including penalties.”

**Comebacks and leads** (`trend-view=comebacks`) shows
[points won from behind and dropped from ahead](../GLOSSARY.md). It describes what
happened and doesn't predict, so no text calls a team good at either. With smoothing off,
each match has a bar up for points won and a bar down for points dropped, in its venue's
encoding, on a fixed scale of 3 each way. A small gray dot marks a deficit or a lead that
changed no points: above the zero line if the team trailed and lost, and below it if the team
led and won. So only a match in which nobody led, or whose goals aren't known, has no mark. The All / Home / Away tiles show both totals and how many matches the team trailed
and led in. Smoothed, each has a line, on a fixed scale from 0 to 3. Tooltips and keyboard
descriptions say what happened, such as “Fell behind, then won: 3 points won from behind”.

It opens unsmoothed, since only that shows each match, and keeps its own smoothing in
`comebacks-smoothing`: switching charts changes neither its smoothing nor the others', and
a link has only the one in use. Exclude penalties and Adjust for opponents are hidden and
don't affect it.

Who led comes from the order of a match's goals, which
[`goals.rs`](../publisher/src/goals.rs) works out from its shots. Each match in the shared
list has `led`: whether each side was ahead at any time, home first. A match without shots,
or with shots that don't add up to its score, has no `led`. It leaves a gap, a warning above
the chart names it, and the tiles say that they are incomplete. An average that would
include it is a gap too.

**Share of passes** (`trend-view=passes`) shows [the team's share](#share-of-passes) of
each match's passes. With smoothing off, each match has a bar from a line at 50%: up if the
team tried more passes than its opponent, and down if it tried fewer, in its venue's
encoding. The scale is 20% to 80% for every team and season (`shareAxis`), so they compare
at a glance; no match since 2016 is outside it. The All / Home / Away tiles show the share of
those matches' passes, and in how many the team tried more. Smoothed, it's a line on the same
scale. Each point adds up the window's passes before dividing, as for a season, so it isn't
an average of the matches' shares, and its title says “· N matches”. Tooltips and keyboard
descriptions have the share and both teams' passes.

Like Comebacks and leads, it opens unsmoothed and keeps its own smoothing, in
`passes-smoothing`, and Exclude penalties and Adjust for opponents are hidden. There is no
xG beside it: within a season, a team's share says little about its xG or its results. The
counts are `passes` on each match in the shared list, home first. A match without them leaves
a gap, a warning above the chart names it, and the tiles say that they are incomplete.

**Adjust for opponents** is a switch in the chart card on Scoring
balance, Margins and Points vs xPoints. It answers whether a run of scoring, or
a points haul, came only from facing weak opponents. Checked adds `opponents=adjusted`; unchecked carries no
choice.
`explore.js` switches it in place.
Goals vs xG, Benchmarks, Comebacks and leads, and Share of passes hide it, as does a season without
xG; there a carried value is ignored but kept, as `series` is. The view
registry's `opponentAdjustment` rule decides where it appears, for both the page
and the browser.

Each completed match carries two factors and an expected-points baseline for
each team (`opponents` on the shared match, home side first), from `opponents` in
[`forecast_models.rs`](../engine/src/forecast_models.rs). They use the forecast model
xG Poisson (schedule load) as written: xG attack and defense ratings
shrunk with eight prior matches, league home and away rates from the current
and two previous regular seasons, the schedule-load shift and the rate clamp.
An average team (attack = defense = 1) takes the judged team's place:

- scored factor = the average team's expected goals against that opponent's
  defense, at that venue and schedule load, ÷ the league rate;
- allowed factor = the opponent's expected goals against the average team, the
  same way, ÷ the league rate.

The model's league rate pools the two previous seasons, so in a season that
scores more or less than they did, every defense would look weaker or stronger
than average and every team's values would shrink or grow alike. Each season's
factors are therefore divided by their mean over every team's completed
matches, scored and allowed separately, so both average 1: the average opponent
is that season's. Ratios between matches, including the venue effect, are
unchanged.

Goals for and xG for are divided by the scored factor, goals against and xG
against by the allowed factor, and the adjusted margin is their difference.
Ratings use every completed match of the season (hindsight), so earlier bars
can shift slightly as the season goes on. The judged match is left out of its
own ratings and of the league venue rates, so a dominant result cannot raise
its own baseline; only the season-wide normalizing divisor includes it. Only matches with xG contribute; a match without a kickoff
has no schedule-load term. Zero stays zero: a goalless match or clean sheet
earns no credit for the opponent's strength. Both scoring bases use the same
factors (from full xG); excluding penalties changes only the values divided,
non-penalty goals and npxG. See [ADR 0001](adr/0001-opponent-adjustment.md).

Points and xPoints shift rather than divide, since 0, 1 or 3 points divided by
a factor do not read naturally. The same clamped rates that give the factors
give an average team's expected points in the match, 3 × P(win) + P(draw)
under independent Poisson scores. The season's average match takes the mean of
that over every team's completed matches (`averagePoints` on the season's
`opponents`). Adjusted points = points − (the match's expected points − the
season's average), and xPoints shift the same way. A win at a strong opponent
can exceed 3 and a loss to a weak one can fall below 0. Across the league,
adjusted points total the official points. See
[ADR 0002](adr/0002-opponent-adjusted-points.md).

When checked, the chart shapes stay the same: unsmoothed Scoring balance keeps
its mirrored bars and Margins its two bar panels, with titles such as “Adjusted
goals” and “Adjusted goal margin”. An adjusted goal margin can differ in sign
from the result, so its direction note reads “Zero: level”. Rolling lines
average adjusted values with the usual window and lead-in, labeled “Adjusted goals scored” and so on; rolling
panel titles take the same prefix (“Adjusted margins · 5-match average”), and
the legend names the adjusted series (“Adjusted goals”, “Adjusted xG”) instead
of “Actual”. Wherever
the switch shows, checked or not, the note includes “Adjust for opponents
rescales values to an average opponent at a neutral venue with even rest.”
and, when the season's xG coverage is incomplete, for example “Opponent ratings
use 231 of 232 matches with xG.” Keeping that text while unchecked means
toggling never changes the note's length, so the chart stays put. Adjusted goals stay fully available; adjusted
xG has gaps only where that match's own xG is missing.

Toggling the switch never moves the chart: the note and tiles keep the same
lines either way, so a chart can be compared with and without the adjustment
in place. With smoothing off, the tiles total adjusted goals and xG in the
official lines' wording (for example “46.12–39.85 goals” and “43.40–40.95
xG”); the status line and panel titles say they are adjusted. W–D–L and points
per match stay official, under the note “W–D–L and points use official
results.” (with “, including penalties” when penalties are excluded), which
shows wherever the switch does, checked or not. The match table
keeps its official columns and adds Adjusted goals for, Adjusted goals against,
Adjusted xG for and Adjusted xG against, sortable like the other derived
columns (descending first); with smoothing on, the rolling columns average
adjusted values. Tooltips and keyboard descriptions show each official value
beside its adjusted value (for example “Goals for: 4 · adjusted 2.81”), then
both factors:
“Opponent defense × venue × rest” (scored) and “Opponent attack × venue ×
rest” (allowed).

On Points vs xPoints the same shift moves points and xPoints, so points −
xPoints cannot show it. With smoothing off, the checkbox moves the Points and
xPoints bars, retitled **Adjusted points** and **Adjusted xPoints**, and leaves
the Points − xPoints panel as it was. Rolling mode keeps its two lines,
averaging adjusted values under “Adjusted points vs xPoints · N-match average”
with “Adjusted points” and “Adjusted xPoints” legend keys. Each tile keeps its lines
and totals adjusted values in place (for example “43.90 vs 39.96 xPoints”);
the gap matches the official one, since the same shift moves both. The match table
adds Adjusted points and Adjusted xPoints instead of the adjusted goal
columns, and keeps Points − xPoints. Tooltips and keyboard descriptions show
“Points: 3 · adjusted 3.34”, “xPoints: 0.82 · adjusted 1.16”, then “Average
team's expected points: 1.04 (season average 1.38)”. Results, W–D–L and the
tiles on other charts stay official.

**Points vs xPoints** with Smoothing set to None (`trend-view=points&smoothing=none`)
draws three bar panels, one bar per match, using the shared Head to head chart
and its venue encoding: **Points** (“Up: more points”), **xPoints** (“Up: more
xPoints”) and **points − xPoints**. The panels are the same with Adjust for
opponents on or off, so the switch visibly moves the first two. Points and
xPoints share an axis fixed at −1 to 4 with a tick at every whole point, so
official values (0 to 3) and adjusted ones (which can pass 0 or 3) keep one
scale; a value beyond it widens the axis to the next whole point
(`pointsBarAxis`). Their tooltips give the match, official score, points and
xPoints. Points − xPoints keeps its own axis, fixed at −3 to +3 across teams,
seasons and both views, with a signed tick at every whole point. Missing xPoints keeps an empty chronological slot,
never a zero bar. If every match lacks xPoints, the chart is replaced by
“No xPoints is available for these matches.” The panel title is “Points −
xPoints”, with “Above zero: more points than xPoints.” The tooltip
and keyboard description include the match, official score, points, xPoints
and signed difference. A win cannot fall below zero, a loss cannot rise above
zero, and draws can fall either way, because xPoints is between 0 and 3.
This points-only view has no Penalties control or points note; Exclude
penalties stays in history state while it is shown.

Three equal All / Home / Away tiles show points vs xPoints totals and the gap as
above or below expected. “N of M matches” coverage appears only when xPoints
is incomplete.
Home is solid blue (`#1F6FA8`); away is orange (`#CF7424`) diagonal stripes on
paper with a thin orange outline. Swatches on the Home and Away tiles form the
venue legend. An incomplete xPoints population says `xPoints incomplete`, keeps
actual points, and withholds the expected total and gap.
A venue with no appearances says “No matches” (“No meetings” in Head to head),
with zero coverage rather than an incomplete-data warning.

Rolling mode retains two lines for points pace vs xPoints pace and titles the
panel “Points vs xPoints · N-match average”. Venue tiles appear only with
smoothing off.

**Benchmarks** keep original units and draw horizontal reference means for the
season: the team's own mean, plus one comparison.

- League average weights every eligible team, including the selected one, by
  match appearances.
- Playoff-team and Home playoff averages use the season's rules: the playoffs
  place threshold (four, six or eight) and the home playoff game place
  threshold (two in 2016–2019, four from 2021). The Home playoff average keeps
  the `top-four` link value. Completed seasons take membership from final total-points
  standings; a tie across the cut withholds the comparison, because that view does not
  reconcile historical official record adjustments.
- Shield winner is one team; Best team is the best full-season per-match mean
  for the chosen metric (lowest for Allowed), keeping tied holders, and needs
  complete expected coverage for every team.
- Active seasons label groups as projected. Membership comes from the default
  forecast model's baseline run (projected final points; Shield favorite by
  highest probability, keeping ties), the same run that the forecast's page has.
  Means still use recorded matches. When no forecast is available, the
  comparison is unavailable rather than falling back to current standings.

The chart labels each reference line with its value, and the tooltip names the
teams behind Shield winner and Best team. There is no separate disclosure of
reference values, coverage counts or group members; when the selected
comparison is unavailable for a series, the note above the chart says why.

When Benchmarks shows Points or xPoints (`average-series=points|xpoints`), the
view is points-only and hides Penalties. Carried exclusions are ignored and
removed from generated links and forms. Goals and xG benchmarks retain the
control.

#### Venue-local dates

Match dates show the venue's local calendar day, never the browser's. The zone comes from
the first of these that has one
([`venues.rs`](../publisher/src/venues.rs)):

1. The list of stadiums whose zones we have checked, by ASA's stadium ID.
2. The state that ASA says the stadium is in. In a state with two zones, it is the one
   that most people there have.
3. The zone where the home team has played most of its regular-season home matches.

Without the list, the other two would have given the right date for 1,390 of the
1,422 regular-season matches from 2016 to 2026, and none for the other 32: ASA
doesn't say where Boston Breakers' or Western New York Flash's only stadiums are.

The log asks for a check of a zone from a state with two, or from the home team, until the
stadium is on the list. If nothing gives a zone, the match shows
`Venue date unavailable`, while its kickoff instant still orders matches. The unavailable venue-date notice concerns
the stadium time zone only: every match retains ASA’s Home/Away designation
and stays in that venue tile, so All equals Home plus Away.

The catalog covers all 49 entries from the
[ASA NWSL stadia endpoint](https://app.americansocceranalysis.com/api/v1/nwsl/stadia)
as checked on 2026-10-01. Entries without geographic fields were confirmed from
official sources:
[Harvard's Jordan Field](https://gocrimson.com/sports/2026/6/18/know-before-you-go.aspx),
[Chicago's Northwestern match notes](https://chicagostars.com/assets/2026/03/RS-M01-LA-vs-CHI-Match-Notes.pdf),
[Seattle's Memorial Stadium history](https://www.reignfc.com/news/letter-njx5x),
[Fullerton's Titan Stadium](https://fullertontitans.com/sports/2023/8/3/athletics-titan-stadium.aspx),
[Osceola Heritage Park](https://www.osceola.org/Community/Parks-and-Public-Lands/Park-Hours-Rules-and-Reservations)
and [Denver's venues](https://www.denversummitfc.com/venues/). Two matches
missing a stadium ID are mapped to Inter&Co Stadium from match reports:
`Xj5YPveRMb` ([May 8, 2026](https://www.orlandocitysc.com/pride/news/match-report-barbra-banda-scores-late-game-winner-as-pride-beat-the-courage-1-0))
and `KXMeXv6vQ6` ([August 7, 2026](https://www.orlandocitysc.com/pride/news/match-report-orlando-pride-fall-3-1-to-racing-louisville-fc)).
A source stadium ID always wins over a correction. Add mappings only with
verified location evidence.

As of 2026-12-25, one announced venue for 2027 isn't on the list: Austin's
[Q2 Stadium](https://www.nwslsoccer.com/news/national-womens-soccer-league-announces-2027-season-schedule),
which has the Challenge Cup on February 6. ASA doesn't list it yet, so it has no ID to add.


### Season by season

`/explore/season-by-season` shows one team's per-match goals, xG, points and xPoints for
every eligible season, reusing Compare teams' rates and coverage.

| Parameter | Values | Default |
|---|---|---|
| `team` | ASA team ID | Portland Thorns FC |
| `measure` | `for`, `against`, `difference`, `points`, `share` | `difference` |
| `series` | `goals`, `xg`, `both` | `both` |
| `context` | `on`, `off` (league context) | `off` |
| `history-sort` | `season`, `played`, `share`, or `<measure>-actual\|expected` | `season` |
| `history-order` | `asc`, `desc` | `desc` |

The chart is chronological with gaps for missing years, and its axis ends on a
labeled gridline, with equal steps (`steppedAxis`). The table sits in a
**Table: all N seasons** disclosure below the chart card, closed unless the URL
carries `history-sort` or `history-order`, like Match by match's match table. It sorts
from unrounded values, with unavailable values last and newest season first on ties.
With `measure=points`, the chart shows Points and/or xPoints only, so Penalties
is hidden and a carried exclusion is ignored and removed from generated links
and forms. Other measures retain the control and points note when applicable.
For Goals and xG, Team History still shows official points and xPoints beside
the selected scoring measure, so its points note remains visible when the
penalty basis is excluded.

Team is the only select above the chart. A chart card holds **Compare** (Goal
differential, Goals scored, Goals allowed, Points, Share of passes, Final-third passes, Pass
completion) and **Show** segmented
controls, then switches for League context and Exclude penalties. Show's
options name the measure's own series (Points and xPoints for Points). With `measure` as `share`,
`final-third`, or `completion`, the chart has one line, so Show is hidden and `series` is
left out of links, and Exclude penalties is hidden too. The
card's controls join the form through the `form` attribute. The units and points notes sit
inside the card below the options, so a note that appears with the penalties
basis never moves the controls.

League context adds, per season, every team's rate as a faint dot, so an
outlier is one isolated dot rather than a stretched range (an expected-value
season needs complete coverage for every team that season, or shows no dots).
The selected team's marks stay the only colored ones, and their tooltip leads
with the team's rank that season, such as "2026 · 4th of 12" or "Tied 4th of
12", then only the value and games played. Ranks compare unrounded values with
ties shared, in the same "Tied" form as Team rankings; lower values rank better
for Goals allowed. Each dot has its own tooltip with its team, rank, value and
games played; teams tied on a value share one dot, which lists them all, and
the selected team's own mark stands in for its dot. Tooltip titles mark an
in-progress season as on the team's marks. The team's marks reach farther and
win any overlap with a dot, so they stay easy to hit on a phone. Dots and the
playoff line are pointer and touch only: arrow keys step through the team's
marks and record lines, and the "League records and season context" details
list each season's rank, high and low (with all tied holders) and playoff
line. Dotted record lines from completed seasons only stay, labeled with the
archive start rather than claimed as all-time, so an in-progress season can be
compared with a record set years earlier.

With Compare set to Points and actual points shown, a short dashed tick marks
each season's playoff line, an experiment to review. It sits at the
per-match points midpoint between the last team in and the first team out,
using the plotted (earned) rates, so it always falls between those two teams'
dots even when awarded matches or deductions change official points. A
completed season takes both teams from the Thresholds view's Playoffs place
threshold, which follows the recorded qualifiers, official records and
resolved ties, so a points tie at the line (as in 2023) still gets a tick. An
in-progress season uses the current table until its place threshold is
settled. It shows no tick while a tiebreak at the line is unresolved, or while
teams are level on points there in a season the forecast doesn't serve, whose
table may omit official adjustments. Because
per-match points can order teams differently from the table when games played
differ, the tick sits between those two teams, not between ranks by rate. The
tick's tooltip and the details name both teams and the number of places, which
changed with the playoff format. The legend's Playoff line entry appears only
when at least one season has a tick. Goals, xG and xPoints series never get a
tick.

### Head to head

`/explore/head-to-head` follows two ASA team IDs across eligible regular seasons.
Team and Opponent are selects above the heading. Below the scope line a chart
card, as on Match by match, is headed by a **Chart** picker (Margins by
default, Goals vs xG, Points vs xPoints) with an Exclude penalties switch
below it (hidden for Points vs xPoints); the record tiles, charts and notes
sit inside the card. The picker and switch join the Opponent form through the
`form` attribute. The opponent list includes clubs met at
least once, each as "Name (N)", sorted by the ID's newest name, then ID. The
default is the most-met opponent, ties broken by newest name, then ID. A valid
never-met pair remains selected with "X and Y have not met in a regular-season
match." and a selected zero-meeting option. An unknown or same-as-team
opponent in the path is a 404.

The heading shows both clubs with decorative logos (`teamName` and
`clubLogoURL`); the Chart picker names the selected view, so the heading does
not repeat it. The scope line follows, for example “Regular season 2016–2026 ·
26 meetings · 2026 in progress”. Small samples show numbers without a
conclusion. Active-season meetings enter immediately, and the table marks
"season in progress". The table caption carries the ASA team-ID and home
designation caveat.

**Margins** combines goal margin (goals for − goals against) above xG margin
(xG for − xG against), one bar per meeting in two aligned panels. Both panels
share a symmetric rounded axis with 15% headroom and the same chronological
slots and year labels. Up means win, zero draw, down loss for goal margin;
for xG margin, up means more xG for, zero level, down more xG against.
Excluding penalties labels the goal panel “Non-penalty goal margin”, with
“Zero: level” below it. Missing xG or penalty splits keep their slot without a bar; zero has a
short visible mark.

Three equal All / Home / Away record tiles give official W–D–L, points per
match, selected-basis goals for–against, xG for–against and meetings (counts
and coverage say “meetings” here, “matches” in Match by match). Home and
Away swatches are the venue legend. Non-penalty goals say “np goals”, with
“N/M with split” for incomplete coverage. xG totals require every match;
incomplete coverage says “xG incomplete” and “xG N/M meetings” rather than
summing a partial population as a complete total. Official W–D–L and points
stay fixed when excluding penalties, with the explanatory note. xPoints totals
are available in Points vs xPoints.

**Goals vs xG** (`h2h-series=both`) uses the same
two gap-bar panels and All / Home / Away tiles as unsmoothed Match by match.
The panels are **Goals for − xG for** and **Goals against − xG against**.
Above zero means more scored than xG for, or more conceded than xG against;
each panel explains its direction. The shared symmetric rounded axis takes
the largest magnitude across both panels, and both retain identical
chronological slots and year placement. Missing xG or penalty splits leave
empty slots, never zero bars. Each venue tile gives both goals vs xG totals,
the separate above/below gaps, and meeting coverage only when incomplete. Incomplete populations
withhold their totals and gaps. There is no separate venue legend or netted
margin-gap chart. Points comparisons live in Points vs xPoints. The option
label stays “Goals vs xG” when penalties are excluded, while the panels,
tiles, tooltip and table use non-penalty wording.

**Points vs xPoints** (`h2h-series=points`) plots official points − ASA xPoints
per meeting with the shared gap bars and fixed −3 to +3 axis. Its All / Home /
Away tiles show the same totals, gap and coverage rule as Match by match, with
coverage counted in meetings. Swatches live on these tiles,
so there is no separate venue legend. Missing xPoints retains its slot without
a bar, independently of xG or penalty-split coverage. The tooltip, keyboard
description, no-JavaScript list and values table include points, xPoints and the
signed points − xPoints difference. The panel title reads “Points − xPoints”,
and the zero-line explanation matches the season chart. This view has no Penalties control or points note;
a carried penalties parameter has no effect.

Penalties affects goals and xG in the two goal views through
`basisText`. With exclusion, Margins states the smaller split-covered
population; Goals vs xG withholds incomplete totals and shows explicit split
coverage.
Charts use non-penalty goals and/or npxG on that basis. Meetings without a split retain their
slot and official result in the tooltip and table but have no non-penalty bar.
Points and xPoints use every meeting and never change. Meeting lists and official
W–D–L also never change. Both goal views show an xG missing-note whenever
coverage is incomplete. Goals vs xG has no xPoints missing-note or points/basis
note; Margins uses the official-results note.
Points vs xPoints has neither a penalty-split nor an xG coverage note.

[`head_to_head.rs`](../publisher/src/build/explore/head_to_head.rs) uses the all-shots
integrity checks, and does not apply the non-penalty season exclusion to the meetings.
Abandoned matches are excluded, and distinct ASA IDs
stay separate, with no franchise lineage inferred (including Utah's gap years).
Playoff and cup meetings are excluded.

All three views use kickoff-instant order, match ID breaking ties and undated
meetings last. Home meetings are solid blue (`#1F6FA8`); away meetings have
orange (`#CF7424`) diagonal stripes on paper (`#fbfcf8`) with a thin orange
outline: 1.5px stripes every 3.4px at 45 degrees. Zero values have a short mark.
Color and pattern jointly encode venue; hollow columns remain reserved for
in-progress seasons (Team-seasons and Goals − xG). The goal charts have a symmetric
round axis shared across both panels in both goal views, and points uses exactly ±3.
Years sit under their first meeting; overlapping intermediate labels are
skipped while first and last remain inside the plot. Up to forty columns fit
at 390px without page scrolling.

Hover, tap or keyboard focus shows the same transient tooltip and accessible
label: venue-local date, "season in progress" when applicable, venue,
opponent's season-specific name, official score and result. Non-penalty goals
are added when excluded. Margins includes goal margin, xG for, xG against
and xG margin. Goals vs xG includes selected-basis goals, xG for, xG against
and the two separate signed gaps, with `Unavailable` where missing. Hit
testing chooses the nearest slot
across the full plot height, including slots with missing values. Arrow keys,
Home and End move between meetings; Escape, blur or an outside tap dismisses
the tooltip. Pointer events queued before keyboard inspection cannot dismiss
it; a fresh hover or tap takes over. A click, a second tap on the same meeting, or
Enter opens the match's page. There is no pinned selection or detail
panel. `geometry.js` owns chart bounds, bar values, hit testing and
year-label placement, tested in
`e2e/tests/geometry.spec.ts`. Without JavaScript the chart is a chronological list
with the same basis and expected details, including a goal margin and xG margin
for every meeting in Margins, or both side gaps in Goals vs xG (with
`Unavailable` for missing observations). Date warnings and the ASA identity
and home-designation qualifications stay below the chart.

The values table is a native `<details>`, closed unless `h2h-sort` or
`h2h-order` is present, with summary "Table: all N meetings". Columns are Date,
Season, Venue, Opponent, official Score, Result and Points. Excluding penalties
adds Non-penalty goals. Both goal views add xG for and xG against. Margins
adds xG margin; Goals vs xG adds Goals for − xG for and Goals against − xG
against. Missing values say `Unavailable`. Text columns align left, with no logos. Each
Score links to the match's page. Sort links use kickoff order, venue, official result points or official
goal margin; ties use newest-first kickoff order and missing dates stay last.
Dates are venue-local, saying `Venue date unavailable`
rather than using UTC as a fallback. The table scrolls inside its own container
on narrow screens, with a scroll hint.

| Parameter | Values | Default |
|---|---|---|
| `team` | ASA team ID | Portland Thorns FC |
| `opponent` | Different recorded ASA team ID | Most-met opponent |
| `h2h-series` | `actual` (Margins), `both` (Goals vs xG), `points` | `actual` (omitted from URLs) |
| `h2h-sort` | `date`, `venue`, `result`, `margin` | `date` |
| `h2h-order` | `asc`, `desc` | `desc` |
| `penalties` | `include`, `exclude` (two goal views; ignored for points) | `include` |

The payload stores each match once with shared team identities and
season-specific names. It carries official scores, both scoring bases and
independent expected values; the browser derives either team's orientation,
records, expected totals and comparison totals. Margins keeps numeric totals and coverage counts separate
from display formatting. [`tiles.rs`](../publisher/src/build/explore/panels/tiles.rs) owns the page's formatting step;
`margins.js` owns the browser's equivalent numeric and formatting steps.
Browser tests compare every tile line and accessible W–D–L label with the page
as built, for complete xG, incomplete xG and a non-penalty missing-split population.

Tile calculation stays in the browser for in-place team, opponent and basis
changes. Precomputing formatted tiles for every oriented pair in both bases
would add a matrix that grows with the square of the team count to the bounded
match archive. Both renderers instead consume explicit per-match goal
coverage from the scoring calculation. That calculation still requires valid
xG and a consistent penalty split for non-penalty goals: a raw split without
valid xG, or valid xG without a split, covers neither non-penalty goals nor
npxG. All-shots goals remain covered when xG is missing. Match by match retains
its existing exclusion of seasons with incomplete non-penalty coverage.
Controls and sort links update the URL in place from that payload without a
data request and restore through Back/Forward and reload. Changing Team resets Opponent to that team's default.

## Testing and previews

`mise run test-publisher` checks the calculations, and which pages a result changes.
`mise run test-e2e` drives the
[publisher's test scenarios](../publisher/README.md#commands) in headless Chromium, on
the static site, covering URL state (the
fragment round trip, reload, Back/Forward, a shared link drawing the same
chart, and sorts kept out of the address), the pending mark and its fallback,
Exclude penalties across views,
no-request view switches, sorting, keyboard inspection, incomplete-data
labels, plot geometry, and no horizontal overflow at 390px.
[`explore-reference.spec.ts`](../e2e/tests/explore-reference.spec.ts) holds the browser's
margin, points and opponent-adjusted tiles, notes and tables to
`e2e/testdata/explore-reference`. All but one of its files, `goal-gaps-h2h-no-away-meetings`,
match what the Go server last drew for those selections. After an intended change, write
the files again with `mise run test-e2e explore-reference --update-snapshots`, and
review the diff.
Head to head also checks three equal tiles at 320–390px without horizontal
overflow, the full tiles below the controls at 390×812 and both Margins panels,
tile swatches without a separate legend,
first/last year labels, and hover, touch and keyboard tooltip parity. Tooltip
checks wait for Chart.js's animation-frame event dispatch, including reopening
the same column after Escape and an outside tap.
Look at layouts, colors and touch behavior by eye.

To look at a scenario, such as `teams` for a Team-seasons chart with twenty or fewer
rows, see [the publisher's commands](../publisher/README.md#commands).
[`scenarios.rs`](../publisher/examples/preview_tests/scenarios.rs) makes each one up.
Past seasons keep who really played whom, with made-up scores and xG, except in
`thresholds`, which has the real ones. Those useful for Explore:

| Scenario | Data |
|---|---|
| `thresholds` | The recorded scores and playoffs of 2016–2025, without xG or penalty splits |
| `overview` | Every season, with a varying home edge, full xG and xPoints, two teams far behind in 2018, and one runaway leader in 2025 |
| `empty` | No current season yet |
| `single` | One season's worth of the simplest results |
| `teams` | 2025 and a 2026 that is below the active-season gate |
| `no-xg` | Like `teams`, with too little xG for any team to have complete xG |
| `team-history` | Every season, with an active one above the ten-match gate. `team-history-early` is the same below it, and `team-history-one-season` has only 2025 |
| `season-trend` | 2025 and 2026, with the last 2026 matches unplayed |
