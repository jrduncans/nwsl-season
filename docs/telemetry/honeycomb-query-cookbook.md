# Honeycomb query cookbook

This cookbook turns the [generated telemetry catalog](catalog/README.md) into
repeatable investigations. The catalog is the contract for field names and
meanings; this page is deliberately hand-written so query advice can evolve
without adding Honeycomb-specific prose to every convention.

The examples use Honeycomb Query Builder terms. Start with a recent time range
and the [resource scope](#resource-scope), then enter the listed `VISUALIZE`,
`WHERE`, and `GROUP BY` clauses. Use field autocomplete to confirm that the
selected environment has emitted a field before treating an empty result as a
real absence.

For latency, use `P50`, `P99`, and `HEATMAP(duration_ms)` rather than `AVG`.
Group first by bounded fields such as outcome, reason, resource, or method;
keep team IDs, game IDs, snapshot IDs, scopes, slate IDs, URLs, and timestamps
for drill-down. The names below are emitted signal names such as
`scheduler.job`, not registry convention IDs such as
`span.nwsl.scheduler.job`.

## Where did this fail?

| Query Builder clause | Value |
| --- | --- |
| `VISUALIZE` | `COUNT` |
| `WHERE` | `error.type exists` |
| `GROUP BY` | `error.type`, `nwsl.error.code`, `name` |

`error.type` answers what kind of failure occurred; `nwsl.error.code` names the
recording boundary that detected it. A span without a code, such as
`sync.source_operation`, carries a propagated `error.type`; its caller
(`scheduler.job` or `sync.run`) holds the code. Each failure has exactly one
correlated exception log, on the deepest span that handled it, so open a
representative trace and follow the failed branch to that log for the message
and stack trace. Query exception logs by `exception.type` and
`nwsl.error.code`; never group by the message or stack trace.

Expected overload and cancellation need different operator responses. Check
`nwsl.error.expected`; ordinary cancellation is debug-level, while terminal
failures are error-level and absorbed or partial failures are warning-level.

## Scheduler planning and deferred jobs

If span-event annotations are exposed as queryable rows in the environment,
start with planning decisions:

| Query Builder clause | Value |
| --- | --- |
| `VISUALIZE` | `COUNT` |
| `WHERE` | `name = scheduler.decision` |
| `GROUP BY` | `nwsl.scheduler.decision`, `nwsl.scheduler.reason`, `nwsl.scheduler.job_kind` |

The `source_request_budget_exhausted` reason marks jobs omitted from a tick;
inspect `nwsl.scheduler.deferred_job_count` on that decision event. Compare the
enclosing `scheduler.tick` fields `nwsl.scheduler.job_count`,
`nwsl.scheduler.request_budget`, and `nwsl.scheduler.request_count` to see what
was planned and attempted. `no_source_request_due` is a normal no-work result.

Lease deferrals happen after planning, so query them on job spans:

| Query Builder clause | Value |
| --- | --- |
| `VISUALIZE` | `COUNT` |
| `WHERE` | `name = scheduler.job` and (`nwsl.scheduler.job_outcome = deferred_global_lease` or `nwsl.scheduler.job_outcome = deferred_scope_lease`) |
| `GROUP BY` | `nwsl.scheduler.job_outcome`, `nwsl.scheduler.job_kind`, `nwsl.scheduler.job_class`, `nwsl.scheduler.job_reason` |

For non-deferred jobs, the same query grouped by `job_outcome` and `job_kind`
shows execution shape. Drill into selection fields such as candidate, eligible,
expired, and invalid-kickoff counts only after identifying an unexpected
planner reason.

## Why did a page return a server error?

To count server errors exactly, count logs with `name =
nwsl.http.server_error`: the server emits one for each server-error response
other than load shedding, whether or not the request was traced, and the
`nwsl: server errors` trigger counts these. Group by `http.route` and
`http.response.status_code`. Each is correlated to its request's trace when
that request was sampled.

Visitor request traces are sampled once traffic passes about 20 requests a
second (README "Observability"), and each sampled span carries `SampleRate`.
Honeycomb weights `COUNT`, averages and percentiles by it, so span counts
estimate all traffic, but a rare failure during a flood can have no trace.

To find out why, filter server spans with `http.response.status_code >= 500` and group by
`name`, `nwsl.error.code`, and `error.type`. The span name is the matched
route, such as `GET /explore/{slug}`. Spans don't carry `http.route`, because
otelhttp reads it before the request is routed. `GET /` also covers every
`GET` or `HEAD` path that reaches routing with no route of its own.
`unknown_route` is a request with an unsupported method, or one answered
before routing, such as a trailing-slash redirect. A panicking request records
no status code, so find it by `nwsl.error.code`. `http.page_load` means
loading or computing the response's data failed, `http.page_render` means a
template failed, and `http.unrecorded_server_error` means a handler returned a
5xx or panicked without recording a cause: treat that code as a gap to fix in
the handler. otelhttp clears the server span's status description, so open the
correlated `nwsl.http.*.exception` log in the trace for the message and stack
trace. A malformed or unknown URL returns a `404`, which is not a span error.

A `503` with `nwsl.http.load_shed` is load shedding, not a failure: the value
names the limit that refused it (`in_flight`, `explore_render`,
`clinching_render` or `forecast`), and neither an exception log nor an
`nwsl.http.server_error` log goes with it. Add
`nwsl.http.load_shed does-not-exist` to find real failures, or group by it to
see how much traffic each limit turns away. A request that hit the
`NWSL_REQUEST_TIMEOUT` deadline is a failure: `http.page_load` with
`error.type = timeout`.

## ASA requests and source-operation outcomes

Each physical ASA attempt, including a retry, is an HTTP client span named
`HTTP GET ...`. Use the Query Builder's `starts-with` operator to filter
`name starts-with HTTP GET`, then group by `name`,
`http.response.status_code`, and `error.type`; visualize `COUNT`,
`P99(duration_ms)`, and `HEATMAP(duration_ms)`. Inspect
`http.request.resend_count` to distinguish retries from first attempts. Keep
`url.full` as a drill-down field because requested identifiers make it
high-cardinality.

Then inspect the logical operation around those attempts:

| Query Builder clause | Value |
| --- | --- |
| `VISUALIZE` | `COUNT`, `P99(duration_ms)` |
| `WHERE` | `name = sync.source_operation` |
| `GROUP BY` | `nwsl.sync.resource`, `nwsl.sync.mode`, `nwsl.sync.operation.outcome`, `error.type` |

Compare `nwsl.sync.requested_rows` with `nwsl.sync.returned_rows`. When
span-event annotations are exposed as queryable rows, `name = sync.asa_response`
selects events created only after a response was successfully decoded and
before persistence; `nwsl.asa.returned_rows` then helps separate an empty source
response from a later storage failure. The parent source operation is the
better place to compare terminal outcomes across requests.

## Data changes versus no-op observations

| Query Builder clause | Value |
| --- | --- |
| `VISUALIZE` | `COUNT` |
| `WHERE` | `name = sync.source_operation` and `nwsl.sync.operation.outcome = complete` |
| `GROUP BY` | `nwsl.sync.resource`, `nwsl.sync.mode`, `nwsl.sync.update.decision`, `nwsl.sync.update.reason` |

`updated` / `source_data_changed` means the persisted source state changed;
`not_updated` / `source_data_unchanged` is a successful observation, not a
failure. Inspect row insert/update/delete/unchanged counts and
`nwsl.sync.downstream_inputs_changed` to learn whether derived calculations
needed new inputs. The normalized-value, initialization, metadata-only,
missing-value, rejected-response, and stale-response counts explain *what*
changed or why it did not.

Use `sync.game_freshness` and `sync.xg_freshness` span events only for
per-fixture drill-down. Group those by bounded `nwsl.sync.update_kind`,
`nwsl.sync.decision`, or `nwsl.sync.rejection_kind`, then inspect
`nwsl.asa.game.id` on representative events.

## Edge cache purges

| Query Builder clause | Value |
| --- | --- |
| `VISUALIZE` | `COUNT` |
| `WHERE` | `name = scheduler.tick` and `nwsl.scheduler.edge_cache_purge.outcome exists` |
| `GROUP BY` | `nwsl.scheduler.edge_cache_purge.outcome`, `nwsl.scheduler.edge_cache_purge.scope` |

`not_needed` is the normal quiet tick. `complete` follows changed data.
`deferred` means a purge waited for the next tick to stay a minute apart.
Repeated `failed` means visitors see changes only when pages expire (one day
for current pages): open a `scheduler.edge_cache_purge` span and its
`nwsl.scheduler.edge_cache_purge.exception` log for Cloudflare's error, such
as a revoked token. `not_configured` in production means the zone ID and
token are missing from the service environment.

## Qualification and scenario budgets

Budget exhaustion can produce a valid but unresolved result, so do not limit
this investigation to error spans.

For qualification, query `name = qualification.refresh`, filter
`nwsl.qualification.result.budget_exhausted_count > 0`, and group by
`nwsl.qualification.outcome` and `nwsl.qualification.refresh_reason`. Compare
the budget with status-proof and no-help total, maximum, and slow counts.

For scenarios, query `name = scenario.refresh`, filter
`nwsl.scenario.result.budget_limited_count > 0`, and group by
`nwsl.scenario.outcome`, `nwsl.scenario.refresh_reason`,
`nwsl.scenario.slate_state`, and `nwsl.scenario.slate_source`. Inspect maximum
team-search duration, search-node counts, and oracle call/cache-hit totals.

To find expensive individual work, use separate queries for
`qualification.status_proof`, `qualification.no_help_batch`, and
`scenario.generate_team` with `COUNT`, `P50(duration_ms)`,
`P99(duration_ms)`, and `HEATMAP(duration_ms)`. These child spans are emitted
for every failure but only for successful work that crosses the 25 ms slow
threshold, so they are a diagnostic sample rather than a complete workload
distribution. First group by bounded method, status, or slate fields; then
inspect team, achievement, reduced-problem, visited-state, memo-hit, prune,
assignment, search-node, and oracle fields on an outlier trace.

## Forecast cache, models, and timeouts

| Query Builder clause | Value |
| --- | --- |
| `VISUALIZE` | `COUNT`, `P50(duration_ms)`, `P99(duration_ms)`, `HEATMAP(duration_ms)` |
| `WHERE` | `name = forecast.run` |
| `GROUP BY` | `nwsl.forecast.outcome`, `nwsl.forecast.trigger`, `nwsl.forecast.model_ids` |

The `cache_hit` and `computed` outcomes, together with
`nwsl.forecast.cache_hits` and `nwsl.forecast.calculation_count`, separate
reuse from actual calculations. Compare iteration, fixture, completed-fixture,
xG-observation, fixed-assumption, and playoff-place counts before attributing a
latency difference to the model alone.

For timeouts, add `nwsl.forecast.outcome = timed_out` and confirm
`error.type = timeout` with `nwsl.error.code = forecast.run`. An `overloaded`
outcome is expected load shedding and carries `nwsl.error.expected = true`.
To see interactive model selection, query server request spans where
`nwsl.forecast.model_id exists`, group by `nwsl.forecast.model_id` and
`nwsl.forecast.comparison_requested`, and inspect the child `forecast.run`.
For warming, query `name = forecast.precache` and group by trigger, precache
outcome, model count, and failed-model count.

## Resource scope

Apply resource filters before comparing behavior across processes or releases:

| Field | Use |
| --- | --- |
| `deployment.environment.name` | Separate `test` from `prod`. |
| `service.name` | Always `nwsl-season`; tell `cmd/sync` runs apart by `nwsl.sync.trigger` (`cli` or `backfill`). |
| `service.instance.id` | Isolate the shell, VM, or other stable runtime instance. |
| `service.version` | Compare the exact build or release, including a dirty local build. |

Use one environment and service for the initial query. Add `service.version` to
`GROUP BY` when checking a regression across a deployment, or filter to a
single version while investigating one trace. Use `service.instance.id` to
decide whether an anomaly is process-wide or isolated to one runtime.

Span events such as scheduler decisions and freshness observations appear as
annotations in their parent trace. If an environment's dataset mapping does not
make them directly queryable by `name`, open a representative parent trace and
copy the annotation-name field offered by Honeycomb before adapting the recipe.
