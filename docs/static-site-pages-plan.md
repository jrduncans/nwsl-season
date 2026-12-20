# Static site step 3: draw every page in Rust

Status: 1a is done (December 20, 2026). 1b is next.

This is the working plan for step 3 of the
[static site design](static-site-design.md#getting-there). Each pull request below
is meant to be done in a session of its own. Steps 1 and 2 are done: the
[`site` program](../site/README.md) loads every stage, follows live matches, and
builds one page, the 2016 regular season's standings.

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
| 1b | [Check data and browser tests](#1b-check-data-and-browser-tests) | |
| 2 | Finished seasons: standings and match lists. Also Model evaluation and `robots.txt` | |
| 3 | Finished playoff brackets and cups | |
| 4 | [Calculations](#4-calculations): forecast models, clinching status, and schedule difficulty with its page | |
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
it for each stage that's added. Still to add is the 308 from
`{stage}/model-evaluation`, once Model evaluation has a page. The build fails if a
redirect would hide a file, because Cloudflare follows it even where one exists: so a
season with clinching team pages can't have the `clinching/*` wildcard.

### 1b. Check data and browser tests

**Check data.** `mise run site-check` compares against Go for today's data only, where
2026 is over and there are no forecasts or clinching. It should also run on:

- the five [season sandboxes](../README.md#season-sandboxes);
- new copies made from real 2026 results by resetting later matches: preseason,
  after about 10 matches, and midway through the playoffs, with a semifinal and the
  final still to play.

To save a copy with Go, run `go run ./cmd/site save <folder>` with
`NWSL_DATA_DIR` set to the folder that has the database, `TZ=UTC`,
`NWSL_CONFIG_FILE=/dev/null`, and `NWSL_SYNC_SCHEDULER=false`. It takes about 3
seconds.

Make records for these from the Go database's columns, not from `raw_json`. The
copies reset matches in the columns only, so `raw_json` still has the result. Take
`stadium_id` from `raw_json`, its only source. Leave out xG for a match that isn't
finished: Matchdays 18 and 22 still have it for 59 and 24 such matches.

**Browser tests** that run against `site preview`. Cover only what behaves differently
from Go. The check covers the rest, because the scripts are the same files.

### 4. Calculations

The engine already simulates seasons, proves clinching, and draws the Forecast Lab
and clinching team views. Still only in Go are the forecast models
(`internal/forecast`), schedule strength (`internal/strength`,
`internal/scheduleload`), and the wiring around clinching (`internal/qualification`,
`internal/scenarios`).

**Seeds must equal Go's.** A simulation's seed is a hash that includes the exact bits
of the past two seasons' xG totals, so one different bit changes every chance shown.
SQLite adds those totals, and its `SUM` corrects for rounding (Neumaier's method).
Adding them in a plain loop gave a different total in all four cases tried (2024 and
2025, home and away). The same correction, in order of kickoff and then ID, matched
all four. Go adds the two seasons, and the current one, in plain loops. Test that
seeds are equal before comparing pages.

Go on ARM also combines a multiply and an add into one step, which rounds once, where
Rust rounds twice. `f64::mul_add` does the same as Go. Go's `math.Exp` may differ from
Rust's in the last digit too.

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

- JSON inside HTML, as on Model evaluation: Go writes `<`, `>`, and `&` as `\u003c`,
  `\u003e`, and `\u0026`, and 1.0 as `1`.
- Explore's data rounds to 6 decimals and never uses exponents
  (`internal/app/payload.go`).
- Some values are rounded to two decimals before they're formatted, such as schedule
  difficulty. Formatting directly rounds halves differently.
- "Results through" dates have a non-breaking space (`U+00A0`).
- Go takes three points from Angel City in 2024
  (`internal/competition/outcome_overrides.json`). `catalog` has only the 2021 awards.
- `Kind` has no WebAssembly or XML yet.

Abandoned matches, ties the rules can't settle, and xG without a penalty split don't
occur in any of the data, so they need tests of their own.

## Intended differences

The check should allow exactly these, and nothing else:

- The late-results notice, and the new key in `/last-fetched.json`.
- `lab.json` and `team.json` have fixed names. Go puts a fingerprint in the name, so
  the HTML that names them, their addresses, and their cache headers all differ.
- The sitemap's dates for the current season.
