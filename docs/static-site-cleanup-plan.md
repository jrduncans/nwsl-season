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
| **F** | Take down the VM, the tunnel, and their keys | Wednesday, December 23, 2026 | **No** |
| **G** | Tidy what was only there to match Go | After E | Yes |
| **H** | Rewrite the browser tests, so no Go is left | After E | Yes |

F needs C first, and nothing else. Two days with the server stopped is enough: in the
offseason there is little traffic and nothing to sync, so a longer wait wouldn't show
anything more. D is the biggest.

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
| `TestPages` "results delay notice" | The static site has its own, `TestStaticSite` "late results" |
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

**One session,** with the owner there to apply the steps. Step 8 waits for its date.

**Nothing here can be undone.** The VM runs only this app; check that again first.

1. Copy the server's database off the VM, and keep it with the local one in `data/`
   somewhere backed up. The records have every match, but not the server's history of
   checks and changes.
2. **Point the DNS record away from the tunnel.** Browsers need a DNS record for
   `nwsl.jrduncans.com` to find Cloudflare at all, and the only one names the tunnel as
   its target. The Workers route answers before the target is used, so the target can be
   anything, but the record has to exist. In `cloudflare-infrastructure`, change its
   `content` to `jrduncans.com`, and keep it a proxied CNAME. The plan has to say
   **updated in place**: a different record *type* is destroyed and made again, which
   would leave the address without an answer. *Check:* the site still works.
3. Remove the tunnel's health alert, and the tiered caching blocks.
4. Take down the VM with `self_hosting`'s teardown script, which deletes its disk.
5. Remove the tunnel, its routes, and `prevent_destroy`. Cloudflare won't delete a
   tunnel that is still connected, so this comes after 4.
6. Revoke the server's keys: cache purge, the tunnel, and the VM's Honeycomb key. Then
   delete their 1Password Environments. The publisher's two keys stay.
7. Move the traffic review skill's Cloudflare half to `cloudflare-infrastructure`, and
   archive `self_hosting`.
8. After February 20, 2027: remove the `load_shed` column from
   `honeycomb-infrastructure`, and the note from the privacy page.

## G. Tidying the Rust

**Three sessions,** after E. The [design](static-site-design.md#getting-there) has the
reasons.

1. What the site shows:
   - Seeds 1 and 4 at the top of the 2016 to 2018 brackets.
   - [Before-kickoff odds on past seasons' match pages](https://github.com/jrduncans/nwsl-season/issues/390),
     which waited for this.
2. How numbers are worked out:
   - A simpler seed for forecasts.
   - Model evaluation with Rust's own logarithm and random numbers, with new evidence.
3. Comments that explain the code by what Go does: about 170 lines name it. This changes
   nothing else.

## H. The last of Go

**Several sessions.** After D and E, the browser tests are the only Go left. Rewrite them,
a few files in each session, against the same made-up matches. In the last one, remove `go.mod`, `go.sum`,
`.golangci.yml`, and Go from `mise.toml`, `hk.pkl`, Renovate, and CI. *Check:* the
repository has no `.go` files, and every Go test has a new one or a reason it doesn't.

## Last

Fold what's still true of the design into `publisher/README.md`, and delete the two
static site documents and this plan.

## To decide

- **The browser tests' new language, before H.** Recommended: TypeScript with
  Playwright's own test runner. The Go tests already use Playwright through an
  unofficial Go port, so the calls carry over nearly one for one, and the runner
  replaces the helpers, sharding, and traces that `e2e/` and CI do by hand.
