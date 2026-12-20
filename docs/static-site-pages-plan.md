# Static site step 3: draw every page in Rust

Status: 1a, 1b, 2, 3, and 4a are done (December 20, 2026). 4b is next.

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
| 4b | [The forecast models](#4b-the-forecast-models) | |
| 4c | [Clinching status](#4c-clinching-status) | |
| 5 | [The live season](#5-the-live-season): standings, match lists, and brackets with odds, and the late-results notice | |
| 6 | Match pages | |
| 7 | Clinching | |
| 8 | Forecast Lab, for the season and the playoffs | |
| 9 | Explore's data files | |
| 10 | Explore's league-wide views | |
| 11 | Explore's team views | |
| 12 | [The sitemap, the remaining redirects, and safe script updates](#12-finishing) | |

There are about 2,020 pages: 1,470 match pages, 489 Explore pages, 31 stage pages,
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
| Finished match pages | Only earlier matches, so a later result changes nothing |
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
- **A current season that isn't finished** has only its schedule difficulty page
  until 5, because `build::plan` skips the rest. A past season that isn't finished is
  an error.
- **Match lists** are in `build/match_list.rs`.
- **`/` and `/seasons`** lead to the Playoffs of the newest season that has pages, or
  its regular season until those are over. Go leads to the Playoffs once they can be
  shown, and to a season in progress before that.
- **During the Playoffs, Go leads the regular season's Forecast Lab to the
  Playoffs' one.** `redirects::decided` leads to the standings, which is right only
  once the Playoffs are over. Pull request 8 has to change that.
- **`standings::rank`** in the engine has the rules for every season, by totals and
  per match. Its records can have points deducted.

### 3. Finished playoff brackets and cups

Done. [How a match finds its slot](../site/README.md#brackets) is in the site guide.
What later pull requests need to know:

- **The current Playoffs have no pages until every match has a winner** (`is_over` in
  `build.rs`). Until then 5 has to draw them. `place` in `build/bracket.rs` expects
  whole rounds, so it also needs what Go's `bracket.BuildWithSeeds` does: show the
  teams that the seeds put in an empty slot, and place a round that ASA has only
  partly listed. If matches don't fit, Go lists them below the bracket too.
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

The engine already simulates seasons and draws the Forecast Lab. Still only in Go are
the models that give each match its expected goals (`internal/forecast`).

**Seeds must equal Go's.** A simulation's seed is a hash that includes the exact bits
of the past two seasons' xG totals, so one different bit changes every chance shown.
SQLite adds those totals, and its `SUM` corrects for rounding (Neumaier's method).
Adding them in a plain loop gave a different total in all four cases tried (2024 and
2025, home and away). The same correction, in order of kickoff and then ID, matched
all four. Go adds the two seasons, and the current one, in plain loops. Test that
seeds are equal before comparing pages.

### 4c. Clinching status

The engine already proves clinching and draws the clinching team views. Still only in
Go is the wiring around it (`internal/qualification`, `internal/scenarios`).

### 5. The live season

Live standings need schedule difficulty, clinching and elimination marks, and the
link to the playoffs. Upcoming matches and bracket places show odds from the default
model. That is why the calculations come first.

**Late results.** Go writes the earliest unfinished kickoff in each page. The static
site can't, because that depends on the time, so the browser works it out from
`/last-fetched.json`. Put the kickoffs under a new key of their own there, and leave
each stage's time as it is. The script is shared with Go, so it must do nothing when
the key is missing. Run `mise run test-e2e` after changing it.

### 12. Finishing

- **The sitemap.** A past season's date is the day of its last match. The current
  season's is when its record changed, which Go's copy can't match. Model evaluation
  has no date.
- **Safe script updates**, as the [design](static-site-design.md#scripts-and-styles)
  describes: new files first, and old ones kept for 24 hours. Old ones get no header
  rule. There are 24 rules now, and Cloudflare allows 100.

## Things that can differ from Go

- JSON inside HTML: Go writes `<`, `>`, and `&` as `\u003c`, `\u003e`, and `\u0026`,
  and 1.0 as `1`. `go_json` in `build/evaluation.rs` does the same.
- Explore's data rounds to 6 decimals and never uses exponents
  (`internal/app/payload.go`).
- Some values are rounded to two decimals before they're formatted, such as schedule
  difficulty. Formatting directly rounds halves differently.
- "Results through" dates have a non-breaking space (`U+00A0`).
- `Kind` has no WebAssembly or XML yet.

Abandoned matches, ties the rules can't settle, and xG without a penalty split don't
occur in any of the data, so they need tests of their own.

## Intended differences

The check should allow exactly these, and nothing else:

- The late-results notice, and the new key in `/last-fetched.json`.
- `lab.json` and `team.json` have fixed names. Go puts a fingerprint in the name, so
  the HTML that names them, their addresses, and their cache headers all differ.
- The sitemap's dates for the current season.
