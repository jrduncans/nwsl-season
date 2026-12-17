# Static site architecture (exploration)

Status: a sketch from a December 2026 discussion. Nothing is scheduled. It
records the directions chosen so far, the options behind them, what was
measured, and what to find out before designing anything.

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
| Calculate visitors' scenarios (`/api/...`): Forecast Lab, and clinching team pages with assumed results | On demand | The season's matches and xG, 1 to 4 seconds of CPU |

Only the third has to happen while a visitor waits.

## Decisions, in order

Earlier ones constrain later ones. The current languages, storage and split
between pages and data are all open to change where the gain is worth the cost.

| Decision | Where it stands |
| --- | --- |
| 1. Publish finished pages, or data that becomes pages? | Leaning to a mix: finished pages people land on, data files for interactive depth |
| 2. Where do rendering and scenario math run? | Pages are built ahead of time. Scenario calculations run in the visitor's browser, so they need no server. |
| 3. Which languages? | Undecided on purpose. The architecture only needs calculations that can run in a browser, which every option below allows. |
| 4. How fresh must data be, and what must the updater remember? | On matchdays, results and xG appear as soon as possible after ASA has them. Leaning to plain data files as the record. |
| 5. Where does the updater run? | On the Mac to start. Moving it to Cloudflare is worth exploring later, only if the cost is quite small, because the benefit is. |
| 6. How tied to Cloudflare? | Avoiding it is not a priority. Don't couple for no reason, but adopt a Cloudflare feature as soon as it's worthwhile. Moving to another CDN isn't realistic in the foreseeable future. |

### 1. What to publish

| Option | Gains | Costs |
| --- | --- | --- |
| A finished page for every URL | Fast; works for crawlers and link previews; keeps the templates | Every combination is a file, and one shared value can change thousands |
| Data only, drawn by the browser | Few files, tiny updates | Rewrites every page; previews and search need separate handling |
| A Worker building each page on request from data | No pre-rendering, real HTML | Each uncached crawler request runs code again, within 10 ms of CPU on the Free plan |
| **A mix** | Each page gets what suits it | Two ways of building pages |

