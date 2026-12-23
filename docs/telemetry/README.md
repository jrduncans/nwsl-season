# Telemetry

`nwsl-publisher` sends Honeycomb one trace for each pass
([what is in it](../../publisher/README.md#reporting-to-honeycomb)). Nothing else runs, so
nothing else reports, except [the browser tests in CI](#ci-traces).

Every name it sends is in the [registry](../../telemetry/README.md), written with
OpenTelemetry's semantic conventions, and in the [catalog](catalog/README.md) that
Weaver generates from it. `publisher/tests/telemetry.rs` checks that the program sends
no other names.

The Go server's telemetry stopped on December 21, 2026, and Honeycomb keeps it for 60
days. Its catalog and queries are in Git, at the tag `go-server-final`.

## Queries

In the dataset `nwsl-publisher`. A pass runs every five minutes, so expect about 12 an
hour.

| Question | Visualize | Where | Group by |
| --- | --- | --- | --- |
| Is it running, and does it work? | `COUNT` | `name = publisher.pass` | `error.type` |
| What failed? | `COUNT` | `error.type exists`, `name != publisher.pass` | `name`, `status_message` |
| When did a stage last change? | `MAX(nwsl.publisher.check.changed_match_count)` | `name = publisher.check`, `nwsl.publisher.check.changed_match_count > 0` | `nwsl.season.name`, `nwsl.stage`, `nwsl.publisher.check.subject` |
| How much does a result change? | `MAX(nwsl.publisher.build.page_count)`, `MAX(nwsl.publisher.build.changed_file_count)` | `name = publisher.build` | |
| What went live, and when? | `COUNT` | `name = publisher.publish` | `nwsl.publisher.publish.version` |
| Is it getting slower? | `HEATMAP(duration_ms)`, `P99(duration_ms)` | `name = publisher.pass` | `service.version` |

A pass that crashes, or can't read its key, sends nothing, so also look for a gap. The
job's log has those: `mise run publisher-job status`.

## Changing the registry

Edit `telemetry/registry`, never the catalog, and run:

```sh
mise run telemetry-generate
```

It checks the registry against Weaver's rules and this project's, and writes the catalog
again. The commit hook does the same, and CI fails if the two don't match. All of these
download the pinned semantic conventions, so they need the network.

A pull request that changes the registry gets a readable diff in the summary of its
**Telemetry Schema Diff** job. For the same thing locally, in
`work/telemetry-schema-diff/diff.md`:

```sh
mise run telemetry-diff \
  'https://github.com/jrduncans/nwsl-season.git@main[telemetry/registry]'
```

It doesn't show every change to a field or a span, so read the source diff too.

The semantic conventions' own manifest, at 1.43.0, omits `file_format`, which Weaver
warns about. Its `--future` flag would make that fatal, so the tasks leave the flag out.

`mise run telemetry-mcp` serves the registry to a coding agent over stdio. Set it up with
the command `mise`, the arguments `run` and `telemetry-mcp`, and this repository as the
working directory.

`mise run telemetry-emit-local` sends made-up examples from the registry to an OTLP/gRPC
receiver on `127.0.0.1:4317`. It clears every variable that could send them elsewhere.
Don't run `weaver registry emit` by hand where those are set: made-up data must never
reach Honeycomb.

## CI traces

Each `E2E` job in the Test workflow exports one trace of its half of the suite
to a separate Honeycomb CI environment, as the `nwsl-season-e2e` service, when
the repository secret `HONEYCOMB_CI_API_KEY` holds that environment's ingest
key. Forks and Dependabot get no secrets, so their runs export nothing. Local
runs export only when `OTEL_EXPORTER_OTLP_ENDPOINT` (or the traces-specific
variable) is set; `e2e/telemetry_test.go` and `e2e/support/trace-reporter.ts` use the
standard OTLP variables.

The trace's root is `e2e.suite`. Beneath it are a span for each test (named after the
test, and starting at the first site or page it asks for), the site that most tests
share (`e2e.shared_fixture`), each site that is built (`e2e.fixture.build`), and each
page that is opened (`e2e.visit`, with `url.path`).

The `E2E (TypeScript)` job sends one more trace, for the tests that have moved from Go. Its
resource has `e2e.language = typescript` and no `e2e.shard`, and its sites are built when a
test first asks, so it has no `e2e.shared_fixture`. `test.retry` is above 0 when a failed
test runs again.

The resource carries `cicd.pipeline.run.id`, `cicd.pipeline.run.attempt`,
`vcs.ref.head.name`, `vcs.ref.head.revision`, `host.cpu.model.name`,
`host.cpu.count`, `e2e.shard` and `e2e.parallel`. Runner CPU models change
suite time by as much as 40%, so group or filter by `host.cpu.model.name`
before comparing runs. Useful starting points:

- Suite time by branch and CPU: `HEATMAP(duration_ms)` where
  `name = e2e.suite`, grouped by `host.cpu.model.name`.
- Slowest tests: `P95(duration_ms)` where `test.name` exists, grouped by
  `test.name`.

These spans are test instrumentation, not part of the registry contract.
