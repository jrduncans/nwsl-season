# Telemetry catalog

The source-controlled telemetry catalog is defined in
[`telemetry/registry`](../../telemetry/registry) using OpenTelemetry semantic
conventions and validated with OpenTelemetry Weaver. It is the intended
contract for telemetry names, types, and meanings; the Go instrumentation is
the implementation of that contract.

The [generated catalog](catalog/README.md) keeps each domain's attributes beside
its HTTP metrics, spans, and events. It covers shared resources and errors,
HTTP, cache, forecast, qualification, scenarios, scheduling,
synchronization, and the publisher. The hand-written [Honeycomb query cookbook](honeycomb-query-cookbook.md)
turns that contract into investigation recipes without coupling the registry to
one observability product.

## Developer workflow

The pre-commit hook runs `mise run telemetry-check-code` for production Go
changes and `mise run telemetry-check-generated` for changes to the registry,
policies, templates or generated artifacts, regenerating stale artifacts with
`mise run telemetry-generate` (see README "Git hooks"). After any change under
`telemetry/registry`, also run `mise run telemetry-live-check` before handoff; it
needs Docker, so no hook runs it.

Install [Mise](https://mise.jdx.dev/), then run:

```sh
mise run telemetry-check-code
mise run telemetry-check
mise run telemetry-generate
mise run telemetry-check-generated
mise run telemetry-live-check
```

`telemetry-check-code` verifies that production instrumentation uses the
generated package instead of raw application attribute, signal, or error-code
names. Its AST-level source contract covers multiline calls and future
telemetry domains rather than relying on a list of current signal names.
`telemetry-check` runs that enforcement check, validates the registry, and
applies the project's custom Rego policies.
Those policies require examples and cardinality guidance for free-form
`nwsl.*` string dimensions. Enum member lists serve as the complete examples
and bounded-cardinality guidance for enum attributes. They also require every
bounded `nwsl.error.code` value to have a matching operation-specific exception
event, and reject orphaned exception events.
`telemetry-generate` refreshes the checked-in Markdown reference and the Go
conventions package under `internal/telemetry/nwslconv`; it validates the
registry before writing either artifact.
`telemetry-check-generated` is the drift check, run in CI by the `hk` workflow; it fails when either
generated artifact differs from the checked-in result.
`telemetry-live-check` starts Weaver and a pinned, development-only
OpenTelemetry Collector in Docker, then drives a deterministic fake-ASA sync
and local-SQLite page request through the application's real OTLP/HTTP
exporters. The Collector bridges those signals to Weaver's OTLP/gRPC listener,
and the target fails on contract violations or when Weaver receives no trace,
metric, or correlated exception-log samples. It does not need Honeycomb
credentials or contact ASA.

### Weaver updates

Weaver 0.28.0 uses `file_format: definition_manifest/2.0` in our
`manifest.yaml`. This identifies the manifest format; the convention files,
templates, and Rego policy inputs still use the supported v1 registry model.
A v2 convention-language migration is not required for this tool update.

The pinned semantic-conventions 1.43.0 source manifest omits `file_format`.
Weaver accepts it with a warning, but `--future` makes that warning fatal.
The mise tasks therefore omit `--future` while retaining registry validation,
custom policies, generated-artifact drift checks, and runtime validation.
Restore `--future` when the dependency can move to a corrected manifest,
keeping its semantic-convention version aligned with the application and
`otelhttp`. Do not edit Weaver's downloaded dependency cache.

Since Weaver 0.27, Live Check's HTTP output requires three calls after the
application has flushed its exporters: `POST /stop` waits for the report,
`GET /report` downloads it, and `POST /shutdown` ends the process. The script
bounds these requests with client timeouts and checks Weaver's exit status
after shutdown so violations still fail the target. HTTP output mode ignores
`--inactivity-timeout`, so the script omits that option. See the
[upstream HTTP API guide](https://github.com/open-telemetry/weaver/blob/v0.28.0/crates/weaver_live_check/docs/http-api.md)
when updating this lifecycle.

## The publisher

The Rust program in `publisher/` sends [its own traces](../../publisher/README.md#reporting-to-honeycomb),
with names from `telemetry/registry/publisher.yaml`. The Go constants leave those out, and
Live Check doesn't cover them: `publisher/tests/telemetry.rs` checks the names. It has no
logs, so a failed span has the error's text as its status message, and no
`nwsl.error.code`.

## Error classification

Classify every failure with one of the established `error.type` values (see
[resources and errors](catalog/resources-and-errors.md)) plus a specific,
low-cardinality `nwsl.error.code` for the detection site. Severity follows the
outcome: terminal failures are `ERROR`, absorbed, retryable or partial failures
are `WARN`, and expected cancellation is `DEBUG`.

Every failure gets exactly one correlated exception log, written at the deepest
span that handles it; the spans it propagates through are marked failed
without logging it again. Record a failure with `RecordErrorWithType` or
`RecordWarningWithType` where you know its code. Elsewhere, end a failed span
with `MarkError` or `MarkWarning` and return the error they hand back: they
emit a generic `exception` log only when nothing below has logged the error,
and the returned error tells ancestors that it has been logged. Use
`MarkErrorLoggedByCaller` only where every caller records the error itself,
as `syncer.Execute` does because its callers know whether a failure is
terminal or retried.

The server and `sync` command also send their `slog` records through the
OpenTelemetry log pipeline (`telemetry.WithOpenTelemetryLogs`), so operational
messages logged with a request or job context appear in that trace. The bridge
folds each record's key=value pairs into the log body and attaches no
attributes, because `slog` keys are free-form and the registry admits only
generated attribute names; put queryable dimensions on spans instead.

## Schema review

Pull requests that change `telemetry/registry/**` run Weaver's registry diff
against the pull request's exact base revision. CI adds the rendered Markdown
to the job summary and uploads `diff.md` as the `telemetry-schema-diff`
artifact. Review that report alongside the registry and generated-artifact
diffs before merging.

Generate the same report locally against the current `main` registry with:

```sh
mise run telemetry-diff \
  'https://github.com/jrduncans/nwsl-season.git@main[telemetry/registry]'
```

The report is written to `work/telemetry-schema-diff/diff.md` by default. Pass
`--output <dir>` to use another output directory. The pinned Weaver
version's diff is a review aid and does not describe every field-level or span
change, so it does not replace `mise run telemetry-check-generated`, review of the
source diff, or `mise run telemetry-live-check`.

## Querying the registry with coding agents

`mise run telemetry-mcp` starts Weaver's registry MCP server over stdio. It is a
long-running MCP process rather than an interactive terminal command. Register
it in a coding agent's MCP configuration with the repository root as its
working directory:

| Setting | Value |
| --- | --- |
| Command | `mise` |
| Arguments | `run`, `telemetry-mcp` |
| Working directory | This repository's root directory |

The server exposes registry search, namespace browsing, signal and attribute
lookup, and sample validation. Keeping the command behind the mise task
ensures agents query the Weaver version and registry pinned by this repository.

## CI traces

Each `E2E` job in the Test workflow exports one trace of its half of the suite
to a separate Honeycomb CI environment, as the `nwsl-season-e2e` service, when
the repository secret `HONEYCOMB_CI_API_KEY` holds that environment's ingest
key. Forks and Dependabot get no secrets, so their runs export nothing. Local
runs export only when `OTEL_EXPORTER_OTLP_ENDPOINT` (or the traces-specific
variable) is set; `e2e/telemetry_test.go` uses the standard OTLP variables.

The trace's root is `e2e.suite`. Beneath it are a span per test (named after
the test, starting at the first fixture, page or visit it asks for), the
shared fixture (`e2e.shared_fixture`), each fixture build
(`e2e.fixture.build`, with `e2e.fixture` naming the kind), journey syncs
(`e2e.journey.sync`) and page loads (`e2e.visit`, with `url.path`). Fixture
builds and syncs pass their span to the server, so its `scheduler.tick`,
source operation and `sync.recalculate` spans nest beneath them.
`sync.recalculate` carries `nwsl.sync.calculation_lock_wait_ms`, the time
spent queued behind other fixtures' calculations. (`sync.run` records it too,
but only `cmd/sync` starts that span, so CI traces have none.) Spans the server starts on its own, such as page
requests from the browser and a journey scheduler's own ticks, are dropped.

The resource carries `cicd.pipeline.run.id`, `cicd.pipeline.run.attempt`,
`vcs.ref.head.name`, `vcs.ref.head.revision`, `host.cpu.model.name`,
`host.cpu.count`, `e2e.shard` and `e2e.parallel`. Runner CPU models change
suite time by as much as 40%, so group or filter by `host.cpu.model.name`
before comparing runs. Useful starting points:

- Suite time by branch and CPU: `HEATMAP(duration_ms)` where
  `name = e2e.suite`, grouped by `host.cpu.model.name`.
- Slowest tests: `P95(duration_ms)` where `test.name` exists, grouped by
  `test.name`.
- Lock contention: `SUM(nwsl.sync.calculation_lock_wait_ms)` where
  `name = sync.recalculate`, grouped by `e2e.shard`.

These spans are test instrumentation, not part of the registry contract.

## Synthetic examples stay local

Weaver's `registry emit` command creates synthetic signals from catalog
examples. Send those signals only to a local development receiver; they are not
application observations and should never be exported to Honeycomb.

With a development OTLP/gRPC receiver listening on loopback port 4317, use:

```sh
mise run telemetry-emit-local
```

The target validates the registry, fixes the receiver to
`http://127.0.0.1:4317`, and unsets the general and signal-specific OTLP
endpoint variables that would otherwise override Weaver's `--endpoint` flag.
It also removes inherited OTLP headers so synthetic traffic cannot carry a
shared backend credential. Do not replace this task with a raw
`registry emit` invocation in an environment configured for Honeycomb or
another shared collector.

The mise tasks run the Weaver version declared in
[`mise.toml`](../../mise.toml). Do not install or version Weaver separately for
this repository.

Finite aggregate fields, including qualification and scenario result counts,
use explicit generated helpers. Dynamic construction of application attribute
keys is not permitted.

Both registry validation and generation download the pinned OpenTelemetry
semantic-conventions 1.43.0 dependency, so they require network access until a
future slice packages or vendors that dependency.

The runtime check additionally requires Docker. Its Collector image is pinned
by version and multi-platform digest in `telemetry/live-check.sh`. The bridge
exists only for local validation and CI; it is not part of the production or
Honeycomb export path.

### Runtime-check ports

The runtime check binds three loopback ports. Another process, or a second
runtime check using the same values, can prevent it from starting:

| Default | Purpose | Override |
| --- | --- | --- |
| `14317` | Weaver OTLP/gRPC receiver | `WEAVER_LIVE_CHECK_OTLP_PORT` |
| `14318` | Collector OTLP/HTTP receiver | `WEAVER_LIVE_CHECK_HTTP_PORT` |
| `14320` | Weaver health and stop endpoint | `WEAVER_LIVE_CHECK_ADMIN_PORT` |

On Linux, the Collector uses Docker host networking so it can reach Weaver's
loopback-only gRPC listener. On Docker Desktop, the script publishes the
Collector receiver on loopback and reaches Weaver through
`host.docker.internal`. The three host-side ports and their overrides are the
same in both modes.

All three values must be distinct integers from 1 through 65535. The script
rejects invalid or duplicate values before starting either process. If a valid
port is already occupied, Weaver or Docker will fail during startup and the
runtime check will report the relevant logs.

Use a separate port triplet for each parallel run, or to avoid a local
conflict:

```sh
WEAVER_LIVE_CHECK_OTLP_PORT=15317 \
WEAVER_LIVE_CHECK_HTTP_PORT=15318 \
WEAVER_LIVE_CHECK_ADMIN_PORT=15320 \
mise run telemetry-live-check
```

### Updating the Collector image

The Collector reference is intentionally a tag plus a multi-platform digest so
local and CI checks run the same artifact. No dependency bot currently watches
the shell variable, so this update is manual. Review the pin when upgrading
Weaver, when an applicable Collector security or reliability fix is released,
when OTLP compatibility requires it, and periodically during dependency
maintenance.

1. Review the [official Collector releases](https://github.com/open-telemetry/opentelemetry-collector-releases/releases)
   and their notes. Pay particular attention to OTLP receiver/exporter and
   configuration changes. The Docker tag is the release tag without its
   leading `v`.
2. Resolve the tag to its multi-platform manifest digest. This deliberately
   avoids a platform-specific digest:

   ```sh
   collector_version=0.163.1
   collector_digest=$(docker buildx imagetools inspect \
     "otel/opentelemetry-collector:${collector_version}" \
     --format '{{json .Manifest}}' | jq -r '.digest')
   printf '%s@%s\n' \
     "otel/opentelemetry-collector:${collector_version}" \
     "$collector_digest"
   ```

3. Update only `collector_image` near the top of
   `telemetry/live-check.sh`, keeping the human-readable tag and resolved
   digest together. Do not replace the digest with one copied from a local
   single-platform image.
4. Keep the bridge's `compression: none` setting unless the pinned Weaver
   version is confirmed to accept the replacement. Then verify the update:

   ```sh
   mise run telemetry-live-check
   mise run telemetry-check-generated
   shellcheck telemetry/live-check.sh
   ```

If the update also requires a Weaver change, update its pin in `mise.toml`
separately so review and failures can distinguish the two dependencies.

Do not edit files under `docs/telemetry/catalog` or
`internal/telemetry/nwslconv` directly. Update the registry or templates and
regenerate them instead. The query cookbook is intentionally maintained by
hand; update it when investigation workflows or emitted behavior change.
