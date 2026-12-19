# NWSL by the Numbers

NWSL by the Numbers is a website built in Go for browsing NWSL seasons,
standings, matches, schedule difficulty, playoff qualification, and
probabilistic season forecasts.

The application keeps a local SQLite cache of data from [American Soccer
Analysis (ASA)](https://www.americansocceranalysis.com/), so ordinary page
requests read locally and do not contact ASA. A background scheduler refreshes
the configured season and recalculates derived xG, qualification, and
clinching-scenario data as the cache becomes stale. Standings are calculated
from the cached matches when a season page or CLI report is requested.

## Features

- Cache-only season catalog and page-preserving season selection on standings and results.
- Public regular seasons, playoffs, Challenge Cup group/knockout stages, and
  2024-2026 Challenge Cup finals, grouped by season with per-stage readiness.
- Verified source-backed knockout brackets with empty and partial `TBD` slots,
  extra-time and shootout facts, xG, and chronological match fallbacks.
- Season overview with results, upcoming matches, model-based match outlooks, standings, goals, and xG.
- Per-match and total standings views for seasons with uneven schedules.
- Standings stat toggle with Goals and xG (ordered by xPoints). Non-penalty xG has
  no standings view: ASA publishes no non-penalty xPoints, so npxG lives in Explore,
  league history, and match results.
- Phase-aware presentation: upcoming seasons emphasize the schedule, active
  seasons retain the full explorer, and completed or historical seasons focus
  on standings and results without empty remaining-schedule controls.
- Verified playoff place thresholds: top four for 2016–2019, top six for 2021–2023,
  and top eight for 2024–2026.
- Remaining schedule difficulty with raw, venue-adjusted, and relative
  schedule-load-adjusted comparisons.
- Qualification proofs for the Shield, a home playoff game, and the playoffs.
- Actionable clinching and elimination scenarios for the next slate, plus late-season
  score conditions and per-team playoff seeds and opponents with fixed-result filters.
- Forecast Lab with Current Pace, Results Poisson, and xG Poisson models,
  including the selected recovery-time and accumulated-load adjustment, a
  non-default variant that rates teams on non-penalty xG, and Championship
  odds from a simulated playoff bracket.
- Shareable forecast URLs with fixed match outcomes and optional model comparison.
- Explore workspace with interactive regular-season scoring trends, signed
  goals-minus-xG gaps, goal distributions, selected goal-bin trends, a sortable
  season table, within-season team comparisons, six-stat team rankings with league-size context, signed gap rankings, an actual
  versus expected team outlier plot, a scored-versus-allowed quadrant chart with
  goals, xG, and connected goals/xG modes, within-season team scoring trends with match
  values and 3/5/10-match rolling averages for goals and xG, and team history with floating league ranges
  for goals scored, goals allowed, and goal differential against xG, plus actual
  points against ASA's retrospective expected points (xPoints).
- Light and dark themes that follow the device setting. Every color is a named
  custom property on `:root` in `internal/app/static/site.css`; the dark theme
  redefines them under `prefers-color-scheme: dark`, and charts read them when
  they draw (a theme change reloads chart pages, whose state is in the URL).
  The palette is a cousin of jrduncans.com: a deep teal header and footer,
  cool neutrals, teal for data, and a watermelon accent that marks where you
  are (the current page in the nav and the stripe under the title band). The
  token comments in `site.css` give each color's role.
- Selected states follow one rule. Watermelon marks where you are: the
  current nav page, the selected tab in a tab row (a 3px underline in
  `--accent-mark`: `#c93a55` on the light page, `#ff6b81` on dark; 4px in
  the bright shade for Explore's section tabs in the title band), and the
  chosen option of a segmented control that picks what a chart, table, or
  list is **about** (the stat or question, or which matches or scenarios;
  where the tab fixes the stat, whether it is plotted as actual, expected, or
  both), filled watermelon. A card shows at most one such **subject picker**,
  first among its controls; tab rows sit a level above it. A **setting**
  changes *how the same subject is drawn or counted* (chart form, an added
  line beside the ones always shown, units, smoothing, filters); its chosen option is a solid ink fill (page text
  color behind, page color as text). Switches that are on are teal, radio groups that stay
  radio buttons mark the chosen one in ink, and a selected segment is always a
  full fill, never a colored bottom edge on a rounded segment (a tab row's
  underline sits on square tabs with no fill). The `segmented` template marks a
  subject picker with `segmented-subject` (an `exploreSegmentGroup` with
  `Subject`); `segmented-tabs` draws a radio group as a tab row. The guide that
  owns each page records how its controls are classified.
  `TestColorThemes` checks each palette applies and that text meets WCAG AA
  contrast in both themes on the pages most at risk.
- Every page opens with a full-width title band under the header: the page
  title, a description where there is one, and on season pages the Season and
  Competition dropdowns. The header's wordmark is an inline SVG drawn as
  shapes, so it looks the same on every device and loads nothing extra. Its
  letters are outlines of the Saira typeface (italic for NWSL, upright for
  BY THE NUMBERS), generated by `scripts/brand_mark.py`; see the site icon
  notes under [Runtime and deployment](#runtime-and-deployment).
- One type scale, four font weights, and four corner shapes, also named
  custom properties on `:root` in `site.css` (`--text-*`, `--weight-*`,
  `--radius-*`; Head to head's record tiles on phones 360px or narrower are
  the one exception); chart text reads the sizes and weights when charts
  draw. Final scores and standings points sit one step above the text around
  them. Tables, result lists, and Explore's chart cards sit on the page with
  no box: each starts under a 3px rule in the text color (a table's caption
  sits above it), except a list or chart that opens a page right under its
  header (Community, Model evaluation), which needs no rule; column heads are small uppercase muted text above a 1px
  text-color rule, and rows are split by hairlines. Only bracket slots, the
  match card, grid tiles, and form fields keep a border; a group of controls
  that needs grouping gets a soft full fill instead. Nothing framed sits
  inside another frame. No rounded box carries a colored border on one edge
  (a side stripe, or a colored bottom edge on a pill): emphasis is a full
  fill, weight, or an icon, and warnings are full tinted callouts. A tab
  row's underline under plain text and a full-width rule are fine.
- Displayed negative numbers use a true minus sign (U+2212 `−`), as wide as
  the `+` on positive signed values, so signed columns line up. A value that
  rounds to zero shows no sign (`0.00`). Go builds this text with the helpers
  in `internal/app/number_text.go`; `explore.js` has matching helpers and also
  gives Chart.js's default numeric ticks the minus sign. JSON numbers, data
  attributes that scripts parse, and URL state stay ASCII.
- Health and cache-status endpoints for operators.

The current rules configuration covers the 2026 regular season: 16 teams, 240
matches, and eight playoff places. A refresh rejects an incomplete or uneven
known match inventory, preserving the prior complete cache. On startup, the
scheduler also begins loading any missing public source-backed catalog stages;
current-season work takes priority and the historical requests are bounded and
sequential. During that one-time startup bootstrap, follow-on batches wait five
seconds rather than the normal refresh interval, so an incomplete archive does
not linger in the UI. For an overdue match, the scheduler also checks ASA's
match-specific endpoint so a result can arrive before the season collection
catches up. Qualification indicators are suppressed when the cached match
inventory is incomplete.

## Quick start

Go 1.26 or newer is required. For local development, install
[Mise](https://mise.jdx.dev/) and provision the repository's tools:

```sh
mise install
mise run engine-build
mise exec -- go run ./cmd/server
```

`go.mod` remains the module's Go compatibility declaration; Mise provisions
the matching Go release for local development. CI continues to read the Go
version from `go.mod` through `actions/setup-go`.

Visit <http://localhost:8080>. With the default configuration, the current
season is available at
<http://localhost:8080/seasons/2026/regular-season>, the season catalog is at
<http://localhost:8080/seasons>, and Forecast Lab is available at
<http://localhost:8080/seasons/2026/regular-season/forecast>.
The historical forecast comparison is available at
<http://localhost:8080/model-evaluation>.
Explore is available at <http://localhost:8080/explore>. It groups views by
scope: Compare teams (every team in one season, and the default view), Team
profile (Rankings, Match by match, and Season by season), and League trends
(scoring trend, goal distribution, and scoring table across seasons). Compare
teams compares actual and expected goals or points
for a selected regular season, including an outlier plot with expected values
on the horizontal axis and actual values on the vertical axis. Scored vs allowed
plots goals or xG in four quadrants around average dividers; its combined mode
connects each team's goals and xG points. More scored and fewer allowed moves
up/right. The square chart grows with the screen up to the page width, without
widening the page. Comparisons use per-match values by default, with a total
option for the selected season. Season
by season charts one team's goals, xG, points, and xPoints per match across regular
seasons, with a sortable season table. Optional league context shows every team's
seasonal rate, the team's rank, and completed-season records with inspectable
holders. Explore's xPoints
describe recorded matches; they are distinct from Forecast Lab's projected
final points. A Penalties control (Included or Excluded) switches Explore
between official goals and xG and non-penalty goals and npxG; points and xPoints
always include penalties. Completed-match results with a penalty add an npxG
line beside their xG.
Match by match follows one team through a regular season. Scoring balance
pairs scored and allowed in aligned goals and xG panels. With smoothing off,
mirrored venue bars show scored up and allowed down, with All / Home / Away
record and xG tiles; rolling mode keeps its lines. Goals vs xG shows goals minus xG in separate Scored and Allowed bar
panels with All / Home / Away totals when smoothing is off, and keeps paired
actual and expected lines in rolling mode; Margins pairs goal margin and xG
margin in two bar panels when smoothing is off, with All / Home / Away record
and xG tiles. Rolling Margins keeps its two lines. Points vs xPoints compares
earned match points with ASA's retrospective xPoints. Benchmarks shows
Goals, xG, Points, or xPoints with a team-average reference plus an optional
league, playoff-team, top-4, Shield-team, or best-team comparison. Completed
seasons use final standings groups and the Shield winner. Active seasons use
the default Forecast Lab model's projected final standings for playoff and
top-4 groups, and highest Shield probability for the favorite. Group averages
weight by recorded match appearances. Means, membership, and coverage are
inspectable without JavaScript. Per-match values and 3/5/10-match rolling
averages use separate line-chart modes. Before a rolling window fills,
averages use all matches played so far. Missing xG or xPoints leaves gaps in
every affected window.

Useful endpoints:

- <http://localhost:8080/healthz> — process health check.
- <http://localhost:8080/cache/status> — latest cache attempt and success.
- `/seasons` — redirects to the current season, like `/`.
- `/seasons/:season/:stage` — canonical season or factual stage overview;
  bracket-capable stage roots render the verified bracket.
- `/seasons/:season/:stage/fixtures` — results and remaining matches.
- `/seasons/:season/:stage/schedule-difficulty` — remaining schedule comparison.
- `/seasons/:season/:stage/clinching` — qualification and slate scenarios.
- `/seasons/:season/:stage/clinching/:team` — one team's chance of each season
  outcome, and what it needs once two or fewer matchdays are left.
- `/seasons/:season/:stage/forecast` — interactive forecast simulation.
  These three redirect to the stage page once the stage is decided (see
  [Competitions "Decided stages"](docs/competitions-guide.md#decided-stages)).
- `/model-evaluation` — interactive historical forecast evaluation, linked
  from every page's footer. Each stage's former
  `/seasons/:season/:stage/model-evaluation` URL redirects there. Its
  Measure, Show and Seasons controls are settings: each redraws the same
  comparison measured another way.
- `/explore` — league scoring charts, sortable season table, team performance
  vs xG or xPoints, and team history; each view has its own page,
  `/explore/<view>`, and the team views a page per team, such as
  `/explore/season-by-season/portland-thorns` (see
  [How Explore works](docs/explore-guide.md)).
- `/community` — links to other NWSL analysis sites and the community around
  them, written into its template; every page's footer links to it.
- `/privacy` — what Cloudflare, Honeycomb and the server record about visits
  and how long each keeps it; every page's footer links to it. Update it when
  telemetry, logging or a provider's retention changes; the server log's 30
  days is the VM's journald limit, set in the `self_hosting` repository. It
  always links Cloudflare's Turnstile Privacy Addendum: turning the Turnstile
  check on doesn't refresh the edge's copy of the page.
- `/sitemap.xml` — every stage page, match page, Explore view and Explore
  team page; requires `NWSL_PUBLIC_URL` (see "Runtime and deployment").

## Pitchfork development server

This repository includes a Pitchfork configuration for the local server. It
reserves port 8080, automatically bumps to the next available port when
needed, and passes the resolved port to the Go process. The reverse proxy keeps
the browser URL stable at `https://nwsl.localhost:7777`.

From the repository root, register the project once and start the supervisor:

```sh
pitchfork proxy add nwsl --dir "$PWD" --daemon server
pitchfork supervisor start
pitchfork start server
open https://nwsl.localhost:7777
```

Port 7777 does not require `sudo`. If a system-level Pitchfork supervisor is
already running, stop it once with `sudo pitchfork supervisor stop`, then run
the user-level `pitchfork supervisor start` above so the normal CLI can manage
the daemon without elevated privileges. Restart the supervisor after changing
the proxy settings in `pitchfork.toml`.

Useful lifecycle commands:

```sh
pitchfork status server
pitchfork logs server --tail
pitchfork restart server
pitchfork stop server
```

The checked-in proxy settings avoid privileged keychain and `/etc/hosts`
operations, so the user-level supervisor can start without `sudo`. Run
`pitchfork proxy trust` once if your browser or curl does not trust the local
CA, then reload the URL. The proxy slug is stored in the user-level Pitchfork
config; the repository’s `pitchfork.toml` contains the shared port, readiness,
retry, watching, and proxy settings.

### Linked worktrees

The daemon runs `scripts/dev-server`. In the primary checkout it serves the
long-lived `data/` cache with the scheduler on. In a linked Git worktree it
first runs `scripts/dev-data`, which seeds the worktree's own `data/` with a
snapshot of the primary cache, and then starts with the settings in
[`mise.worktree.toml`](mise.worktree.toml): `NWSL_SYNC_SCHEDULER=false` unless
already set, so any number of worktree servers make no ASA requests. A
worktree has no `config.env`, so its server sends no telemetry. Pitchfork gives each
worktree its own namespace, a bumped port, and a proxy hostname that
`pitchfork status server` prints.

`scripts/dev-data` refreshes a shared staging copy in the primary checkout's
`data/snapshot/` at most hourly and clones it into each worktree; on APFS the
clones share disk blocks until written. To pick up newer primary data, stop the
worktree server, run `scripts/dev-data --refresh`, and start it again. If the
primary server is stopped, the copy still works, but `scripts/dev-data` warns
that the data may be old. A worktree server never recalculates derived data such
as clinching scenarios, because that repair runs inside the scheduler.

### Season sandboxes

Each sandbox is a watched server for this checkout's code against a fixed copy
of the 2026 season in the git-ignored `data/` directory:

| Start | Results through | Shows |
| --- | --- | --- |
| `pitchfork start server-md18` | Matchday 18 | No team can clinch or be eliminated yet |
| `pitchfork start server-md22` | Matchday 22 | Some clinches and eliminations, with five matchdays left |
| `pitchfork start server-md25` | Matchday 25 | Two matchdays left |
| `pitchfork start server-md26` | Matchday 26 | Decision day |
| `pitchfork start server-playoffs` | Final table, with synthetic Matchday 27 results | Seeded bracket and Playoffs Forecast Lab |

The address is `https://server-md25.nwsl-season.localhost:7777`, with the
daemon's name first; `pitchfork status <daemon>` prints it. Stop one with
`pitchfork stop <daemon>`. Sandboxes skip `config.env` and the scheduler, so they
never sync newer results, and starting one never resets its copy. In a linked
worktree, the first start copies the sandbox from the primary checkout's `data/`
into the worktree; later changes to either copy don't reach the other. Each
daemon's settings are in `mise.<name>.toml`, such as
[`mise.md25.toml`](mise.md25.toml); `mise -E md25 x -- <command>` runs any other
command against the same copy.

After changing clinching logic, recalculate a matchday copy's stored results
without contacting ASA. The restart reloads them:

```sh
mise -E md25 x -- go run ./cmd/sync -season 2026 -recalculate -force
pitchfork restart server-md25
```

To prepare a copy again, or for another matchday:

1. With its server stopped, copy the primary cache with SQLite's backup API:
   `sqlite3 data/nwsl-season.sqlite ".backup 'data/matchday25/nwsl-season.sqlite'"`.
   `sqlite3 data/matchday25/nwsl-season.sqlite vacuum` then shrinks it to a few
   megabytes.
2. Reset later 2026 Regular Season fixtures to `PreMatch` with no scores, played
   minutes, or xG. Keep every fixture: without them qualification reports an
   incomplete schedule.
3. Clear that stage's copied qualification and scenario history.
4. Publish the edited fixtures through `cache.DB.ReplaceSeason`, which rebuilds
   their snapshot identity and venue summary. Direct SQL edits alone fail the
   cache's consistency check.
5. Recalculate as above.

The copies use the current fixture schedule, so they don't recover exactly what
ASA published at the time. The playoff copy instead completes the eight
Matchday 27 games as **synthetic 1–0 home wins** with 90 played minutes and no
xG, and needs no recalculation. Its scores, seeds, and forecasts are
hypothetical: open `/seasons/2026/playoffs` or
`/seasons/2026/playoffs/forecast`.

## Configuration

| Environment variable | Default | Purpose |
| --- | --- | --- |
| `NWSL_HTTP_ADDR` | `127.0.0.1:8080` | Full address on which the server listens. |
| `HOST` | `127.0.0.1` | Host used when `NWSL_HTTP_ADDR` is unset. |
| `PORT` | `8080` | Port used when `NWSL_HTTP_ADDR` is unset. |
| `NWSL_DATA_DIR` | `data` | Directory containing the SQLite cache. |
| `NWSL_ASA_BASE_URL` | `https://app.americansocceranalysis.com/api/v1` | ASA API root used by the server's scheduler and as the `sync -base-url` default. Must be an absolute `http` or `https` URL with a host name and no user information, query string, or fragment; override it only to point at a local fake ASA in tests. |
| `NWSL_PUBLIC_URL` | `https://nwsl.jrduncans.com` | Absolute site root, including any proxy mount path, used for the share image URL in social sharing tags, canonical links, and the sitemap. Same validation as `NWSL_ASA_BASE_URL`. |
| `NWSL_SYNC_SCHEDULER` | `true` | Set to `false` to serve the existing cache without starting the scheduler, which is the server's only ASA caller. Development worktrees do this automatically. |
| `NWSL_SYNC_SEASON` | `2026` | Season refreshed automatically by the server. |
| `NWSL_SYNC_STAGE` | `Regular Season` | Competition stage refreshed automatically. |
| `NWSL_SYNC_CHECK_INTERVAL` | `5m` | How often the scheduler checks cache freshness. |
| `NWSL_SYNC_COMPLETION_GRACE` | `2h` | Time after kickoff before an unfinished match is stale. |
| `NWSL_SYNC_TIMEOUT` | `2m` | Maximum duration of one ASA refresh and cache transaction. |
| `NWSL_HISTORY_RETENTION` | `2160h` (90 days) | Retention period for superseded operational history. |
| `NWSL_FORECAST_CONCURRENCY` | `4` | Maximum concurrent uncached Forecast Lab requests. |
| `NWSL_FORECAST_TIMEOUT` | `15s` | Maximum computation time for one uncached forecast request. A simulation that has started runs to its end, usually well under a second; the limit applies before the next one. |
| `NWSL_EXPLORE_CONCURRENCY` | `2` | Maximum concurrent Explore page and payload renders. |
| `NWSL_REQUEST_TIMEOUT` | `30s` | Deadline for any one HTTP request, which then gets `503`. It must exceed `NWSL_FORECAST_TIMEOUT`. |
| `NWSL_MAX_IN_FLIGHT` | `64` | Maximum HTTP requests handled at once; more get `503` straight away. Too low a value turns away real visitors, so tune it against production traffic. |
| `NWSL_CLOUDFLARE_ZONE_ID` | unset | Cloudflare zone whose edge cache the scheduler and `cmd/sync` purge after a sync changes data (see "Runtime and deployment"). Set it together with `NWSL_CLOUDFLARE_CACHE_PURGE_TOKEN`, or neither. |
| `NWSL_CLOUDFLARE_CACHE_PURGE_TOKEN` | unset | Cloudflare API token with only the Zone > Cache Purge > Purge permission on that zone. Keep this secret out of the repository. |
| `NWSL_BROWSER_SCENARIOS` | `true` | Forecast Lab (regular-season and playoffs) and clinching team pages calculate scenarios in the visitor's browser, and ask the scenario endpoint only if that fails. `false` sends them all to the endpoint. |
| `NWSL_TURNSTILE_ENABLED` | `false` | `true` makes the scenario endpoint require a Cloudflare Turnstile token (see "Runtime and deployment"), and requires the two keys below. Production sets it to `true`; turning the check off is changing it to `false` and deploying. |
| `NWSL_TURNSTILE_SITE_KEY` | unset | Cloudflare Turnstile widget site key. Ignored unless `NWSL_TURNSTILE_ENABLED=true`. |
| `NWSL_TURNSTILE_SECRET` | unset | That widget's secret key, used to verify tokens. Ignored unless `NWSL_TURNSTILE_ENABLED=true`. Keep this secret out of the repository. |
| `HONEYCOMB_API_KEY` | unset | Enables OpenTelemetry trace and exception-log export directly to Honeycomb. Keep this secret out of the repository. Takes precedence over `OTEL_EXPORTER_OTLP_ENDPOINT`. |
| `HONEYCOMB_API_ENDPOINT` | `https://api.honeycomb.io` | Honeycomb ingest endpoint; use `https://api.eu1.honeycomb.io` for the EU instance. Must be `https`, except a loopback collector (`localhost`, `127.0.0.1`, `[::1]`), since the API key travels in a header. |
| `OTEL_SERVICE_NAME` | `nwsl-season` | Service name shown in Honeycomb, the same for the server and `cmd/sync`. Leave it unset outside tests. |
| `OTEL_RESOURCE_ATTRIBUTES` | unset (local: set by `mise.toml`) | Comma-separated OpenTelemetry resource attributes, such as deployment environment and instance identity. |
| `OTEL_METRICS_EXPORTER` | unset | Set to `otlp` to enable native OpenTelemetry HTTP metrics. |
| `OTEL_LOGS_EXPORTER` | unset | Set to `none` to disable exception-log export. |
| `OTEL_EXPORTER_OTLP_ENDPOINT` | unset | Without `HONEYCOMB_API_KEY`, exports traces, exception logs and (with `OTEL_METRICS_EXPORTER=otlp`) metrics over OTLP/HTTP to this collector, such as `http://127.0.0.1:4318`. The per-signal `OTEL_EXPORTER_OTLP_*_ENDPOINT` variables also work. |
| `OTEL_EXPORTER_OTLP_PROTOCOL` | `http/protobuf` | This application uses OTLP/HTTP; set explicitly when configuring an exporter. |

Forecast requests that exceed the concurrency limit, and forecast
computations that exceed their timeout, receive `503`. Explore derives
everything it can from the archive once, at startup and after each sync that
changes stored rows, so a page costs a few milliseconds and megabytes (see
[How Explore works "Archive snapshot"](docs/explore-guide.md#archive-snapshot)).
An Explore page or payload request still waits up to 2 seconds for one of the
`NWSL_EXPLORE_CONCURRENCY` render slots, then receives `503` with
`Retry-After`, as a backstop against crawler bursts. Redirects and invalid
selections answer without waiting for a slot. Clinching team
pages with two or fewer matchdays left, and the clinching page on decision day,
share two render slots the same way, because they work out their answers as they
render (see
[How clinching works "Render limit"](docs/clinching-logic-guide.md#render-limit)).
The server also applies
connection limits independently of any reverse proxy. During startup, it also
calculates and keeps the zero-assumption result for every Forecast Lab model in
the process-local result cache, so the initial request for each model can be
served without running a simulation. Warming uses the Forecast Lab slots, and
waits for one that a live request holds instead of skipping its model. A
missing or unusable match cache only skips this warm-up; it does not prevent the server from starting. Later
successful match or xG cache changes refresh those baseline results; no-op
checks leave the warmed cache intact.

## Observability

The server and `sync` command create OpenTelemetry traces for HTTP routes, ASA
API calls, scheduled cache checks and refreshes, cache reads and writes,
qualification and scenario calculations, and Forecast Lab simulations. Every
ASA request is a downstream HTTP child span regardless of whether it was
started by the server or the maintenance command. Each failure is emitted as
exactly one correlated OpenTelemetry exception log record, with the error
message and stack trace retained off the span itself. Application `slog`
output goes to stdout or stderr and to the OpenTelemetry log pipeline,
correlated to the active trace.

In production the server listens on loopback behind Caddy, which drops any
trace headers a visitor sends and passes its own `traceparent`, so each
request's server span is a child of Caddy's proxy span. The header's sampled
flag doesn't decide whether the server traces the request: Caddy traces every
request, and the server makes its own sampling decision. Below about 20
requests a second it traces every request. Above that it traces one request
in N, with N set from the requests seen in the current and previous second,
so a flood keeps about 20 traces a second; Caddy's span for an unsampled
request then has no children. Every span the server records for a sampled
request carries N as `SampleRate`, which Honeycomb uses to weight counts,
averages and percentiles, so queries over request spans still estimate all
traffic. Run
without a proxy that drops visitors' headers, a sender's `traceparent` would
make the server span a child of the sender's span. Background work (the scheduler, sync runs) is
always traced and carries no rate (`internal/telemetry/sampling.go`). Logs
are never sampled. A rare event in a flood can still go untraced, so the
server-errors alert counts `nwsl.http.server_error` logs, one for each
server-error response other than load shedding, rather than request spans.

Error spans and exception logs use the same low-cardinality `error.type`
classification: `canceled`, `timeout`, `invalid_argument`, `invalid_data`,
`conflict`, `upstream_failure`, `storage_failure`, `calculation_failure`, or
`_OTHER`. The separate `nwsl.error.code` attribute identifies the operation
that detected the failure, such as `sync.run` or
`scheduler.planning_snapshot`; together they describe
why and where a failure occurred. Error wrapping preserves this classification,
and cancellation or timeout takes precedence over the broader operation class.

Exception severity describes impact independently from `error.type`. Failures
that terminate an operation are `ERROR`; failures deliberately absorbed as a
retryable or partial result are `WARN`; and ordinary context cancellation is
`DEBUG`. Expected synchronization contention is recorded as span outcome
`conflict` without an exception event. `FATAL` is reserved for a process
boundary that actually shuts down the application.

The trace data is deliberately wide rather than pre-aggregated. Page requests
record the season, stage, match snapshot, cache age, match inventory, and
xG availability. Sync traces include their trigger, data-change counts, and
independent xG/qualification/scenario outcomes. Forecast spans record the
selected model plus the iteration, team, match, xG-observation, playoff-place,
and fixed-assumption counts; calculation spans add the scoped match and
season outcome counts. They do not include individual assumed results.

The source-controlled [telemetry catalog](docs/telemetry/README.md) defines the
intended names, types, and meanings using OpenTelemetry semantic conventions.
OpenTelemetry Weaver validates the registry and generates its checked-in
domain reference documentation and Go conventions for shared, HTTP, cache,
forecast, qualification, scenario, scheduler, and synchronization telemetry. Its
[Honeycomb query cookbook](docs/telemetry/honeycomb-query-cookbook.md) provides
focused investigation recipes. CI regenerates both artifact sets in a temporary
directory, fails on drift, and prevents production code from bypassing the
generated conventions. It also runs a deterministic Weaver Live Check against
signals exported by a fake-ASA sync and local-SQLite page request through a
development-only Collector bridge.

Local development remains silent and does not make telemetry network calls
until an exporter is configured. Metrics are optional; traces and their
correlated exception logs are enough to investigate a reported problem in
Honeycomb at this project's scale.

To send traces and exception logs to Honeycomb, create an **ingest API key** in
the corresponding Honeycomb environment, then set it only in that runtime
environment. The key is the only telemetry setting that belongs in a secret
store:

- Every program reports as the `nwsl-season` service, so nothing sets
  `OTEL_SERVICE_NAME`. Sync runs from `cmd/sync` carry `nwsl.sync.trigger`
  `cli` or `backfill`.
- Locally, [`mise.toml`](mise.toml) sets
  `OTEL_RESOURCE_ATTRIBUTES=deployment.environment.name=test,service.instance.id=macos-dev-shell`
  in mise-activated shells, tasks, and Pitchfork daemons. It is harmless
  where no key is set, and CI's E2E telemetry step sets its own value.

```sh
HONEYCOMB_API_KEY='your-ingest-key' go run ./cmd/server
```

`service.version` is populated automatically from the Go build's VCS metadata.
It identifies the exact source version in a built binary, including a `-dirty`
suffix when the build contains uncommitted changes. Set `service.version` in
`OTEL_RESOURCE_ATTRIBUTES` only when you deliberately need to override that
value (for example, with a release tag).

Locally, the ignored `config.env` holds only the test environment's key:

```dotenv
HONEYCOMB_API_KEY=your-test-ingest-key
```

In production the VM runs an OpenTelemetry Collector on loopback, which holds
the Honeycomb key and forwards to the production environment, so the app's
environment names the collector (`OTEL_EXPORTER_OTLP_ENDPOINT`) instead of
holding a key; the self-hosting repository owns that environment. The collector keeps
the app's resource attributes and its spans' `SampleRate`. If it is down, the
exporters retry briefly and then drop that telemetry; serving is unaffected.
The collector lives in the self-hosting repository.

`service.instance.id` identifies *where the process runs*, not the release.
Use a stable, human-readable name for the shell and VM; change it only when an
environment is replaced. The API key or collector chooses the Honeycomb
environment, while the resource attributes remain useful for filtering and
comparing telemetry.

For Honeycomb's EU instance, also set
`HONEYCOMB_API_ENDPOINT=https://api.eu1.honeycomb.io`. Set
`OTEL_METRICS_EXPORTER=otlp` to export the HTTP metrics that the instrumentation
produces. Metrics use native OTLP routing; do not configure an
`x-honeycomb-dataset` header. The process flushes pending telemetry for up to
10 seconds during graceful shutdown.

### 1Password Environments

All commands load an optional `config.env` from their current working directory
before reading configuration. This makes it suitable for a 1Password
Environment-managed file. The file is read line by line, which is required for
1Password's local `.env` file pipe. The checked-in
[`config.env.example`](config.env.example) has the supported shape; the real
`config.env` is ignored by Git.

```dotenv
HONEYCOMB_API_KEY=your-ingest-key
```

Use `NWSL_CONFIG_FILE=/path/to/config.env` when the 1Password-managed file is
elsewhere. Environment variables already supplied by the process take
precedence over file values. 1Password also supports provisioning an
Environment's variables directly to a subprocess with `op run`, or resolving a
templated configuration file with `op inject`; this application is compatible
with either approach. See [1Password's secrets-in-scripts guide](https://developer.1password.com/docs/cli/secrets-scripts/).

## Command-line tools

Refresh the local ASA cache:

```sh
go run ./cmd/sync -season 2026
```

Use `-force` to rebuild qualification and scenario results even when completed
derived-data batches already exist. Use `-require-xg` when an xG refresh
failure should make the command exit nonzero.

Recalculate qualification and clinching scenarios from the last successful
match snapshot without contacting ASA:

```sh
go run ./cmd/sync -season 2026 -recalculate
```

Print standings from the local cache:

```sh
go run ./cmd/standings -season 2026
go run ./cmd/standings -season 2026 -order total
```

The server automatically bootstraps missing historical catalog seasons in the
background. To force-refresh and evaluate all required historical seasons with
one explicit command:

```sh
mise run model-evaluation
```

It fetches the 2016–2019 and 2021–2025 regular seasons from ASA, including xG,
then evaluates every Forecast Lab model with the leakage-safe historical
walk-forward runner. To only load or only evaluate, use:

```sh
mise run backfill-evaluation-data
mise run backtest
```

Both `model-evaluation` and `backfill-evaluation-data` ask before contacting
ASA; `mise run --yes <task>` answers for you.

The default protocol alternates the eligible completed seasons so both windows
span the league's history: 2017, 2019, 2022, and 2024 are development seasons;
2016, 2018, 2021, 2023, and 2025 form the five-season final test. Development
results may guide new model versions and fixed constants; final-test results
alone decide the recommended model. Pooled results are descriptive only. A
model changed after inspecting final-test results is a new version and needs
later untouched seasons for a new final test.

The runner refuses to replace the checked-in evidence unless every requested
season passes its data audit and each final-test season has at least 95% xG
coverage. This prevents a partial cache from producing a misleading report. For
inspection only, `-allow-incomplete` writes an incomplete diagnostic report
without claiming a complete evaluation.

The evaluator can also be invoked directly after the 2016–2025 regular seasons
have been synced into the same cache:

```sh
go run ./cmd/backtest
```

Candidate development can score only explicitly selected target seasons while
retaining every requested season as cutoff-safe chronological history. This is
important for models whose league baseline uses earlier seasons: removing the
held-out seasons entirely would also remove legitimate historical inputs from
later development forecasts. Development diagnostics must use external output
paths and remain incomplete evidence:

```sh
NWSL_CONFIG_FILE=/dev/null go run ./cmd/backtest \
  -db data/nwsl-season.sqlite \
  -score-seasons 2017,2019,2022,2024 \
  -comparison-window development \
  -allow-incomplete \
  -json /tmp/model-development.json \
  -markdown /tmp/model-development.md
```

To score an experimental model beside the standard catalog, register it in
`forecast.DevelopmentCandidates` and pass its ID with `-candidates`
(comma-separated). The flag is accepted only for filtered runs whose
scored seasons are all development seasons.

Unselected seasons are audited and may supply only information that existed
before a scored cutoff; they do not generate model metrics. A filtered run
is restricted to the development window, cannot replace the checked-in
evaluation evidence, and cannot make a final-test claim. Experimental candidates
remain outside the user-facing Forecast Lab catalog; a frozen candidate enters
the standard evaluator only after its final-test run is explicitly authorized.
Historical kickoff times come from the currently cached schedule rather than an
as-of schedule reconstruction, so a retrospective reschedule remains a
limitation for schedule-dependent candidates.

The runner audits each season, uses daily UTC cutoffs (so same-day results cannot
train one another), simulates each remaining season, calculates proper scoring
rules and calibration, and applies the precommitted paired-bootstrap selection
rule. It writes machine-readable evidence to `docs/model-evaluation-v1.json`
and a readable summary to `docs/model-evaluation-v1.md`. The default evaluation
uses 20,000 iterations and 10,000 resamples; the generated artifact records the
exact values used for a particular run. Use `-generated-at` for byte-stable reruns and
`-json`/`-markdown` to write elsewhere while testing.

The sync command also supports `-db` for an explicit SQLite path and
`-prune-history-before` for one-off cleanup of superseded run history. The
server and sync command must use the same persistent `NWSL_DATA_DIR` when they
share a cache.

## Build and verify

Project tasks are [mise tasks](https://mise.jdx.dev/tasks/) in
[`mise.toml`](mise.toml); `mise tasks` lists them with descriptions.
`mise run check` runs every [hk](#git-hooks) check across the repository, including
formatting and golangci-lint (with `gosec` and vet). `mise run verify` runs
check, test and test-e2e in that order; run `mise run e2e-install` once first.
Narrower tasks such as `mise run test-clinching` and `mise run test-explore`
suit iteration, and `mise run test ::: race` runs several tasks in one command.
`mise run race` runs the tests with the race detector, `mise run vuln` scans
dependencies for known vulnerabilities, and the
[telemetry guide](docs/telemetry/README.md) covers the telemetry checks.
`mise run build` creates the binaries.

### Git hooks

[hk](https://hk.jdx.dev/) runs checks from `hk.pkl`; install its hooks once
with `hk install --mise`.

| When | Runs |
| --- | --- |
| Commit (staged files; fixes are applied and staged) | Go: golangci-lint fmt and run, `go fix`, `go mod tidy`. Workflows: arbitre. Shell: shellcheck, shellharden, shfmt. Python: ruff and ruff format. Rust: `cargo fmt`, clippy, and cargo-deny's license and source checks. Telemetry: `mise run telemetry-check-code`, and `mise run telemetry-check-generated` (fixed by `mise run telemetry-generate`). Any file: REUSE licensing (`scripts/reuse-lint`, against `REUSE.toml`), typos (settings in `_typos.toml`), gitleaks on staged changes, whitespace, final newlines, line endings, byte order marks, merge-conflict markers, case conflicts, broken symlinks, shebang/executable agreement, files over 500 KB. Commits to `main` are refused. |
| Push | gitleaks on every pushed commit, `mise run engine-build`, `go test ./...`, and `govulncheck ./...`, and `mise run test-engine` when the season engine or its test data changed |
| CI | The `hk` workflow runs `mise run check`, which covers every commit check except the `main` guard; Test runs the Go and season engine tests, race and E2E; Telemetry Live Check runs `mise run telemetry-live-check` (needs Docker); Vulnerability check runs `mise run vuln` daily, on pushes to `main`, and on pull requests that change Go files or modules, and `mise run engine-audit` alongside it |

For coding agents, `hk agent hooks --target claude-code` (or `--target codex`)
prints a Stop hook that runs `hk run check --safe` on modified files when the
agent finishes, covering sessions that end without a commit. It passes in
projects without hk, so it can go in user-level agent settings.

`hk check --all` (or `mise run check`) runs the commit checks across the whole
repository, and `hk fix --all` applies their fixes. `HK_SKIP_STEPS=<step>`
skips one step for a single command.

### Test layers

| Layer | Owns | Command |
| --- | --- | --- |
| Go unit and integration | Proof engine, sync and cache invariants, forecasts, Explore calculations | `mise run test` |
| Season engine | Clinching answers and forecast chances, against exact calculations and the recorded answers of the Go code it replaced ([engine/README.md](engine/README.md)) | `mise run test-engine` |
| Go HTTP contract | What the server sends: escaping, relative links, headers and CSP, status codes, no-script fallbacks, cache-only fallback | `mise run test` |
| JS geometry units | Pure chart geometry in `explore-geometry.js`, run in the browser | `mise run test-e2e` |
| Browser tests | What a user sees after JavaScript runs: interactions, URL state, keyboard, 1280px and 390px, no console errors | `mise run test-e2e` |
| Fake-ASA journeys | Sync to page, against `internal/asatest` | `mise run test-e2e` |

Build test data with `internal/apptest` (seeded cache scenarios) and
`internal/asatest` (fake ASA server).

Choose the layer by the assertion: what the server sends is a Go test; what a
user sees after JavaScript runs is a browser test. Domain logic never moves
into browser tests. Tests never call the real ASA API.

Browser tests use installed **stable Google Chrome**, headless with Chromium's
sandbox explicitly enabled. Install Chrome separately, keep it updated, run
`mise install` for the pinned Node.js runtime, then `mise run e2e-install` for the
matching Playwright driver. That task does not download bundled browsers or
use Playwright's bundled Node.js. Re-run it after upgrading `playwright-go`.
Tests never download anything and print the actual browser, driver and Node.js
versions when they start. `PLAYWRIGHT_NODEJS_PATH` can select another maintained
Node.js executable; otherwise the tests require `node` on `PATH`.
`NWSL_E2E_CHROMIUM` selects an explicitly managed Chrome/Chromium executable
instead of the stable Chrome channel. It still requires Chromium's sandbox;
there is no fallback to an unsandboxed launch. Neither path uses your personal
Chrome profile: each test has fresh cookies and storage. Browser downloads
and service workers are disabled. Chrome's system color scheme is pinned to
light, so a Mac set to dark mode can't make Explore reload mid-test; tests
that need dark ask for it per browser context.

All test browser HTTP traffic passes through a local proxy that permits only
application fixture servers registered by `newBrowserServer`. Unrelated
loopback ports, external origins, HTTPS tunnels and WebSocket upgrades are
rejected, including after redirects. Club logos are fulfilled from the local
stub. New application fixture servers must use that helper. This proxy is a
browser traffic guard, not an OS network boundary: arbitrary test code,
Playwright's driver and a compromised browser process still need an outer
sandbox or disposable VM to constrain their access. Do not use this test
browser setup to browse untrusted websites.

Seed data comes from `internal/apptest`; to look at a scenario by hand, run
`NWSL_CONFIG_FILE=/dev/null go run ./cmd/preview -scenario teams`.
Every top-level browser test runs in parallel, and test servers simulate
1,000 forecast seasons instead of 50,000; the `e2e` package comment explains
both. CI uses the stable Chrome preinstalled on the GitHub runner image,
which GitHub updates with the image (about weekly), and the Node.js version in
`mise.toml`. Downloading the newest Chrome on every run made each E2E job
depend on a 150 MB download that the Playwright installer doesn't retry; the
installer now runs only as a fallback for an image without Chrome. The
browser tests print the Chrome version they ran. Chrome updates may reveal
compatibility changes; validate them with `mise run verify` rather than
keeping a vulnerable browser for reproducibility.

The daily vulnerability workflow covers Go dependencies and the season engine's
crates, and Renovate's weekly updates cover both, GitHub Actions and the tool
versions in `mise.toml`, including Node.js. `govulncheck` does not scan the external Chrome/Node.js binaries
or vendored JavaScript. Maintain Chrome through its updater and review Node.js
security releases when updating the pin in `mise.toml`. Vendored JavaScript
versions and upstream sources are listed in
[`internal/app/static/vendor/README.md`](internal/app/static/vendor/README.md).
Keep production credentials out of test environments. For untrusted code,
use a disposable VM or container without home-directory mounts, SSH-agent or
Docker sockets, and enforce network access outside the agent too. A Git
worktree alone does not provide that isolation.

CI splits E2E across two runners, each taking every other top-level test in
name order, and runs each half with `-parallel=12`. A
[four-run CI comparison](https://github.com/jrduncans/nwsl-season/actions/runs/39189725215)
measured default parallelism at 247.69s and 262.22s, versus 143.53s and 238.87s
with twelve concurrent tests. Both twelve-way runs were faster; runner
variation means the roughly 25% average improvement is not a guaranteed gain.
The suite is CPU-bound, and runner CPU models vary enough to change its time
by 40%, so each job logs its CPU model; compare runs on the same model.
Playwright tracing snapshots the DOM on every action and slowed the suite by
about a quarter, so CI reruns only failed tests with `NWSL_E2E_TRACE_DIR` set
and uploads those traces.
Each `E2E` job uploads its `go test -json` output and lists its slowest tests
in the job summary. Test durations can overlap and include subtests, so use the
package duration to compare total suite time. With the `HONEYCOMB_CI_API_KEY`
secret set, each job also exports a trace of its tests, fixture builds, page
visits and the server's sync spans to Honeycomb; see
[Telemetry catalog "CI traces"](docs/telemetry/README.md#ci-traces).
Tests that only read a season share one fixture (`sharedFixture`), built before
the tests start. The scheduler journey allows up to five minutes for startup
planning and clinch publication on a busy runner. Both waits finish as soon as
their condition holds.
`python3 -m unittest discover -s scripts -p 'test_*.py'` checks the summary
script, which is also exercised in CI.

`mise run build` creates host-platform server, sync, and back-test binaries in `bin/`.
`mise run build-linux` creates Linux binaries; ARM64 is the default target and
`--arch amd64` selects x86_64:

```sh
mise run build-linux
mise run build-linux --arch amd64
```

Building compiles the season engine to `internal/engine/engine.wasm`
(gitignored) first via `mise run engine-build`.

## Runtime and deployment

This repository builds the application binaries. A separate deployment
environment is responsible for machine provisioning, process management,
proxy/TLS configuration, configuration delivery, and backups.

The server answers only paths from a fixed list (see
[ADR 0003](docs/adr/0003-server-answers-only-fixed-paths.md)). A reverse proxy
may forward a mount path unchanged (`/nwsl-season/seasons/...`): the mount path
is the path of `NWSL_PUBLIC_URL`, the server accepts only that prefix (any
other prefix, a repeated one included, is a 404), and every link and redirect
stays page-relative, so the browser stays under the mount. Build each page
link with `relativeURL` from the page's own path, never as a bare
`seasons/...`.

Any 404 and the redirects from `/`, `/seasons` and a renamed team's old slug
are cached at the edge with the page tags, so a data invalidation clears
them. 404s stay a day when the server purges by tag, otherwise 5 minutes.

A page path that names no page, or a page whose season, team, match or model
doesn't exist, gets the site's "Page not found" page with a 404 status and
links back to the standings and Explore. Static files, Explore's data, the
scenario endpoint, the sitemap and paths outside the mount path answer a
plain-text 404.

The server renders each page once per data update
(`internal/app/page_cache.go`). Since the set of pages is fixed and no page
depends on a query string, a page is identified by its path (as escaped on the
wire, which is what the router matches), the cache's page revision and the
build. The page revision (`cache.DB.Revisions`) is the newest
id of the source refresh audits and the match, xG, qualification and scenario
runs, so it moves with every write any process makes that a page can show; it
also carries the hour, for the one input read from the clock (which unfinished
matches the results-delay notice counts). The revision is read at most once a
second and shared by that second's requests. A page that misses waits for a
render already running for the same key, so a burst of requests for one page
costs one render. A complete page is kept, compressed with gzip and zstd, in
about 64 MiB of memory, least recently served first out; a degraded page
(below), an error, a redirect or a 404 is never kept. The page routes,
`/sitemap.xml` included, go through it; Explore's and Forecast Lab's data, the scenario endpoint,
static files and operator endpoints don't. If the revision can't be read,
pages render as before, uncached. Every kept page carries a weak ETag from the
same key, so a revalidation of an unchanged page (`If-None-Match`, compared
weakly, ignoring the `-gzip` or `-zstd` a compressing proxy appends) gets a
`304` with the page's cache headers and no render, even after a restart. A
`HEAD` request is answered from the same kept page without a body (and without
decompressing one to measure it); one that misses renders the page once, which
the requests after it use. Pages built from modified or unknown source get a random build, so their tags
never match. With the edge refreshing in the background, these save origin
work rather than visitor time. Request spans record which way a page was
answered in `nwsl.http.page_cache`. A new input to a page must be in the key,
or the page must call `markDegraded` when it can't vouch for it.

The server compresses only the pages it keeps; the TLS-terminating proxy
compresses everything else. In production that is Caddy, which serves
responses with zstd or gzip (checked October 2026; it adds no caching headers)
and passes on responses already encoded, so it no longer compresses most
pages. Judge page weight by the compressed transfer size, not the raw HTML:
Explore is about 1.3 MB raw but about 190 KB over the wire. Repeated text such
as embedded JSON compresses well, so raw size overstates its cost.
Every page carries a description plus Open Graph and Twitter card tags for
link previews. The preview image, `internal/app/static/share.png`, is rendered
from `assets/share-image.svg`, which draws the header's wordmark five times
larger. Its absolute URL comes from `NWSL_PUBLIC_URL`, and it is the one static
file served with `Cross-Origin-Resource-Policy: cross-origin` so other sites
can show it.
The site icon's source is `internal/app/static/favicon.svg`, which pages link
directly. `favicon.ico` (16, 32 and 48 px) is rendered from it, and the 180 px
`apple-touch-icon.png` from `assets/apple-touch-icon.svg`, the same design as a
full square tile because iOS rounds the corners itself and would fill
transparent ones with black. Browsers also request both from
the site root, so the server answers `/favicon.ico` and
`/apple-touch-icon(-precomposed).png` there too, cached for a day.
The letters in the header mark, the icons' N, and the share image are outlines
of Saira (SIL Open Font License; `REUSE.toml` records it), so the site still
loads no web font. `uv run scripts/brand_mark.py` fetches the variable fonts
from google/fonts at a pinned commit into `work/fonts/`, checks their SHA-256
sums, shapes the text with HarfBuzz for kerning, and rewrites the mark in
`internal/app/templates/partials.html`, both icon SVGs, and
`assets/share-image.svg`. Its constants set the layout: NWSL in Saira Italic
weight 800, width 125, scaled so its ink spans the mark's 115 units; the
outlook bar 3 units below; and BY THE NUMBERS 3 units below the bar in Saira
weight 600, width 125, with a 7-unit cap height, tracked evenly to the same
width. After running it or editing an SVG, re-render the images with
`rsvg-convert -w 1200 -h 630 assets/share-image.svg -o internal/app/static/share.png`,
`rsvg-convert -w 180 -h 180 assets/apple-touch-icon.svg -o internal/app/static/apple-touch-icon.png`,
and
`rsvg-convert -w 256 -h 256 internal/app/static/favicon.svg | magick - -define icon:auto-resize=48,32,16 internal/app/static/favicon.ico`.
Page links to static files carry a content hash in the file name
(`/static/site.<hash>.css`). A request with the current hash is cached for a
year as `immutable`; the plain name revalidates against the hash as its ETag;
an old hash, which only a page cached before a deploy still links, gets a
60-second redirect to the current name. Explore's payloads follow the same
rule (`/explore/data/all.<hash>.json`). Browsers revalidate a plain name, but
the edge keeps it until the next invalidation of its tag: `nwsl-page` for a
static file, which a deploy invalidates, and `nwsl-explore` for an Explore
payload. Pages link only hashed names, so plain ones come from crawlers and
scrapers, which would otherwise reach the server with every request. The
server never lists a directory
under `/static/`; it answers `404`.

`/cache/status` queries the cache several times per request, so the server
shares one successful response among the requests of a second, the way it
shares the revision read; a write from the server's own scheduler expires it,
and a failure is never kept.

A failed page or `/cache/status` request shows a fixed message, never the
error itself, which can name files, tables or queries. The cause goes to
telemetry as a page-load error.

Pages tell shared caches how long to keep them
(`internal/app/cache_headers.go`). Browsers get `Cache-Control: public,
max-age=0`. Cloudflare reads a separate `Cloudflare-CDN-Cache-Control` header
ahead of `Cache-Control` and strips it before responses reach visitors.
Production's cache rule stores a page for that header's `max-age`, and stores
nothing without a lifetime in one of the two headers. How long depends on
whether the server purges the edge cache when data changes (below):

| Pages | Cache-Tag | Edge lifetime with purging | Without purging | `stale-while-revalidate` |
| --- | --- | --- | --- | --- |
| Current and future seasons, other pages outside a season, and `/sitemap.xml` | `nwsl-page,nwsl-live` | one day | 15 minutes | 5 minutes |
| Earlier seasons | `nwsl-page` | one week | one day | one day |
| Explore (`/explore` and every path under it) | `nwsl-explore` | one day | 15 minutes | 15 minutes |
| `/robots.txt`, `/community`, `/privacy` and static files requested without their hash | `nwsl-page` | one day | 15 minutes | 5 minutes |

A `304` from the page cache carries its page's policy and tags. Errors, other
redirects, `/healthz`, `/cache/status` and other non-page
responses are `no-store` and carry no tag. Cloudflare strips
`Cache-Tag` before responses reach visitors.

After a purge or expiry, the first request for a page gets the cached copy
(`CF-Cache-Status: UPDATING`) while Cloudflare fetches the new one in the
background, one fetch per page, as long as the request comes within the
`stale-while-revalidate` window. Since February 2026 Cloudflare does this
asynchronously on the Free plan too, so no visitor waits on a render, and a
page is stale for about one render after its data changes. A page nobody
requests within the window still makes its next visitor wait for one render.

While the server is down or answering with a `5xx`, the edge answers with its
cached copy of a page (`CF-Cache-Status: STALE`) instead of the error, for up
to a week past that copy's expiry (`stale-if-error=604800`). This covers only
pages the edge still holds: on the Free plan, rarely requested pages drop out
early, and a URL nobody requested before the failure still gets the error.
The edge policy leaves out two things that would switch this off:

- `s-maxage`, which per RFC 9111 forbids a shared cache to serve a stale copy
  (Cloudflare ignores both `stale-while-revalidate` and `stale-if-error`
  beside it).
- The zone's Always Online setting, which also makes Cloudflare ignore both
  directives. It is off, pinned in the cloudflare-infrastructure repository.

`stale-if-error` doesn't cover Cloudflare's own `524` timeout, which comes
when the origin answers nothing for 125 seconds (Cloudflare's proxy read
timeout).

So that overload ends in a cached page rather than an error, everything
between the edge and the application answers it with a `5xx` the edge can
replace, well before that timeout. In December 2026 a crawler flood got 429s
(which the edge passes straight to visitors), 502s while the app restarted,
and requests that hung for minutes. Now:

- Every load-shedding refusal is `503` with `Retry-After`, never `429`: a
  full render limit (above), a full Forecast Lab, or more than
  `NWSL_MAX_IN_FLIGHT` requests at once (`internal/app/request_bounds.go`).
  A refused request keeps its span's `5xx` status but carries
  `nwsl.http.load_shed`, naming the limit, and logs neither an exception nor
  `nwsl.http.server_error`, so alerts can tell shedding from failures.
- Every request ends within `NWSL_REQUEST_TIMEOUT` (30 seconds, above the
  15-second forecast timeout), with a `503` if its handler hasn't finished.
  The handler's context is canceled, and the request keeps its in-flight slot
  until the handler returns, so the cap counts work still running. The
  server's write deadline is 5 seconds longer.
- The deployment's proxies end a request before Cloudflare does, so the edge
  receives an error it can cover (a Caddy `504` is covered; a `524` is not),
  and retry for a few seconds while the app restarts instead of returning an
  immediate `502`. They also get a higher CPU weight than the app, so they stay
  responsive while it saturates the CPU, and the service sets `GOMEMLIMIT`
  below its memory limit; the server logs the limit it runs with at startup.
  Those settings live in the deployment repository.

A page the edge kept from before a match finished can be missing its result,
so season pages show a "results may be delayed" notice once a match should
have finished but isn't final (see
[How standings and schedule difficulty work "Results delay notice"](docs/standings-and-schedule-guide.md#results-delay-notice)).

A degraded page is a `200` that a later request could render better: one that
left something out after a forecast failed (including one refused or timed out
on a busy server) or a cache read failed, or that shows data the cache has since
replaced. Nothing purges it once the server can do better, so instead of the
lifetimes above its edge policy is `public, max-age=60,
stale-if-error=604800`, with its tag: long enough to keep a burst off a busy
server, short enough that the full page soon returns. It has no
`stale-while-revalidate`, so once it expires the next visitor waits for the
better page rather than getting the degraded one again. A degraded page still
beats an error while the server is down. The redirect from `/` and `/seasons`
is degraded the same way when the regular-season snapshot can't be read: it
falls back to the regular season, which is wrong right after the sync that
certifies the playoff seeds, and that sync's purge has already happened.
When adding a page that carries on
past such a failure, call `markDegraded` (`internal/app/cache_headers.go`)
there. Leave it out where the omission follows from the data and a retry would
repeat it.

Every page sends `max-age=0`, so browsers always revalidate and an edge hit
answers without reaching the server. Every purge is Cloudflare's
invalidation (soft purge): the edge keeps the page but marks it stale, so the
next request fetches it from the server, and a failed fetch falls back to the
stale copy. A hard purge would delete it and leave nothing to serve. The
deployment purges the `nwsl-page` and `nwsl-explore` tags after each deploy,
so a new version's pages show at once while content-hashed static files and
Explore's versioned data stay cached. When `NWSL_CLOUDFLARE_ZONE_ID` and
`NWSL_CLOUDFLARE_CACHE_PURGE_TOKEN` are set, the scheduler also purges by tag after a tick that changes cached data (any
inserted, updated or deleted team, game or xG row, or new clinching data): a
change in the configured season purges `nwsl-live`, and a change in any other
season purges `nwsl-page`, since pages read other seasons' data (forecasts
read earlier regular seasons). Standings, results, Forecast Lab and
clinching then show new data within one tick. A changed team, game or xG
row in any season also purges `nwsl-explore`, but at most every 10 minutes
and only after the tick has rebuilt Explore's snapshot, so on a matchday
Explore lags live data by up to about 15 minutes and re-renders its pages
once per batch of changes instead of after every result. Every tag a tick
owes goes in one request. A purge that fails is retried on the next tick,
and requests are at least a minute apart to stay inside the Free plan's
limit of 5 tag purges a minute, shared with deploys; edge expiry bounds
staleness if purging stops working. `cmd/sync` purges `nwsl-page` and
`nwsl-explore` after any mode that can write data. The running server notices changed rows at the next request for
Explore or a clinching score comparison, rebuilds what it derived from the old
ones in the background and treats pages rendered meanwhile as degraded (see
[How Explore works](docs/explore-guide.md)). Without the two variables, as in
local development, nothing is purged and the shorter lifetimes apply, so new
data can take up to 15 minutes to appear. A handler that sets its own
`Cache-Control` keeps it, as the static and Explore data handlers do; their
versioned URLs need no purge.

The runtime requires:

- Exactly one server instance.
- A writable, persistent `NWSL_DATA_DIR`, restricted to the service user
  (`0700` is recommended). The application uses that mode when it creates the
  directory, but operators must tighten any existing directory themselves.
- Network access to ASA for scheduled or operator-triggered refreshes.
- Graceful delivery of `SIGINT` or `SIGTERM`.
- Permission to bind `NWSL_HTTP_ADDR`.

The sync binary is a maintenance command, not a second long-running service.
Run it as the same operating-system user as the server and point it at the
same SQLite data directory so it can share the sync lease safely. A reverse
proxy should monitor `/healthz` and `/cache/status`.

Query strings never reach the server's pages. A Cloudflare Transform Rule
(URL rewrite), kept in the separate `cloudflare-infrastructure` repository
(`rules.tf`), empties the query string of every request except the scenario
endpoint's (`/api/...`), before the cache, so a request with any query shares
the cache entry of the request without it. The rule replaces the earlier
redirect rule for Explore sorts, which named each sort parameter and view path.

`/robots.txt` asks crawlers to stay off the scenario endpoint (`/api/`) and
repeats that in named groups, because in production Cloudflare prepends its
managed AI-crawler rules to this file, including a `User-agent: *` group with
`Allow: /`, and some crawlers read only the most specific group that names them
(`Amzn-SearchBot`, `KeenableBot`, `meta-webindexer`). Explore's own links
carry choices only after `#`, which crawlers don't request, and its pages
render the same for any query (see
[How Explore works](docs/explore-guide.md#view-paths)).

### Scenario endpoint

Forecast Lab (regular-season and playoffs) and clinching team pages calculate
scenarios in the visitor's browser (see
[Forecast Lab guide "Reproducible, shareable scenarios"](docs/forecast-lab-guide.md#reproducible-shareable-scenarios)
and [Clinching logic guide "Assumed results"](docs/clinching-logic-guide.md#assumed-results)).
The scenario endpoint is their fallback, so a request to
`/api/seasons/{season}/{stage}/forecast` or
`/api/seasons/{season}/{stage}/clinching/{team}` usually means a browser
couldn't (or `NWSL_BROWSER_SCENARIOS=false`). Its requests are the only ones that start a simulation on
demand. Pages come from a fixed list
of paths per data update and never read their query, so no link a crawler can
follow starts a calculation. A scenario travels after `#`; when falling back, the page's script
requests it from the scenario endpoint, the page's own path under `/api/`
(`/api/seasons/2026/regular-season/forecast?p=…`), and swaps in the returned
HTML fragment.
Its defenses, in the order a request meets them:

- **At the edge**, Cloudflare rules in the `cloudflare-infrastructure`
  repository (`rules.tf`) apply to `/api/` only. One custom rule blocks
  verified bots (`cf.client.bot`) and any request without
  `Sec-Fetch-Site: same-origin`, which browsers send on the page's own fetch
  and nothing following a link sends. The zone's single rate-limit rule (the
  Free plan allows one) counts `/api/` requests per IP.
- **In the server** (`internal/app/scenario_api.go`), the same `Sec-Fetch-Site`
  check answers `403`, and so does a missing or rejected Turnstile token (see
  "Turnstile check" below). An empty query is `400`, and so is any query that isn't
  the one canonical spelling the page writes, so each scenario has one
  cacheable URL. The empty-query check, and a query that doesn't encode back to
  itself, are refused before Siteverify is asked; the exact canonical form is
  checked once the page has parsed the scenario. Invalid, duplicate or over-limit scenarios are `400` and stale
  ones `409`, before any simulation.
- **At most two scenario calculations** run at once process-wide; a cached
  result needs no slot. A request that finds both busy gets `503` with
  `Retry-After` and `nwsl.http.load_shed=forecast`, and the page keeps its
  baseline and says scenarios are busy.
- `/robots.txt` disallows `/api/` in every group, and endpoint responses carry
  `X-Robots-Tag: noindex`.

Successful answers are cached like the page they belong to (`nwsl-live` for
the current season), keyed by the canonical URL.

**Turnstile check.** Production requires a Cloudflare Turnstile token on
every scenario request that reaches the server, because the edge rules stop
crawlers but not scripts: any script can send `Sec-Fetch-Site`, a scraper
spread over many IPs stays under the per-IP rate limit, and the calculation cap
keeps the server up but not scenarios available. The widget is a **Managed**
widget for `nwsl.jrduncans.com`, created in the Cloudflare dashboard rather
than Terraform, because `cloudflare-infrastructure` commits its state file,
which would hold the secret. Its mode can change in the dashboard without new
keys. The nwsl-season 1Password Environment holds `NWSL_TURNSTILE_ENABLED=true`
and both keys (`NWSL_TURNSTILE_SITE_KEY`, `NWSL_TURNSTILE_SECRET`) for good.
The check is off by default, so local servers, which set none of these, run
without it.

- **In the page** (`standings.js`), the widget renders with
  `appearance: interaction-only` and `execution: execute` into the scenario
  status box. The check starts on the visitor's first use of the scenario
  controls: opening Forecast settings, which gives it a head start before a
  comparison is chosen, using the scenario builder, the playoff scenario form
  or clinching's assumed results, or a button that applies a scenario. These
  carry `data-scenario-controls`. Switching the view, the season pickers and
  explainers don't start it, so visitors who never try a scenario don't load
  Cloudflare's script. Tokens are single use, so each uncached scenario request takes a
  new one, sent in `X-Turnstile-Token`; `refresh-expired: auto` replaces a
  token left unused for 5 minutes. The page keeps the site key once a scenario
  root has shown it, so an answer the edge cached before the check was on,
  whose root has none, can't turn the check off. Most visitors see nothing. A visitor
  Cloudflare is unsure about sees "Confirm you're human to load this
  scenario" and a checkbox in the status box, and nothing else on the page
  moves. A failed check, or one that gets no answer within 30 seconds while
  Cloudflare isn't asking the visitor anything, keeps the baseline and says
  "Couldn't verify this browser" with Try again and Clear scenario; so
  does a `403` from the server.
- **In the server**, Siteverify checks each token once. A missing or rejected
  token is `403`, and so is an answer below 500 that isn't a verdict (a
  rate-limit or block page, an empty body). When Siteverify itself fails (a
  network error, a timeout after 5 seconds, a 5xx or its `internal-error`
  code), the request goes on: the calculation cap and the rate limit still
  protect the server. The request
  span records `nwsl.scenario.turnstile.outcome` (`success`, `missing`,
  `rejected` or `siteverify_error`) and Siteverify's
  `nwsl.scenario.turnstile.error_codes`; a `scenario.turnstile.verify` span
  wraps the call, and a fail-open outage or an unreadable answer also logs
  `nwsl.scenario.turnstile.verify.exception`. Siteverify's `hostname` isn't
  compared with the site: the widget's hostname list in the dashboard already
  limits where tokens are issued. The call follows redirects only to
  Siteverify's own host, since its form carries the secret; the ASA and
  Cloudflare purge clients follow the same rule (`internal/redirect`).
- With the check on, the Content Security Policy also allows
  `https://challenges.cloudflare.com` for scripts and frames. Edge-cached
  answers are served without a check, which costs nothing. Turnstile's
  pre-clearance cookies would need a WAF challenge rule and aren't used.

To turn the check off, change `NWSL_TURNSTILE_ENABLED` to `false` in the
1Password Environment and run a full deploy (`scripts/deploy-service.sh`;
`update-service.sh` keeps the installed environment). Deploys purge the edge
cache, which matters because pages embed the site key, but Cloudflare can
still serve a copy cached before the deploy (`cf-cache-status: UPDATING`)
once per URL while it fetches a fresh one. To judge
whether it works, compare the share of `missing` and `rejected` outcomes with
`success` on `/api/` requests, and `503`s with `nwsl.http.load_shed=forecast`.
To judge whether it hurts real visitors, compare interactive and
non-interactive solves in the dashboard's Turnstile analytics (the Free plan
keeps 7 days; the Honeycomb outcome is the long-term record) and watch
`siteverify_error` counts and the verify span's latency.

When `NWSL_PUBLIC_URL` is set, `/robots.txt` ends with a `Sitemap:` line for
`/sitemap.xml`, so crawlers reach deep archive pages without following links
there. The sitemap lists, by canonical URL, the pages each public stage's
navigation links to, its model evaluation where the forecast is available,
every match page, each Explore view's page, the team views' team pages, and
Compare teams' and Match by match's past-season pages (see
[`internal/app/sitemap.go`](internal/app/sitemap.go)). A stage with no fixtures,
such as playoffs not yet scheduled, is left out until a sync adds its matches.
Each URL's `<lastmod>` is the stage's last successful sync in the current
season and the date of its last match in earlier seasons, so crawlers can tell
that old seasons haven't changed. It omits `<priority>`, which Google ignores.
Without `NWSL_PUBLIC_URL` it can't name absolute URLs and returns 404.

Every page names its own path, with the query string dropped, as
`<link rel="canonical">`, so old query links and fixture choices don't become
separate indexable pages. The
link is absolute when `NWSL_PUBLIC_URL` is set and relative otherwise. Error
pages name none. `render` fills it in from the request through the
`pageHead` every page type embeds (see
[`internal/app/canonical.go`](internal/app/canonical.go)).

Each page also builds its own `<title>` and meta description, which the Open
Graph tags reuse, from data its handler already has
([`internal/app/page_meta.go`](internal/app/page_meta.go)): "2025 NWSL
standings", "2026 NWSL results and fixtures", or the score, or the date for an
upcoming match, so a match title says which meeting it is. The title keeps the
" · NWSL by the Numbers" suffix only when the whole fits within 60 characters,
and descriptions stay under 155. Page headings are unchanged. Error pages keep
the generic site description.

The server sets a strict Content Security Policy and related browser hardening
headers on every response (see
[`internal/app/security_headers.go`](internal/app/security_headers.go)). Pages
may load only same-origin scripts and stylesheets, images only from the site
and ASA's club-logo host, and fetch only same-origin data (Explore's and
Forecast Lab's payloads, and the scenario endpoint). With
`NWSL_BROWSER_SCENARIOS` on, they may also compile WebAssembly
(`'wasm-unsafe-eval'`, which doesn't allow `eval`) and run same-origin workers.
With the Turnstile check on, scripts and
frames may also come from `https://challenges.cloudflare.com`. Adding a new resource origin requires updating that policy. The proxy should pass these headers through unchanged. It owns
`Strict-Transport-Security`, because HTTPS is terminated there.

The cache database is stored at
`NWSL_DATA_DIR/nwsl-season.sqlite`. The application retains refresh history for
operations and recovery, and automatically prunes superseded history after a
successful sync according to `NWSL_HISTORY_RETENTION`. Back up the SQLite data
directory even though the current season data can be rebuilt from ASA.

## License

The code and documentation are under the [MIT License](LICENSE). Data from
American Soccer Analysis is licensed
[CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/). Anything this
project calculates from it and shares, on the website or in this repository,
is under the same license. The site footer gives that credit on every page.
[`REUSE.toml`](REUSE.toml) lists which committed files hold ASA data, and
[`LICENSES/`](LICENSES) has both license texts. The commit hook runs
`scripts/reuse-lint`, which fails when a committed file has no license.

## Documentation

- [ASA source data](docs/asa-source-data.md) lists the stored ASA fields and
  what uses each one.
- [Competitions](docs/competitions-guide.md) explains the season/stage catalog,
  capabilities, readiness, competition status, and knockout brackets.
- [How synchronization works](docs/sync-logic-guide.md) diagrams scheduler
  eligibility, ASA requests, targeted result reconciliation, validation, and
  durable cache replacement.
- [How Explore works](docs/explore-guide.md) explains each Explore view's
  calculations, eligibility, and parameters.
- [Standings and schedule difficulty](docs/standings-and-schedule-guide.md)
  explains table ordering, tiebreaks, and the remaining-schedule measures.
- [How clinching works](docs/clinching-logic-guide.md) explains qualification
  proofs, conservative tiebreak handling, no-help scenarios, and slate scenarios;
  its "Scenario presentation" section is the contract for summaries and
  alternatives.
- [Season engine](engine/README.md) covers the Rust code that answers the
  clinching questions and plays forecast seasons: how to build and test it, and
  how Go runs it.
- [How Forecast Lab works](docs/forecast-lab-guide.md) explains models,
  simulation behavior, fixed outcomes, and shareable scenarios.
- The [telemetry guide](docs/telemetry/README.md) covers the telemetry
  registry, generated catalog, and Honeycomb queries.
- Forecast model evaluation follows the protocol under "Command-line tools"
  above; the checked-in evidence is in
  [model-evaluation-v1](docs/model-evaluation-v1.md).
