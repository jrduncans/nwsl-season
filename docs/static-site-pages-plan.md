# Static site step 3: draw every page in Rust

Status: 1a through 11 are done (December 21, 2026). 12 is next.

This is the working plan for step 3 of the
[static site design](static-site-design.md#getting-there). Each pull request below
is meant to be done in a session of its own. Steps 1 and 2 are done: the
[`site` program](../site/README.md) loads every stage and follows live matches.

**Goal:** for the same data, every page matches the one Go draws, except for the
[intended differences](#intended-differences).

## Working on one

1. Read this file, the design's [Build](static-site-design.md#build) and
   [Publish](static-site-design.md#publish) sections, and `site/README.md`. Then
   read the guide in `docs/` for the feature, and the Go code that draws it.
2. Take the first pull request in the [list](#pull-requests) that isn't done. If
   it's too big, split it, and change the list.
3. Keep to the [decisions](#decisions). Verify claims here against the code: it may
   have changed since.
4. In the same pull request, update this file: mark it done with a link, and add
   anything a later session needs to know. Put how things work in `site/README.md`,
   not here.

Delete this file when step 3 is done.

## Decisions

These are settled. Reopen one only with new evidence.

- **Rebuild only affected pages.** Build time, I/O, and disk writes all matter.
  Upfront development cost counts for little.
- **Match Go's HTML exactly, and improve it after the switch.** If a difference in
  the last digit changes a displayed number, match Go's arithmetic there rather than
  loosen the check.
- **Numbers in JSON data files may differ beyond about nine digits.**
- **The Go site gets fixes but no features** until visitors are switched over, so
  [#390](https://github.com/jrduncans/nwsl-season/issues/390) waits.
- **Nothing is published**, even to the test address, unless the owner asks.

## Pull requests

| | Adds | Status |
| --- | --- | --- |
| 1a | [Groundwork](#1-groundwork): stadiums, rebuilding only affected pages, and redirects. Also Community and Privacy | Done: [#461](https://github.com/jrduncans/nwsl-season/pull/461) |
| 1b | [Check data and browser tests](#1b-check-data-and-browser-tests) | Done: [#462](https://github.com/jrduncans/nwsl-season/pull/462) |
| 2 | [Finished regular seasons](#2-finished-regular-seasons): standings and match lists. Also Model evaluation and `robots.txt` | Done: [#463](https://github.com/jrduncans/nwsl-season/pull/463) |
| 3 | [Finished playoff brackets and cups](#3-finished-playoff-brackets-and-cups), with their match lists | Done: [#464](https://github.com/jrduncans/nwsl-season/pull/464) |
| 4a | [Schedule difficulty](#4a-schedule-difficulty), with its page | Done: [#465](https://github.com/jrduncans/nwsl-season/pull/465) |
| 4b | [The forecast models](#4b-the-forecast-models), with no page yet | Done: [#466](https://github.com/jrduncans/nwsl-season/pull/466) |
| 4c | [Clinching status](#4c-clinching-status), with no page yet | Done: [#467](https://github.com/jrduncans/nwsl-season/pull/467) |
| 5a | [Live standings](#5a-live-standings), and the season overview before the first result | Done: [#468](https://github.com/jrduncans/nwsl-season/pull/468) |
| 5b | [Live match lists](#5b-live-match-lists), with odds from the default model | Done: [#469](https://github.com/jrduncans/nwsl-season/pull/469) |
| 5c | [Live brackets](#5c-live-brackets), with odds | Done: [#470](https://github.com/jrduncans/nwsl-season/pull/470) |
| 5d | [The late-results notice](#5d-the-late-results-notice) | Done: [#471](https://github.com/jrduncans/nwsl-season/pull/471) |
| 5e | [What a live bracket shows when it goes wrong](#5e-when-a-live-bracket-goes-wrong) | Done: [#472](https://github.com/jrduncans/nwsl-season/pull/472) |
| 6a | [Match pages of past seasons](#6a-match-pages-of-past-seasons) | Done: [#473](https://github.com/jrduncans/nwsl-season/pull/473) |
| 6b | [Match pages of the current season](#6b-match-pages-of-the-current-season), with the model's outlook and how it gets there | Done: [#474](https://github.com/jrduncans/nwsl-season/pull/474) |
| 7a | [The clinching page](#7a-the-clinching-page), before decision day | Done: [#475](https://github.com/jrduncans/nwsl-season/pull/475) |
| 7b | [Decision day](#7b-decision-day) on the clinching page | Done: [#476](https://github.com/jrduncans/nwsl-season/pull/476) |
| 7c | [Full team pages](#7c-full-team-pages), with `team.json` | Done: [#477](https://github.com/jrduncans/nwsl-season/pull/477) |
| 7d | [Team outlooks](#7d-team-outlooks) before the last two matchdays, with chances | Done: [#478](https://github.com/jrduncans/nwsl-season/pull/478) |
| 8a | [The regular season's Forecast Lab](#8a-the-regular-seasons-forecast-lab), with `lab.json` | Done: [#481](https://github.com/jrduncans/nwsl-season/pull/481) |
| 8b | [The Playoffs' Forecast Lab](#8b-the-playoffs-forecast-lab), and leading the regular season's to it | Done: [#483](https://github.com/jrduncans/nwsl-season/pull/483) |
| 9a | [Explore's shared data](#9a-explores-shared-data): `shared.json`, with versioned pages | Done: [#484](https://github.com/jrduncans/nwsl-season/pull/484) |
| 9b | [Explore's data on each basis](#9b-explores-data-on-each-basis): `all.json` and `non-penalty.json` | Done: [#485](https://github.com/jrduncans/nwsl-season/pull/485) |
| 10 | [Explore's league-wide views](#10-explores-league-wide-views): Compare teams and League trends | Done: [#486](https://github.com/jrduncans/nwsl-season/pull/486) |
| 11 | [Explore's team views](#11-explores-team-views), with `views.json` and `current.json` | Done: [#487](https://github.com/jrduncans/nwsl-season/pull/487) |
| 12 | [The sitemap, the remaining redirects, and safe script updates](#12-finishing) | |

There are about 2,110 pages: 1,470 match pages, 579 Explore pages, 31 stage pages,
27 match lists, and a few others. A season in progress adds about 18.

### 1. Groundwork

Done. What later pull requests need to know:

**Stadiums.** `records::Match` has ASA's ID. Records saved before this lack it: delete
`checks.json` and run `mise run site-run --until-loaded` once. Two 2026 matches have
none, because ASA has none. `internal/fixtures/venues.go` fills in those two for
Explore, and `internal/app/championship_host.go` doesn't.

**Rebuilding only affected pages.** How it works is in the
[site guide](../site/README.md#which-pages-are-drawn-again). Many pages use more than
their own stage, so "its stage changed" isn't enough:

| Page | Also uses |
| --- | --- |
| Any stage page | Which stages the season and competition pickers list. When a regular season finishes, past Playoffs pages change where they link |
| Forecasts, odds, schedule difficulty, clinching, match pages | Home and away totals of the two regular seasons before |
| Clinching | Scores from every finished regular season |
| Playoffs | The regular season's results, for seeds and stadiums |
| Regular-season Forecast Lab | The Playoffs, to know whether it redirects there |
| Finished match pages | Only earlier matches, so a later result changes nothing. A playoff match uses the whole regular season |
| Nearly every page | Team names |

So give each page exactly the facts it needs, such as a season's totals rather than
its matches, and add it to `tests/rebuild.rs`.

A `Page` is always HTML that the browser checks each time. The data files that are
drawn from records (`lab.json`, `team.json`, and Explore's) need a kind and a cache
lifetime of their own. The header rules must then count them even when they aren't
drawn again.

**Redirects.** `redirects::decided` gives a finished stage's tools their 307s, so call
it for each stage that's added. The build fails if a
redirect would hide a file, because Cloudflare follows it even where one exists: so a
season with clinching team pages can't have the `clinching/*` wildcard.

### 1b. Check data and browser tests

Done. What later pull requests need to know:

**Check data.** `mise run site-check` compares nine copies of the data, from preseason
to the semifinals, in about half a minute. The
[site guide](../site/README.md#checking-against-go) says what each has. While working
on a page, name only the copies that matter: `scripts/site-check preseason`.

ASA has corrected the xG of 23 matches in 2026 since Go last asked, so a page built
from `data/static-site` can differ from Go's for that reason alone.

Before an expansion team's first regular-season result, its match pages don't link to
Head to head, which has no page for it yet.

**Browser tests** are in `e2e/static_site_test.go`. Cover only what behaves
differently from Go. The check covers the rest, because the scripts are the same
files. They run on the 2016 season only: to test a page of another stage, load that
stage in `site/tests/common/mod.rs`.

### 2. Finished regular seasons

Done. What later pull requests need to know:

- **What the pages of a stage share** is in `build/stage.rs`: the pickers, the links
  at the top, and how a team is shown.
  `Input::shows` says whether the pickers list a stage, and the pickers
  are part of a page's facts, so a page is drawn again when they change.
- **A current season that isn't finished** has only its standings and schedule
  difficulty pages until 5b, because `build::plan` skips the rest. A past season that
  isn't finished is an error.
- **Match lists** are in `build/match_list.rs`.
- **`/` and `/seasons`** lead to the Playoffs of the newest season that has pages, or
  its regular season until those are over. Go leads to the Playoffs once they can be
  shown, and to a season in progress before that.
- **During the Playoffs, the regular season's Forecast Lab leads to the Playoffs'
  one**, as in Go (8b).
- **`standings::rank`** in the engine has the rules for every season, by totals and
  per match. Its records can have points deducted.

### 3. Finished playoff brackets and cups

Done. [How a match finds its slot](../site/README.md#brackets) is in the site guide.
What later pull requests need to know:

- **The current Playoffs are over once every match has a winner** (`is_over` in
  `build.rs`). 5c draws them before that.
- **`Input::seeds`** has the seeds of the teams that play in a stage.
- **2016 to 2018 put the semifinals in order of kickoff**, as Go does, so the match
  between seeds 2 and 3 is "Semifinal 1". After the switch, remove that exception from
  `draw` in `build/bracket.rs`, and seeds 1 and 4 will be at the top as in later years.
- **Only the regular season and the Playoffs have match pages**, so the Challenge Cup's
  matches have no links.

### 4a. Schedule difficulty

Done. What later pull requests need to know:

- **The calculations are in the engine**: `schedule_load` for how much recent matches
  weigh on a team, which the forecast models use too, and `schedule_difficulty`.
- **`Input::venue_before`** has how home and away teams did in the two regular seasons
  before. The forecast models need their goals and xG as well.
- **The standings' `SD` column** needs more than the page does: the size and opacity
  of each marker, and its position, which is relative to the largest difference
  (`strengthViewFrom` in `internal/app/views.go`).
- **`Phase`** in `build/stage.rs` says whether a stage has started, or is over, and
  picks the links at the top. During the Playoffs they also need "Forecast lab".
- **Matching Go's last digit** took two things, which the forecast models need as well:
  - Go on ARM combines a multiply and an add into one step, which rounds once, where
    Rust rounds twice. `f64::mul_add` does the same as Go. Go does this even across
    statements, but not every time, so the code doesn't tell. Look for `FMADDD`,
    `FMSUBD`, and the like in
    `go tool objdump -s 'internal/strength.calculate$' <a built program>`.
  - Go's `math.Exp` differs from `f64::exp` for about 1 in 15 numbers. `exp` in the
    engine has the same steps as Go's. It matched for all 97,636 numbers tried.

### 4b. The forecast models

Done. All six give the same seeds, expected goals, and chances to advance as Go in
every copy of the season, to the last digit. What later pull requests need to know:

- **`Season` in `build/forecasts.rs`** gives a model what it needs from the records.
  Its `forecast` has what a model has in `lab.json`, in the same order. For a match
  page or odds, 5 and 6 need `fit` to be public, and `outcomes` in the engine's
  `forecast_models` turns expected goals into chances.
- **During the Playoffs, the seed also includes how far they are**, as the JSON that
  Go's `Postseason.Material` writes. `Season::forecast_during` adds it to the end of
  what `given` returns (8b).
- **A neutral match** averages the two ways of choosing a home team
  (`PlayoffMatchOutlook` in `internal/simulation/playoffs.go`). Since 5c,
  `Playoffs::odds` in `build/forecasts.rs` does that. Two parts of `internal/forecast`
  aren't here yet: how each factor changed a
  match's expected goals, for 6 (`breakdown.go`), and Explore's adjustment for
  opponents, for 11 (`opponent_adjustment.go`). 9a added the adjustment, as the
  engine's `opponents`.
- **SQLite's `SUM` corrects for rounding**, so `total` does too. Go adds the two
  seasons, and the current one, plainly.
- **Go has no forecast if a team has two matches at the same moment.** Ours does.
- **`site-check` compares them** through each Forecast Lab's `lab.json`, which has
  every model's seed and numbers.

### 4c. Clinching status

Done. `Clinching` in `build/clinching.rs` has, for every team and outcome, the same
answers as Go's qualification and scenario batches in every copy of the season. What
later pull requests need to know:

- **Standings badges** come from `Clinching::has_clinched`, as Go's come from the
  clinched statuses (`qualificationViews` in `internal/app/handler.go`).
- **Elimination marks** are the teams whose playoffs `Opportunity` is
  `already_eliminated`, as in Go's `EliminatedTeamsForSnapshot`.
- **Forecasts show a settled place as exactly 100% or 0%.** Go takes that from the
  clinched statuses, the eliminations, and a third check that isn't here yet:
  `pointsEliminations` in `internal/app/forecast_certainty.go`, for places a team
  can't reach even by winning out. 5 needs it for odds, and 8 for Forecast Lab.
- **Go's slate has an ID**, a hash that no page shows, so it isn't here.
- **Go stores the answers** and pages read them. The build works them out each time,
  which takes well under a second for a season.
- **The clinching page** (7) also needs the one-line answers in the engine's
  `clinching_answers`, which Go reaches through `internal/scenarios/answers.go`, and the
  team pages in `clinching_team`. Neither is wired up here yet.

### 5a. Live standings

Done. What later pull requests need to know:

- **`standings::page` draws every phase** of a regular season: the season overview
  before the first result, the table per match with schedule difficulty, clinching
  badges and elimination marks while it is underway, and the final table.
- **`Schedule` in `build/schedule_difficulty.rs`** is what schedule difficulty needs
  from a season, so the standings and their own page share it.
- **`/` and `/seasons` lead to the newest regular season** that has a page, which now
  includes one in progress.

### 5b. Live match lists

Done. A regular season's match list is drawn in every phase. What later pull requests
need to know:

- **`Season::outcomes`** in `build/forecasts.rs` has the chance of each result in each
  match left, as Go's `fixtureOutlooks` does. The facts are those chances, not the
  season, so the page is drawn again only when a chance changes. The model's name is
  `forecasts::DEFAULT_NAME`, because the engine has only IDs.
- **The page has no "through" date and no count of matches left.** Only the schedule
  note, which is the abandoned matches, as on the standings.
- **A heading isn't split**: a matchday with a result is in Results, marked "In
  progress", and the toggle between Results and Upcoming shows only if both have one.
- **The current Playoffs and Challenge Cup final** are listed in every phase since 5c.

### 5c. Live brackets

Done. The current Playoffs have a bracket and a match list from the moment the
regular season's table is final, and the Challenge Cup final has both before it is
played. `site-check` finds no differences in their pages in any copy. What later
pull requests need to know:

- **While the seeds decide the bracket**, which Go allows only in the current
  season, `place_expected` in `build/bracket.rs` places matches as Go's
  `BuildWithSeeds` does: by the teams that the seeds and earlier winners put in each
  slot, not by the order of kickoff. Past seasons keep `place`.
- **A slot's odds** are facts of the bracket page, and `bracket::match_odds` gives the
  match list the same ones by match. Both come from the default model fitted to the
  regular season (`Season::playoffs` in `build/forecasts.rs`). A match page (6) needs
  them too.
- **The final is neutral** unless one finalist plays it at the stadium it used most
  for home matches (`host`, Go's `championshipHost`).
- **A stage without matches** has `Phase::Unlisted`. Go draws it another way: no
  fetch time in the footer, pickers that lead to each season's stage page, and a
  match list that says nothing is loaded.
- **`/` and `/seasons` lead to the Playoffs** once they have a page, as in Go.
- **The Playoffs' Forecast Lab** is linked at the top until they are over.

### 5d. The late-results notice

Done. [How it works](../site/README.md#late-results) is in the site guide. What
later pull requests need to know:

- **Every page of a stage with matches left has the notice**, because
  `Layout::with_stage` takes the phase. Match pages (6), clinching (7), and Forecast
  Lab (8) get it by calling that, as Go's do.
- **`site-check` leaves the notice out** of our pages before comparing
  (`without_notice` in `check.rs`).
- **The browser tests' site has a made-up 2026 Challenge Cup final** that hasn't been
  played (`examples/preview_tests.rs`), for what a stage with matches left does. It
  isn't in `tests/common`, so the Rust tests don't see it.

### 5e. When a live bracket goes wrong

Done. [How it works](../site/README.md#brackets) is in the site guide. What later
pull requests need to know:

- **Go hasn't shown "may be out of date" since August 2026**: no code has called
  `RecordFailure` since [#47](https://github.com/jrduncans/nwsl-season/pull/47).
  Ours comes from `matches_failed` in `checks.json`, which only a rejected answer
  about the whole stage sets. `Input::is_out_of_date` says whether it applies.
  The Playoffs' Forecast Lab withholds the championship odds then, as Go's
  `forecastPostseason` does (8b).
- **`match_list::Listed` and `groups`** are what a match list's rows are drawn from,
  and `fixtures.html` has the template. A match page (6) doesn't need them.
- **`site-check` covers neither**, since no copy has them. They matched Go page for
  page in copies of `semifinals` with a level or mismatched semifinal and a failed
  sync, and of `playoffs` with a failed sync. Go refuses a copy whose matches
  differ from its last sync, so the change has to go through `ReplaceSeason`.

### 6a. Match pages of past seasons

Done. `site-check` finds no differences in the 1,223 match pages of 2016 to 2025 in
any copy. What 6b needs to know:

- **Go gives past seasons no forecast** (their catalog entries lack
  `CapabilityForecast`), so their pages have no outlook, no "Predicted" line, no
  "How the model gets there", and no venue choice. A final still names its venue.
  `build::plan` leaves out the current season's match pages until 6b draws them.
- **`build/match_page.rs`** has the facts of a page and draws it. The comment in
  `match.html` marks where Go puts the outlook.
- **The model needs Go's `Breakdown`** (`internal/forecast/breakdown.go`): the
  venue rate, attack, defense, and rest factors behind each side's expected goals,
  and for a neutral playoff match, the average of both ways round. `Fitted` in the
  engine has them but doesn't show them. A regular-season match is fitted to the
  season with that match and every later result left to play
  (`matchTrainingGames`), so it needs a `Season` of its own; `before` in
  `match_page.rs` picks the same results.
- **The factors' details** ("xG 1.66 per match") are the same totals that `ranks`
  adds up.
- **Rebuilding:** a result draws again the page of every later match in its season,
  because the ranks change, and every match page of the Playoffs after it.
  `rebuild` in `tests/rebuild.rs` leaves match pages out, and they have tests of their
  own there.
- **Explore's team names in addresses** are in `build/explore_paths.rs`, with
  Go's fixed list. A team that isn't on it takes a name from its own, numbered
  against the other teams of the stage, as Go's match page does. Explore (9 to 11)
  numbers it against every season instead.
- **The top links** mark the match list with `aria-current="true"`
  (`NavigationItem::section`).

### 6b. Match pages of the current season

Done. `site-check` finds no differences in any current-season regular-season or
playoff match page across all nine copies. What later pull requests need to know:

- **`Factors` in `engine/src/forecast_models.rs`** exposes `Fitted::factors` and
  `Fitted::playoff_factors`, matching Go's `Breakdown` and `PostseasonBreakdown`.
- **`Season::fitted_before` and `Playoffs::outlook`** in `site/src/build/forecasts.rs`
  return both the chances and the factor breakdown. `match_page::pages` shares one
  fit per kickoff cutoff for regular-season matches (and one for all upcoming
  matches) and one `Playoffs` fit for all playoff matches.
- **The Championship final** renders all three venue variants (`neutral`, `home`,
  `away`) inside `data-venue-variant` containers, with the actual venue selected by
  default; `standings.js` switches between them via `#venue=`.

### 7a. The clinching page

Done. `site-check` finds no differences in the clinching page of any copy but
`matchday26`, which is decision day. What later pull requests need to know:

- **`build/clinching_page.rs`** has the facts and draws the front page, and
  `build/clinching_words.rs` words its scenarios (Go's `clinching_groups.go`,
  `clinching_matchday.go`, and their helpers). Until 7b, `build::plan` left the page
  out on decision day (`Matchday::decision_day`).
- **Team pages are at `clinching/<slug>`**, with Explore's names for teams
  (`explore_paths::slugs` of the stage's teams). Go's saved copies have one for each
  contender, the teams the control and picker lead to, from the first time a
  matchday can settle something: in `matchday22` and later. Until then
  (`wins_only`), there is no control that opens them.
- **Which team page Go draws** depends on `clinching::is_rest_of_season`: the full
  page, which the season engine draws from `team.json` (7c), once at most two
  matchdays are left, and the outlook (7d) before that.
- **The `/clinching/*` wildcard redirect** comes only with a finished season, so it
  never hides a team page, which the build would refuse.

### 7b. Decision day

Done. `site-check` finds no differences in the clinching page of any copy, including
`matchday26`, which is decision day. Pull request 7 is split in four: the team pages
come next (7c), then their outlooks (7d). What later pull requests need to know:

- **`Data` in `build/clinching_data.rs`** is Go's `clinchingTeamData`, with the same
  names and order, so its JSON can be `team.json`. It has no `forecast` yet: Go leaves
  it out on decision day. `for_engine` turns it into the engine's
  `clinching_team::Data`, whose parts can't be built from outside the engine.
- **The score record** is in `score_record`. A past regular season counts only if
  every match has a result, as in Go's `marginSeasons`, and without one the record is
  zero.
- **On decision day the page's facts include `Data`**, so a change to a kickoff draws
  it again, though only the team pages show kickoffs.

### 7c. Full team pages

Done. `site-check` finds no differences in the team pages, `team.json`,
`engine.wasm`, or `scenario-worker.js` of `matchday25` and `matchday26`, the copies
that have them. What later pull requests need to know:

- **`build/clinching_team_page.rs`** plans each contender's page and `team.json`.
  `clinching_page::pages` calls it once `is_rest_of_season`, with the same
  contenders as the front page. Before that, Go's team pages are outlooks (7d), so
  until then the front page links to pages that aren't here.
- **The team pages share one forecast.** The engine's
  `clinching_team::Data::baseline_forecast` runs the default model's 50,000
  iterations once, for the first page that is drawn, and each page passes it in
  as Go passes its cached one, rather than once for each page, as leaving it out
  of the request would.
- **`Data::with_forecast`** adds the seed and expected goals, as Go does only for
  the team pages: decision day's answers on the front page have none.
- **`Page::data`** plans a data file drawn from records. Like a page, the browser
  checks it each time, so it needs no header rule. Forecast Lab's `lab.json` (8)
  can do the same.
- **`engine.wasm`** is compiled in from `internal/engine`, so the site can't be
  built before `mise run engine-build`. The mise tasks that build it depend on
  that, and so does the `site` daemon.
- **`site-check` allows `team.json`'s name** (`check.rs`): it compares Go's
  fingerprinted file's body with ours, and reads Go's pages as naming ours.

### 7d. Team outlooks

Done. `site-check` finds no differences in the outlook pages of `matchday22`, the
copy that has them, chances included. What later pull requests need to know:

- **`build/clinching_outlook.rs`** plans each contender's outlook, when the front
  page isn't `wins_only` and the rest of the season can't be answered yet
  (`is_wins_only` in `clinching_page.rs`). Go also draws one for a team out of the
  playoffs, which no page links to, so it isn't here.
- **The chances are Forecast Lab's baseline**: the default model with the Playoffs'
  bracket (Go's `forecastRequest`), not the full team pages' forecast, which has
  `seed_pairs` and no bracket. The bracket draws random numbers too, so the two
  differ. `Question` in that file builds the engine's `forecast::Request`, and
  `bracket` turns the catalog's slots into Go's `forecastPlayoffBracket`. Forecast
  Lab (8) can share both rather than build them again; its `lab.json` has the
  same matches, seed, and bracket.
- **The singular "next match"** and an outcome others took ("can't win the
  Shield") occur in no copy, so unit tests in that file cover them.

### 8a. The regular season's Forecast Lab

Done. `site-check` finds no differences in the Forecast Lab pages, `lab.json`, or
model redirects of any copy. Pull request 8 is split in two: the Playoffs' Forecast
Lab comes next (8b). What later pull requests need to know:

- **`build/forecast_lab.rs`** plans a page for each model and `lab.json` while a
  regular season isn't over. The engine's `forecast_lab::draw` runs each model's
  forecast for its own page, as the browser does. A page's facts have only its own
  model's numbers, so xG doesn't draw Current pace's page again.
- **The pickers lead only this season to Forecast Lab**, as Go's `forecastServed`
  does. Other seasons lead to their stage's page.
- **`redirects::models`** sends the default model's address to the lab's, and a
  retired model's to its replacement, with a 303.
- **`certain`** has Go's `forecastCertainties`, including `pointsEliminations`, the
  places a team can't reach even by winning out. 4c left that for here.
- **`forecast_lab::bracket`** is Go's `forecastPlayoffBracket`, which the clinching
  outlooks share.
- **`site-check` reads Go's `lab.<fingerprint>.json` as ours** (`DATA_FILES` in
  `check.rs`), as it does `team.json`.

### 8b. The Playoffs' Forecast Lab

Done. `site-check` finds no differences in the Playoffs' Forecast Lab pages,
`lab.json`, or redirects of `playoffs` or `semifinals`, seeds included, and none in
any other copy. What later pull requests need to know:

- **`build/playoffs_lab.rs`** plans a page for each model and `lab.json` while the
  current Playoffs aren't over, once the regular season's table is final
  (`is_available`, Go's `playoffsForecastAvailable`). The engine's
  `playoffs_forecast::draw` plays the forecasts, and those for each winner of each
  match left before the final, as the browser does.
- **`postseason`** is Go's `forecastPostseason`: the seeds, the match in each slot
  (`bracket::slotted`), and why the odds are withheld, if they are. Go's
  `CheckPostseason` isn't here: nothing reaches it that the earlier checks let
  through.
- **The seed hashes Go's cache rows** of the Playoffs (`source_identity`), rebuilt
  from the records: ASA's way of writing a kickoff, `sql.Null*` values, and `null`
  for no rows at all. After the switch the seed can hash anything.
- **`forecast_lab::sides`** turns any bracket's slots into the engine's, so the
  Playoffs' lab uses its own stage's bracket. `bracket` still looks one up in the
  catalog by season.
- **During the Playoffs, the regular season's Forecast Lab leads to theirs**, model
  by model, with 307s (`redirects::to_playoffs`), and keeps the 303s of the default
  and retired models' addresses, as in Go. `decided` in `build.rs` chooses those or
  `redirects::decided`.
- **`tests/forecasts.rs` no longer needs a copy of the Go site**: `site-check`
  compares every model's numbers through `lab.json`.
- **Withheld odds** occur in no copy. `tests/rebuild.rs` covers a level semifinal
  and an out-of-date stage; a played match with an unknown team has no test yet.

### 9a. Explore's shared data

Done. `shared.json` matches Go's byte for byte in every copy, name included.
Pull request 9 is split: `all.json` and `non-penalty.json` come next (9b), and
`views.json` and `current.json` move to 11, since they hold the views' HTML.
What later pull requests need to know:

- **`build/explore.rs`** plans Explore's data. `seasons` gives every regular
  season as `archive::Season`, which is all `shared.json`'s facts. 9b can plan its
  two files from the same list.
- **`explore/archive.rs`** is Go's `history.SummarizeScoringBasis`: each season's
  teams and matches on either basis, and why it's left off the league's charts.
  `team_seasons`, `parity`, `thresholds`, and `head_to_head` are the rest of
  Go's `history` package that `shared.json` uses.
- **`Page::versioned`** serves a page at its fingerprinted name, cached for good,
  as Go's `contentVersion` names it. `site-check` needs no `DATA_FILES` entry for
  it. Each one adds a header rule: there are 27 since 9b.
- **The engine's `opponents`** is Go's `forecast.OpponentAdjustments`. Head to
  head uses it, and 11's team views will.
- **`forecasts::before`** gives the two regular seasons before one, which the
  opponents' ratings start from.
- **Thresholds don't use the Playoffs or tie exceptions.** Go breaks a tie at a
  threshold's place with them; here that threshold only says the order is
  ambiguous. No season has such a tie, and Go's exceptions list is empty.

### 9b. Explore's data on each basis

Done. `all.json` and `non-penalty.json` match Go's byte for byte in every copy, names
included. What later pull requests need to know:

- **`on_basis` in `build/explore.rs`** puts a file together. What the views need is in
  the modules it calls: `league` (Scoring trend, Goal distribution, and Home
  advantage), `comparison` (each season's teams, with their ranks), `benchmarks`, and
  `context` (the league's best and worst, and the playoff line). 10 and 11 can draw
  the default views from the same values.
- **`build/baseline.rs`** has Forecast Lab's baseline, which was part of the clinching
  outlooks. Explore uses it for the season in progress: the benchmarks' notes and
  groups come from it, so `views.json` (11) needs it as well. Explore and the outlooks
  each run it once.
- **`head_to_head::places`** has each match's place in `shared.json`'s list, which
  the teams' `matches` are.
- **Go's xG coverage note** counted xG that the older sandboxes keep for matches they
  reset ("224 of 165"). Go now counts completed matches only.
- **No copy has** a tie at a group's last place in the standings, or a past season with
  a match left. Unit tests in `benchmarks.rs` cover both.

### 10. Explore's league-wide views

Done. `/explore`, `/explore/<season>` for every regular season, and the seven League
trends pages match Go's byte for byte in every copy. What 11 needs to know:

- **`explore/page.rs`** plans the pages. `PANELS` has every view's place in Go's
  template, the team views' included: Go leaves a blank line for each one that a
  page doesn't show.
- **`views.json`** needs these panels again, with links relative to `/explore`.
  `Panel::html` takes the layout that its links are for. Go's file also shows
  Parity's Exclude penalties switch, which Parity's own page hides.
- **Late results.** Explore's pages have the footer's last check and the current
  season's links, but not the late-results notice, so they don't use
  `Layout::with_stage`.
- **Every regular season has a Compare teams page**, though nothing links the one that
  `/explore` already shows. `explore.js` can put that address in the address bar, and
  Go answers it. Go's saved copies now have it too, because `UnlinkedPaths` lists it.
- **No copy has** a page without any season to show. `load_underway` in
  `tests/rebuild.rs` draws those, but nothing compares them with Go.

### 11. Explore's team views

Done. Rankings, Season by season, Match by match, and Head to head match Go's byte for
byte in every copy, and so do `views.json` and `current.json`. The charts load now.
What 12 needs to know:

- **Match by match has a page for every team in every regular season**, even one the
  team didn't play in: `explore.js` keeps the season when someone picks another team.
  `UnlinkedPaths` lists them all, so Go's saved copies have them too.
- **Head to head has a page for each two teams with a match in any stage**, played or
  not. A match page links it once both teams have a regular-season result, which can
  be before they meet. Go also answers for two teams that never share a match. Nothing
  links those, and the static site answers 404.
- **The sitemap** leaves out some of these pages. Go's `exploreTeamPages` has the ones
  it lists.
- **`current.json` isn't planned** like other pages, because it names files that have
  no version until they're drawn. `explore::versions` makes it afterwards. Safe script
  updates must keep the old data files for as long as an old `current.json` can name
  them.

### 12. Finishing

- **The sitemap.** A past season's date is the day of its last match. The current
  season's is when its record changed, which Go's copy can't match. Model evaluation
  has no date.
- **Safe script updates**, as the [design](static-site-design.md#scripts-and-styles)
  describes: new files first, and old ones kept for 24 hours. Old ones get no header
  rule. There are 33 rules now, and Cloudflare allows 100.

## Things that can differ from Go

- JSON inside HTML: Go writes `<`, `>`, and `&` as `\u003c`, `\u003e`, and `\u0026`,
  and 1.0 as `1`. `go_json` in `build/evaluation.rs` does the same.
- Explore's data rounds to 6 decimals and never uses exponents
  (`internal/app/payload.go`).
- Some values are rounded to two decimals before they're formatted, such as schedule
  difficulty. Formatting directly rounds halves differently.
- "Results through" dates have a non-breaking space (`U+00A0`).
- `Kind` has no XML yet.
- A tie at a threshold's place ([9a](#9a-explores-shared-data)) withholds it,
  where Go may break it with the Playoffs.

Abandoned matches, ties the rules can't settle, and xG without a penalty split don't
occur in any of the data, so they need tests of their own.

## Intended differences

The check should allow exactly these, and nothing else:

- The late-results notice, and the new key in `/last-fetched.json`.
- `lab.json` and `team.json` have fixed names. Go puts a fingerprint in the name, so
  the HTML that names them, their addresses, and their cache headers all differ.
- The sitemap's dates for the current season.
