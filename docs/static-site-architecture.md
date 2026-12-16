# Static site architecture (exploration)

Status: a sketch from a December 2026 discussion. Nothing here is decided or
scheduled. It records the options, what was measured, and what to find out
before designing anything.

## The question

Production is a Go server in a VM on a home Mac, behind a Cloudflare Tunnel.
Cloudflare's cache answers most requests. Before moving the server to a VPS for
reliability: does the site need a server that visitors can reach at all?

[ADR 0003](adr/0003-server-answers-only-fixed-paths.md) already made every page
one of a fixed list of paths that never reads a query string. That is what a
static site is. The server now does three separate jobs:

| Job | When it runs | Needs |
| --- | --- | --- |
| Update data: poll ASA, recalculate clinching | Every 5 minutes; rarely changes anything | SQLite, up to minutes of CPU |
| Render pages | Once per page per data change or deploy | SQLite, templates |
| Calculate visitors' scenarios (`/api/...`) | On demand | The season's matches and xG, 1 to 4 seconds of CPU |

Only the third has to happen while a visitor waits.

## Recommended shape

Publish the rendered site as files instead of caching a server's answers.

```mermaid
flowchart LR
    ASA["ASA API"] --> UPDATER["Updater: sync, recalculate, render all pages"]
    UPDATER <--> DB[("SQLite")]
    UPDATER -->|"upload changed files"| ASSETS["Workers Static Assets"]
    VISITOR["Visitor"] --> ASSETS
    VISITOR -->|"/api/ only"| SCENARIO["Scenario calculation"]
```

- **The updater** is today's scheduler and handlers. When the data revision
  moves, or on a deploy, it requests every page from its own handler in
  process and writes the responses to files. The templates and page code stay
  as they are.
- **Cloudflare serves the files.** Only changed files are uploaded, and a
  version goes live as a unit. Nothing inbound reaches the updater.
- **If the updater is down**, every page stays up and only the data ages.
  Today, an outage leaves up whatever the edge cache happens to hold, for up
  to a week past expiry.

This replaces the tag purges, stale-while-revalidate and stale-if-error rules,
the in-memory page cache, and page load shedding.

## What was measured (December 16, 2026)

This is the off-season, so traffic and update counts are low.

| Question | Finding |
| --- | --- |
| How many pages? | The production sitemap lists 1,999; 1,470 are match pages. Following every link in the Matchday 25 sandbox finds 8,532 files (see below). |
| How big? | 5 to 34 KB gzipped for the nine pages sampled |
| How long to render? | A match page is 17 ms at the median, so all of them take about 25 seconds in sequence |
| What still reaches the server? | 7,119 match-page requests in 14 days. The Free plan's cache drops rarely requested pages, so crawlers keep fetching them again. Files don't have this problem. |
| How often does data change? | 3 edge purges in about 7,100 recorded scheduler ticks |
| How much scenario use? | 55 forecast scenario requests in 14 days; 8 got as far as Turnstile verification |
| How big is the database? | 1.0 GB on disk, but two thirds is free space. Of the rest, about 325 MB is recomputable clinching results and only a few MB is source data. (Local copy, not production.) |

### A full mid-season render

The Matchday 25 sandbox, crawled by following every link from a local server
with the scheduler off:

| Files | Count | Gzipped |
| --- | --- | --- |
| 2026 clinching pages, 6,331 of them for seeding | 6,495 | 39 MB |
| Explore pages and data | 494 | 16 MB |
| Other 2026 pages | 251 | 2 MB |
| Earlier seasons, static files and the rest | 1,292 | 7 MB |
| **Total** | **8,532** | **64 MB** |

- The whole crawl took a little over 5 minutes with 8 requests at a time. That
  includes the crawler's own work.
- **Rendering is repeatable.** After a restart, every file was byte-identical.
- **A sync that finds nothing new still changes 7,235 files (85%).** Copying the
  season's latest match and xG sync records with a later time, and changing no
  data, gave new bytes to 7,233 files and new names to 2 Explore payloads: 57
  MB gzipped. The differences inspected were the "Data last fetched on" footer,
  the sitemap's `<lastmod>`, and the Explore payload's hash, which Explore
  pages link.

Other matchdays weren't counted. Nor was how many files a real result changes.

### Scenario cost

Scenario cost, from `BenchmarkRun16TeamSeason` (50,000 iterations, 120 matches
played) on the development Mac:

| Build | Time per calculation |
| --- | --- |
| Native, one CPU | 1.4 s |
| WebAssembly in Node | 4.1 s |

`forecast`, `simulation`, `clinching` and `scenarios` compile to WebAssembly
unchanged. The simulation's test binary, a rough upper guide for that package
alone, is 2.0 MB gzipped. `internal/app`, which renders the result, does not
compile: 35 of its files import `internal/cache`, which brings in SQLite.

## Cloudflare limits that matter

From Cloudflare's documentation, December 2026:

| | Free | Workers Paid ($5 a month) |
| --- | --- | --- |
| Static file requests | Free, unlimited | Free, unlimited |
| Files per version | 20,000 | 100,000 |
| Worker requests | 100,000 a day | 10 million a month, then $0.30 a million |
| Worker CPU per request | 10 ms | 30 s by default, 5 min at most |
| Included CPU | None beyond that limit | 30 million ms a month, then $0.02 a million |
| Containers | No | 375 vCPU-minutes and 25 GiB-hours a month included |