**Clinching showed why, and is now done.** Its Rest of season and Seeding views
had a page for every list of scenarios: 6,495 pages at Matchday 25.
[#433](https://github.com/jrduncans/nwsl-season/pull/433) replaced them with one
page per team, beside the page for this matchday. That is at most 17 pages, each
linkable and cacheable. A team's page works out its answers as it renders and
stores nothing. Assumed results are its only interactive part. See
[How clinching works](clinching-logic-guide.md#scenario-presentation).

### 3. Which languages

Undecided, with more to consider than is listed here. These are notes for that
choice, not a recommendation.

Go was chosen to learn it for a possible job that didn't happen, so it has no
claim beyond the code that exists. By interest and knowledge the owner would
pick Scala to read and write, or Rust where performance needs it. AI coding
makes a rewrite affordable, so existing Go code is a cost to weigh, not a veto.

**The simulation doesn't decide it.** The same throwaway algorithm in each
language, 50,000 iterations with 120 matches left, on the development Mac:

| Version | Time |
| --- | --- |
| Rust, native | 0.23 s |
| JavaScript in Node | 0.42 s |
| Go, native | 0.42 s |
| Go as WebAssembly | 0.68 s |
| Today's Go simulation, native | 1.1 s |
| Today's Go simulation as WebAssembly | 4.1 s |

Today's version rebuilds the league table for every simulated season and
allocates 2.3 GB doing it; garbage collection costs far more in WebAssembly.
(It also applies the full tiebreak rules and has no playoff bracket here.) Rust
as WebAssembly and Scala.js weren't measured.

| Option | For | Against |
| --- | --- | --- |
| **TypeScript everywhere** | One language and one copy of the rules; the site already has 5,600 lines of JavaScript; runs in browsers, Workers and Node | Clinching search speed untested; whole numbers beyond 53 bits need slower BigInt |
| **Scala, with Scala.js in the browser** | One language and one copy of the rules, in the one the owner reads best | Larger browser bundles likely; a JVM for the updater; smaller ecosystem around Workers |
| **Rust core, TypeScript pages** | Fastest; no garbage collector to ship to the browser | Two languages and a boundary between them; the owner's Rust is basic |
| **Keep Go, add browser TypeScript** | Least work | Two copies of the table rules; no remaining reason to prefer Go |

The search for this matchday's clinching scenarios is the real performance
question: it took up to 2 minutes 14 seconds in the sandboxes, and may run for
10. Port one slice and time it before committing. The answers on team pages take
milliseconds a team in Go.

The Go code is 50,000 lines without tests, but a rewrite covers much less. The
math (standings, brackets, forecasts, simulation, clinching, scenarios,
history) is roughly 12,000 lines, and the server, page cache, rate limiting
and edge purging mostly disappear with a static site. The Go program is also
the test: run both on the same data and compare results.

### 4. Freshness and what the updater remembers

**Freshness is a requirement.** On a matchday the site should show results and
xG as soon as it can once ASA has them. Polling limits exist to be considerate
to ASA and to keep costs down, not because a delay is acceptable. So the
current cadence stays the baseline: while a result or xG is due, one batched
request per resource and stage every 5 minutes.

Today a tick stores the new data and purges the edge cache, and pages render
as they are requested. Publishing files adds time after ASA answers:

| Step | Time now |
| --- | --- |
| Notice the result | Up to 5 minutes, from polling |
| Recalculate clinching | 1 to 7 seconds after a matchday's first result; up to 2 minutes 14 seconds when the next matchday comes up (see [below](#recalculating-clinching)) |
| Render every page | About 3 seconds |
| Upload changed files | Not measured |

Two changes keep this short:

- **Publish in two passes.** First everything a result changes directly
  (standings, fixtures, the match, forecasts and probably clinching team pages),
  with the matchday clinching page marked as recalculating, as the site does
  today. Then that page.
- **Render everything, upload only what changed.** With the clinching scenario
  lists gone, rendering the whole site takes seconds, so nothing has to work out
  which pages a result affects.

**Not everything needs the same speed.** As soon as possible applies mostly to
standings, forecasts and clinching. Explore can follow on its own, slower
schedule (how slow is open). A publish then reuses Explore's last files
unchanged, so Explore may briefly lag the standings; its notes already say how
many matches it covers. Fixtures and match pages weren't named, but they show
the score and are few, so they can go with the fast group.

Clinching pages are now few, but the search behind the matchday page is still the
slowest step. On decision day that page works out its answers as it renders, and
takes little from the search beyond which teams are already out, so a search of
over 2 minutes is nearly all unused. Skipping it then would help today's site
too.

**Separate noticing from publishing.** Asking ASA whether anything is new is
tiny and frequent. Recalculating and publishing is heavy and rare: there
were about 1,500 ASA operations in 60 days, and only those that changed
something need a publish (not counted). They don't have to run in the same
place.

**What to keep.** Matches and xG are about 3.5 MB for 1,588 matches. Keep our
own copy, because ASA can be down or return an incomplete list. Clinching results
can be recalculated, and are small now that only this matchday's are stored.
Check times can be a small note beside the data.

| Where the record lives | For | Against |
| --- | --- | --- |
| SQLite, as now | Proven; all-or-nothing writes | Tied to one disk, or copied in and out each run |
| **Plain files, one per season** (leaning) | Easy to inspect, version and move; a run starts and ends with files | Must prevent overlapping runs, and carry over the rules for rejecting bad ASA data |
| A hosted database such as D1 | Reachable from anywhere | Another service to run and reach over the network, for a few MB |

## Recommended shape

Publish the rendered site as files instead of caching a server's answers.

```mermaid
flowchart LR
    ASA["ASA API"] --> NOTICE["Notice: ask for what's due"]
    subgraph MAC["Mac"]
        NOTICE -->|"something changed"| PUBLISH["Publish: recalculate, build pages and data files"]
        RECORD[("Matches and xG")] <--> PUBLISH
    end
    PUBLISH -->|"upload changed files"| ASSETS["Workers Static Assets"]
    ASSETS --> BROWSER["Visitor's browser, including scenario calculations"]
```

- **The updater** asks ASA for what is due, and when something changed or a new
  build is deployed, rebuilds the pages and data files that could differ. Its
  two halves stay separate, so either can move off the Mac later.
- **Cloudflare serves the files.** Only changed files are uploaded, and a
  version goes live as a unit. Nothing inbound reaches the updater.
- **If the updater is down**, every page stays up and only the data ages.
  Today, an outage leaves up whatever the edge cache happens to hold, for up
  to a week past expiry.

This replaces the tag purges, stale-while-revalidate and stale-if-error rules,
the in-memory page cache, and page load shedding.

## What was measured (December 16, 2026)

This is the off-season, so traffic and update counts are low. Production figures
are from before the clinching change; the sandbox figures after it, unless noted.

| Question | Finding |
| --- | --- |
| How many pages? | The production sitemap lists 1,999; 1,470 are match pages. Following every link in a mid-season sandbox finds about 2,050 files (see below). |
| How big? | 5 to 34 KB gzipped for the nine pages sampled |
| How long to render? | A match page is 17 ms at the median, so all of them take about 25 seconds in sequence |
| What still reaches the server? | 7,119 match-page requests in 14 days. The Free plan's cache drops rarely requested pages, so crawlers keep fetching them again. Files don't have this problem. |
| How often does data change? | 3 edge purges in about 7,100 recorded scheduler ticks |
| How much scenario use? | 55 forecast scenario requests in 14 days; 8 got as far as Turnstile verification |
| How big is the database? | About 5 MB for a compacted sandbox copy with every season. It was 1.0 GB, most of it free space and stored clinching results. |

### A full render

Sandboxes of the 2026 season, crawled by following every link from a local
server with the scheduler off:

| Results through | Files | Of which clinching |
| --- | --- | --- |
| Matchday 18 | 2,037 | 1 |
| Matchday 22 | 2,052 | 16 |
| Matchday 25 | 2,047 | 11 |
| Matchday 26 (decision day next) | 2,047 | 11 |

- Each is about 25 MB gzipped and took about 3 seconds with 8 requests at a
  time. Most files are match pages (1,463) and Explore pages (489).
- **Clinching was nearly all of the old total.** Before #433, Matchday 25 had
  8,532 files (64 MB) and took over 5 minutes.
- **Rendering is repeatable.** After a restart, every file was byte-identical
  (checked before #433).
- **A sync that finds nothing new still changes most files.** Before #433,
  recording a later sync time and changing no data gave new bytes to 85% of
  them. The differences inspected were the "Data last fetched on" footer, the
  sitemap's `<lastmod>`, and the Explore payload's hash, which Explore pages
  link.

### What one result changes

One real result was added to a copy of each sandbox, with the last-fetched times
held still, as if they lived in their own file. Files new or different:

| Results through | Matches unplayed before | All files | Without Explore pages |
| --- | --- | --- | --- |
| Matchday 18 | 75 | 579 | 90 (0.8 MB gzipped) |
| Matchday 22 | 40 | 558 | 69 (0.7 MB) |
| Matchday 25 | 16 | 530 | 41 (0.5 MB) |
| Matchday 26 | 8 | 516 | 27 (0.4 MB) |

By kind, for Utah's 1-0 win over Seattle after Matchday 25, then that match's
xG:

| Files | Result arrives | xG arrives |
| --- | --- | --- |
| Explore pages | 489 | 489 |
| Explore data files | 5 | 5 |
| Match pages | 16 | 16 |
| Clinching | 11 | 10 |
| Forecasts | 6 | 4 |
| Standings, fixtures, schedule difficulty | 3 | 2 |
| **Total** | **530** (17 MB gzipped) | **526** (17 MB) |

- **Explore pages are nearly all of it, needlessly.** Each carries the same
  tables and notes for every season in its HTML, so a 2019 page changes with a
  2026 result. Each also names the data files by content hash. Loading that
  content from the data files, through one small file that names the current
  versions, would leave the pages alone.
- **Match pages explain the rest of the spread.** Each unplayed match's page
  changes too, so a result earlier in the season changes more files.
- Without Explore, a result after Matchday 25 changes 36 files.

### Recalculating clinching

The same sandboxes, on the development Mac:

| Results through | Next matchday, none of it played | After its first result |
| --- | --- | --- |
| Matchday 18 | 2 s | 1 s |
| Matchday 22 | 39 s | 2 s |
| Matchday 25 | 100 s | 4 s |
| Matchday 26 | 134 s | 7 s |

So the long search comes once per matchday, when the previous one's last result
arrives, and results during a matchday are quick. Only the matchday page waits
for its scenarios. Team pages use it mainly to know who is already eliminated,
and most of that is worked out before the search, so they could probably go in
the first pass.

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

- Static pages fit the Free plan easily: about 2,050 files is 10% of its limit.
- A scenario calculation can't run in a Worker on the Free plan: it needs
  about 400 times the CPU limit.
- On the Paid plan, 4.1 seconds each means about 7,300 calculations a month
  are included, and 10,000 more cost about $0.82. Worker CPUs may be slower
  than the Mac, which would lower that count.

## Where scenarios could run

A scenario has two parts. **Fitting** a model uses past seasons and xG, and
doesn't depend on the visitor's assumptions. **Simulating** plays out the
remaining matches many times. Every model in the catalog reduces a match to two
numbers, the expected goals for each side, so fitting can run once per data
update and publish those numbers. The simulation then needs only them, the
results so far, and the same numbers for possible playoff pairings.

Synthetic inputs of that shape for six models are 14 to 17 KB gzipped. A
throwaway JavaScript simulation, timed in Node on the development Mac:

| Remaining matches | 50,000 iterations | 10,000 iterations |
| --- | --- | --- |
| 120 | 0.42 s | 0.08 s |
| 16 | 0.09 s | 0.02 s |

It included a playoff bracket but simplified the tiebreakers, so treat these as
rough. Its speed comes from the algorithm, not the language; see "Which
languages" above.

**Clinching team pages need more than the simulation.** With two or fewer
matchdays left, assuming results also works out what each of the team's results
needs, with tiebreaks: about 1,600 lines of Go beyond the standings and clinching
rules. It takes milliseconds there and wasn't tried in JavaScript. It adds to the
rules a browser version must match.

| Option | Monthly cost | If the Mac is off | Trade-off |
| --- | --- | --- | --- |
| **The browser** (chosen) | $0 | Works | Depends on the language: JavaScript beside Go means two copies of the table, tiebreak and bracket rules; Go as WebAssembly keeps one, with a larger download (0.7 MB gzipped for the throwaway simulation alone) |
| A Worker | $0 to $5 | Works | Needs abuse protection; 10,000 iterations still took 8 times the Free CPU limit |
| Keep the Go server for `/api/`, through the tunnel | $0 | Scenarios fail; pages don't | No rewrite; keeps the public server, Turnstile and rate limit |

In the browser nobody can spend our CPU, so Turnstile, the rate limit and the
busy responses all go. If the rules end up in two languages, shared test cases
can hold them together: one version writes inputs and expected tables, and both
must match.

## Where the updater could run

The Mac, to start. Visitors no longer depend on it, so the only loss when it is
off is that new results wait. Fixing that has some value, but a small one, so
it justifies only a small cost. The other rows are for that later comparison.

| Option | Cost | Notes |
| --- | --- | --- |
| **The Mac** (chosen to start) | $0 | An outage only ages the data. Needs an alert, from somewhere other than the Mac, when no update has succeeded for a while. |
| **Cloudflare cron Worker and Container** | Workers Paid, plus usage | Runs the same program. The record must be loaded from and saved to R2 around each run, with one run at a time. |
| **Scheduled CI job** | Not checked | Same R2 state problem. Matchday freshness needs a punctual schedule every 5 minutes, which hasn't been checked. |
| **Rewritten as Workers, Queues and D1** | Workers Paid | A larger rewrite, for no gain visitors would see. Not recommended. |

For a Container, the cost depends on memory time. Production has reached about
870 MiB, so `basic` (1 GiB) is tight and `standard-1` (4 GiB) is safer, with
about 6 included hours a month. Starting one every 5 minutes for 30 seconds
would use 72 hours, about $2.40 over the allowance. A small cron Worker that
starts it only when a match is due would use far less. Better still, that Worker
could ask ASA itself and start the Container only when something changed.
`standard-1` has half a CPU, so clinching would take longer than on the Mac;
bigger types cost more only while running.

A VPS would work too, but it is still one machine to patch and watch, and this
split removes the main reason to want one.

## Suggested order

Each step is useful alone, and stopping after any of them is fine.

1. **Publish pages as files, keep `/api/` on the Go server.** Gets nearly all
   of the reliability at no added cost. Its prerequisite, cutting clinching to
   one page per team, is done.
2. **Move scenarios into the browser.** The tunnel and public server can then
   go.
3. **Reconsider moving the updater**, if the cost turns out to be quite small.

## What would change or get harder

- **Pages are built whether or not anyone requests them.** Uploads stay small
  only if unchanged pages render to identical bytes.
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
- **Publishing a bad render** would replace good pages. Publish a pass only if
  every page in it succeeded and none was degraded, and keep the previous version for
  rollback.
- **`/cache/status` and its monitor** need a replacement, such as a published
  file with the last successful update time.

## Find out before designing

1. How long does uploading and publishing one result's files take? Test this
   just before building the publish step, not now: putting Explore on its own
   schedule is worthwhile whatever the answer, and changes what to measure.
2. Do static assets on a test hostname handle our extensionless paths,
   redirects, 404 page and headers?
3. How long does the JavaScript simulation take on a mid-range phone, with the
   full tiebreak rules?

## Sources

- [Workers pricing](https://developers.cloudflare.com/workers/platform/pricing/)
  and [limits](https://developers.cloudflare.com/workers/platform/limits/)
- [Static assets billing](https://developers.cloudflare.com/workers/static-assets/billing-and-limitations/)
  and [direct upload](https://developers.cloudflare.com/workers/static-assets/direct-upload/)
- [Containers pricing](https://developers.cloudflare.com/containers/platform/pricing/)
  and [limits](https://developers.cloudflare.com/containers/platform/limits/)
- [Rate-limit binding](https://developers.cloudflare.com/workers/runtime-apis/bindings/rate-limit/)
- Production traffic: Honeycomb `prod`, dataset `nwsl-season`
