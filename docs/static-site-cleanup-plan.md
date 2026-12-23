# Cleaning up after the switch

`nwsl.jrduncans.com` has been static files since December 21, 2026. The Go server
still runs behind it as a way back. This plan removes the server and everything that
exists only for it. It is step 7 of the move, after the
[design](static-site-design.md#getting-there)'s step 5. Delete this file when it's done.

"Infrastructure" steps are in the private repositories, and the owner applies them.
Each session is one ordinary pull request in each repository it changes, never a stack.
A session is as much as fits in one context window, and the parts below say how many
they need. If one is filling up, finish at a point that works, and leave the rest to
another.

## Order

| | Step | When | Can it be undone? |
| --- | --- | --- | --- |
| **A** | Remove the test address | Now | Yes, add it back |
| **B** | Say what's true now, in the privacy page and the guides | Now | Yes |
| **C** | Stop the Go server | Now | Yes, start it again |
| **D** | Move the browser tests to the static site | Any time | Yes |
| **E** | Delete the Go code | After D | From Git |
| **F** | Take down the VM, the tunnel, and their keys | Done, but for one item after February 20, 2027 | **No** |
| **G** | Tidy what was only there to match Go | After E | Yes |
| **H** | Rewrite the browser tests, so no Go is left | After E | Yes |

## A. The test address

1. **Infrastructure:** in `cloudflare-infrastructure`, remove
   `cloudflare_workers_custom_domain.nwsl_static` and apply. The plan should only
   destroy that. *Check:* `nwsl-static.jrduncans.com` no longer answers, and
   `nwsl.jrduncans.com` does.
2. Then remove the header rule that tells search engines to skip that address
   (`TEST_HOST` in `publisher/src/build/rules.rs`), and install the job. Not before 1,
   or they could list the duplicate.

The Worker keeps the name `nwsl-static`. Visitors never see it, and a new name means a
new Worker, a new token, and another switch.

## B. What's true now

- **The privacy page.** Requests no longer reach a server or Honeycomb, but the server's
  log and Honeycomb keep the ones from before the switch for 30 and 60 days. The page
  gives the dates they are gone by: January 21 and February 20, 2027.
- **The READMEs and `AGENTS.md`:** the job publishes the real site, visitors use it,
  and the Production section is about the publisher.
- **The user-level and `self_hosting` instructions for agents** say that production
  runs in the VM. Change them with this.

## C. Stop the server

1. **Infrastructure:** on the VM, stop the service and keep it from starting at boot.
   Leave the VM, Caddy, and the tunnel running, so the tunnel's alert stays quiet.
   *Check:* the site still works, because nothing reaches the server.
2. **Infrastructure:** in `cloudflare-infrastructure`, remove what only the server
   needed:
   - The cache rule. Files don't come from its origin anymore. Tiered caching is set to
     off, and stays in the code until F, because removing it there changes nothing in
     Cloudflare.
   - The rule that empties query strings. The static site ignores them.
   - The rule that keeps crawlers out of Explore's query strings. It protected the
     server from work. Keep the rule against vulnerability scanners.

To go back after this: start the service, let it catch up, revert 2, and remove the
route.

## D. The browser tests, on the static site

**Done.** About 12,000 lines in `e2e/` test the pages in a real browser. At first, only
`static_site_test.go` used the static site. The rest started the Go server with a cache
of made-up matches. They cover scripts that the static site still uses: Explore,
Forecast Lab, clinching, and the standings.

1. Make `nwsl-publisher`'s test preview serve the same made-up matches: write them as
   records, not to SQLite.
2. Move the tests over, a file or two at a time, while both sites exist. A test that
   passes on Go and fails here is a finding.
3. Leave behind the ones about the server itself: the cache, telemetry, and requests
   to ASA. List them in the pull request.

The tests stay in Go for this step only, so that a failure means the page is wrong and
not the rewrite. H takes them out of Go.

These were left behind, and CI runs the rest against the static site:

| Test | Why |
| --- | --- |
| `TestJ4IncompleteInventory` | Go's sync with an incomplete match list |
| `TestJ6ASAErrors` | Go's cache status page |
| `TestJ7SchedulerPath` | Go's scheduler |
| `TestPages` "results delay notice" | The static site has its own, now in `static-site.spec.ts` |
| `TestStaticScenariosMatchGo` | It compares the made-up matches with Go's |

The first three are skipped from January 1, 2027, when Go calls the 2026 season
completed. `TestBrowserNetwork` and `TestBrowserBlockedCapabilities` test the browser's
own setup, and open neither site.

## E. The Go code

1. **Move what the publisher uses out of Go's folders. Done.** `internal/app/static` is
   `publisher/static`, and `internal/engine/engine.wasm`, a build output, is
   `publisher/engine.wasm`. Go reads both through `publisher/embed.go`, which goes with
   it in step 3, as does `docs/evaluation_embed.go`. `docs/model-evaluation-v1.json`
   stays. `publisher-run` changed 0 files.
2. **Run every comparison with Go one last time, then delete them. Done** on December 22,
   2026, after step 1. Nothing differed: not a page in any of the nine copies of the
   data, not one of 1,595 matches in 31 stages, and not a byte of an evaluation. The
   engine's recorded Go answers stay: they're its tests.
3. **Delete the Go code. Done,** after tagging the last commit that has it
   `go-server-final`: `cmd/`, `internal/`, `testdata/`, and what's left of the
   server in `mise.toml`, `mise.*.toml`, `pitchfork.toml`, `hk.pkl`, and
   `config.env.example`. The season sandboxes go too; the replay test covers a season
   in progress. In `e2e/`, delete the tests that D left behind and everything behind
   `onGo` first: what the tests still need of `internal/` moves there.
4. **CI. Done with step 3,** because the jobs ran tasks that went with it: GitHub requires the check named `Test`, so keep a job with that name, or
   change it in `github-infrastructure` first. Drop the race workflow. Go's linting,
   CodeQL, and vulnerability checks stay until H.
5. **Telemetry. Done:** remove the server's groups from the registry, and the generated Go
   constants and their checks, which went in step 3. `publisher.yaml` stays.
6. **Guides. Done:** move what's still true into `publisher/README.md` and the topic guides,
   whose "Where to look in the code" sections name Go files. Replace the sync guide
   with the design's sync section. Mark
   [ADR 0003](adr/0003-server-answers-only-fixed-paths.md) as superseded.
7. **Skills. Done:** `nwsl-forecast-evaluation` names `nwsl-publisher evaluate`, and
   `nwsl-sync-investigation` is rewritten for the publisher.

## F. The VM and the tunnel

**Done** on December 22, 2026, apart from one thing that waits for the Go server's data
to expire from Honeycomb. The server's database is `data/go-server-final.sqlite`.

- After February 20, 2027: remove the `load_shed` column from
  `honeycomb-infrastructure`, and the note from the privacy page.

## G. Tidying the Rust

**Done,** in three sessions after E. The [design](static-site-design.md#getting-there) has the
reasons.

1. What the site shows. **Done:**
   - Seeds 1 and 4 at the top of the 2016 to 2018 brackets.
   - [Before-kickoff odds on past seasons' match pages](https://github.com/jrduncans/nwsl-season/issues/390),
     which waited for this.
2. How numbers are worked out. **Done:**
   - A simpler seed for forecasts.
   - Model evaluation with Rust's own logarithm and random numbers, with new evidence.
     Every match log loss is what it was, and so is the selection.
3. Comments that explain the code by what Go does. **Done.** Go is still named where its
   recorded answers are tests, and where a form it chose is kept.

## H. The last of Go

**Several sessions.** After D and E, the browser tests are the only Go left. Rewrite them
in TypeScript with Playwright's own test runner, against the same made-up matches. The Go
tests already use Playwright through an unofficial Go port, so most calls carry over, and
the runner replaces the sharding and the traces of failed tests that `e2e/` and CI do by
hand. It runs on Node, so its packages are managed with pnpm.

1. **The setup, and a few small files. Done:** `network`, `margins`, `playoff-handoff`, and
   `season-marks`. Both suites run in CI. The runner doesn't replace
   these, so rewrite them:
   - The proxy that lets test pages reach only the test sites (`network_test.go`).
   - The traces that CI sends to Honeycomb (`telemetry_test.go`).

   The Go tests share one Chrome in one process, and Playwright's runner uses several
   processes, each with its own. So that they don't each build the same sites,
   `global-setup.ts` builds each site once for all of them. On a 12-core Mac, four rounds
   of these tests took 17 seconds, and 31 in Go, for about 9% more CPU time.
2. **The other files,** over several sessions. Delete each Go file when its replacement
   passes. Move a helper when a test first needs it.
   - **Done:** `geometry`, which doesn't need a browser anymore, `thresholds`,
     `color_themes`, `explore_fragment`, `team_seasons`, `opponents`, `penalties`,
     `head_to_head`, `explore_go_reference` (now `explore-reference`), and `pages`, with
     `forecast_views` and `j1_pages` (now `pages`, `standings`, `local-times`,
     `forecast-lab`, `clinching`, and `model-evaluation`), `journeys` (now in `clinching`,
     and `missing-xg`), `clinching_team`, `postseason_forecast` (now `bracket` and
     `playoffs-forecast`), and `static_site`.
     Last, the rest of `explore`, now `explore-history`, `explore-links`, `explore-keyboard`,
     `season-by-season`, `league-trends`, and part of `penalties`. Compare teams was already
     in `compare-teams`, and Match by match in `match-by-match`.
   - The last two tests in Go, the Scoring table's gap pills and each path without script,
     stayed after their replacements passed, so that each Go job in CI had one to run. They
     went with 3.
   - Watch the times in CI. Before any test was deleted from Go, its two jobs took 88 and
     115 seconds on different CPUs. The four files in 1 took 16 seconds in TypeScript.
     With eight files moved, the Go jobs took 69 and 88 seconds, on one CPU model, and
     TypeScript 38 for its 181 tests. With eleven moved, TypeScript took 58 seconds for
     its 233 tests in one run, and the Go jobs 58 and 59, on two CPU models. In the next,
     TypeScript took 78, and the Go jobs 71 and 86, on one.
   - With thirteen moved, and TypeScript in two jobs, those took 29 seconds (139 tests) and
     51 (138) in #530's own run, on two CPU models, and the Go jobs 38 and 49, on one. In
     main's run they took 36 and 66, on one CPU model, and the Go jobs 55 and 52, on two.
     Playwright's halves have as many tests, but not as much work: most of the
     `geometry` tests, which take almost no time, are in the first.
   - With sixteen moved, TypeScript's two jobs took 37 and 65 seconds (166 tests each) in
     #531's own run, both on an Intel Xeon 8573C, and the Go jobs 47 and 55, both on an
     AMD EPYC 7763. In main's run they took 39 and 69, both on an AMD EPYC 9V74, and the Go
     jobs 33 on an Intel Xeon 6975P-C and 52 on an AMD EPYC 7763.
   - With only `explore` left, TypeScript's two jobs (197 tests each) took 46 seconds on an
     AMD EPYC 9V45 and 87 on an AMD EPYC 9V74 in #532's own run, and the Go jobs 23 on the
     9V45 and 24 on the 9V74. In main's run they took 61 on an AMD EPYC 7763 and 90 on an
     Intel Xeon 8573C, and the Go jobs 20 on an Intel Xeon 6975P-C and 20 on the 9V45.
   - With Compare teams moved, TypeScript's two jobs (205 tests each) took 71 seconds on an
     Intel Xeon 8573C and 70 on an Intel Xeon 6975P-C in #533's own run, and the Go jobs 30
     on an AMD EPYC 7763 and 18 on an AMD EPYC 9V45. In main's run they took 65 on the 8573C
     and 82 on an AMD EPYC 9V74, and the Go jobs 19 on the 9V45 and 22 on the 7763.
   - With Match by match moved, TypeScript's two jobs took 51 seconds (220 tests) on an
     Intel Xeon 6975P-C and 96 (219) on an AMD EPYC 9V74 in #534's own run, and the Go jobs
     14 on an AMD EPYC 7763 and 14 on the 9V74. In main's run they took 70 on the 7763 and 96
     on the 9V74, and the Go jobs 12 on the 7763 and 13 on the 9V74.
   - After #535 added a test, TypeScript's jobs took 47 seconds (221 tests) on an AMD EPYC
     9V45 and 113 (220) on an Intel Xeon 8573C in its own run, and the Go jobs 12 on the
     8573C and 10 on the 9V45. In main's run they took 57 on an Intel Xeon 6975P-C and 124
     on an Intel Xeon 8370C, and the Go jobs 10 and 10, both on the 9V45.
   - With only the two tests left in Go, TypeScript's two jobs (233 tests each) took 60
     seconds on an Intel Xeon 6975P-C and 126 on an AMD EPYC 7763 in #536's own run, and the
     Go jobs 5 on the Xeon and 3 on the 7763. In main's run they took 59 and 96, both on an
     AMD EPYC 9V45, and the Go jobs 2 on an AMD EPYC 9V74 and 2 on the 9V45.
   - TypeScript's halves are uneven, because 79 of the 97 `geometry` tests are in the first.
     #536's run of main was the first since #531 with both halves on one CPU model: the
     second took about 1.6 times as long as the first.
   - The TypeScript job is split in two with Playwright's `--shard`, and logs its CPU model
     as the Go ones did. **Decided:** the two Go jobs stayed apart until they went away with
     `explore_test.go`. After #532, one job's tests would take about 50 seconds on an EPYC
     9V74 (an estimate, by adding the two), and its setup about 120. That wouldn't have
     made #532's run longer, but it isn't worth changing for the sessions that are left.
3. **Go itself. Done:** removed `go.mod`, `go.sum`, `.golangci.yml`, and Go from `mise.toml`,
   `hk.pkl`, CI, and the guides. `renovate.json` had nothing of Go's of its own.

*Check:* the repository has no `.go` files, and every Go test has a new one or a reason it
doesn't.

## Last

Fold what's still true of the design into `publisher/README.md`, and delete the two
static site documents and this plan.