- Static pages fit the Free plan: Matchday 25 uses 43% of its file limit. Most
  are clinching seeding pages, so watch that count on other matchdays.
- A scenario calculation can't run in a Worker on the Free plan: it needs
  about 400 times the CPU limit.
- On the Paid plan, 4.1 seconds each means about 7,300 calculations a month
  are included, and 10,000 more cost about $0.82. Worker CPUs may be slower
  than the Mac, which would lower that count.

## Where scenarios could run

| Option | Monthly cost | If the Mac is off | Work |
| --- | --- | --- | --- |
| **A. Keep the Go server for `/api/` only**, through the tunnel | $0 | Scenarios fail; pages don't | Least |
| **B. Worker running the Go code as WebAssembly** | $5 | Works | Separate rendering from SQLite; test Go's size, memory (128 MB) and startup (1 s) limits |
| **C. The visitor's browser**, same WebAssembly in a web worker | $0 | Works | The same separation, plus a download of at least 2 MB on first use; slow phones could take much longer than 4 s |

C removes the abuse problem instead of limiting it: nobody can spend our CPU,
so the rate limit, Turnstile and busy responses all go. Fewer iterations would
shorten the wait, at some cost in precision; `TestConvergenceMeasurement`
measures that trade.

For B, keep today's checks (edge rule, canonical query, Turnstile) and add a
spending cap:

- Set `limits.cpu_ms` on the Worker, so one request can't run away.
- Cache answers by canonical URL, as now.
- Workers' rate-limit binding counts per Cloudflare location, not globally. A
  hard daily ceiling needs a counter in a Durable Object.
- Configure the account's Workers spending limit, which can refuse new
  invocations past a threshold.

B and C need the same first step: a scenario package that takes the season's
inputs as data and returns the fragment, without `internal/cache`.

## Where the updater could run

| Option | Cost | Notes |
| --- | --- | --- |
| **Local VM, as now** | $0 | An outage only ages the data. Needs an alert when no update has succeeded for a while. |
| **Cloudflare cron Worker and Container** | Workers Paid, plus usage | Runs the Go binary unchanged. SQLite must be loaded from and saved to R2 around each run, with one run at a time. |
| **Scheduled CI job** | Not checked | Same R2 state problem; schedule punctuality not checked. |
| **Rewritten as Workers, Queues and D1** | Workers Paid | A rewrite of well-tested Go for no visible gain. Not recommended. |

For a Container, the cost depends on memory time. Production has reached about
870 MiB, so `basic` (1 GiB) is tight and `standard-1` (4 GiB) is safer, with
about 6 included hours a month. Starting one every 5 minutes for 30 seconds
would use 72 hours, about $2.40 over the allowance. A small cron Worker that
starts it only when a match is due would use far less.

A VPS would work too, but it is still one machine to patch and watch, and this
split removes the main reason to want one.

## Suggested order

Each step is useful alone, and stopping after any of them is fine.

1. **Publish pages as files, keep `/api/` on the Go server (A).** Gets nearly
   all of the reliability at no added cost.
2. **Move scenarios off the server (C, or B if phones are too slow).** The
   tunnel and public server can then go.
3. **Move the updater, only if local updates prove unreliable.**

## What would change or get harder

- **Every page is rendered on every change**, not just requested ones. Uploads
  stay small only if unchanged pages render to identical bytes.
- **The last-fetched time has to leave the pages.** Publish it in one small file
  that a script reads to fill in the footer, and keep it out of Explore's
  payloads and the sitemap. Otherwise each routine sync uploads most of the
  site again.
- **The clock.** The results-delay notice depends on the hour, so the updater
  must also publish when that changes.
- **Old hashed files.** A page open during a publish may ask for the previous
  `site.<hash>.css` or Explore payload. Keep the last few versions' files.
- **Redirects and headers** (`/`, `/seasons`, old team slugs, 404 pages, the
  Content Security Policy) move from Go to static configuration or a Worker.
- **Telemetry.** Page requests no longer reach Honeycomb, leaving only
  Cloudflare's analytics. Updater and publish traces stay.
- **Publishing a bad render** would replace good pages. Publish only if every
  page succeeded and none was degraded, and keep the previous version for
  rollback.
- **`/cache/status` and its monitor** need a replacement, such as a published
  file with the last successful update time.

## Find out before designing

1. How many files change when one real result arrives, once the last-fetched
   time is out of the pages? That sets the usual upload size and time.
2. Do static assets on a test hostname handle our extensionless paths,
   redirects, 404 page and headers?
3. How long does a scenario take in WebAssembly on a mid-range phone?

## Sources

- [Workers pricing](https://developers.cloudflare.com/workers/platform/pricing/)
  and [limits](https://developers.cloudflare.com/workers/platform/limits/)
- [Static assets billing](https://developers.cloudflare.com/workers/static-assets/billing-and-limitations/)
  and [direct upload](https://developers.cloudflare.com/workers/static-assets/direct-upload/)
- [Containers pricing](https://developers.cloudflare.com/containers/platform/pricing/)
  and [limits](https://developers.cloudflare.com/containers/platform/limits/)
- [Rate-limit binding](https://developers.cloudflare.com/workers/runtime-apis/bindings/rate-limit/)
- Production traffic: Honeycomb `prod`, dataset `nwsl-season`
