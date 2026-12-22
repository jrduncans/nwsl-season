# Agent guide

Git hooks from `hk.pkl` fix and lint staged files on commit (including the
telemetry code and generated-artifact checks) and run gitleaks, `go test` and
`govulncheck` on push. Never bypass them with `HK=0` or `--no-verify`. An
agent Stop hook may also run `hk run check --safe` on modified files when you
finish; fix what it reports. Where the hooks aren't installed, run `hk check`
and `mise run test ::: vuln` instead. If `govulncheck` can't reach its database,
report the scan as skipped, not clean.

The hooks leave these to you. After the final edit to Go, templates,
JavaScript or CSS, run `mise run test-e2e`. Also run, when they apply:

- Goroutines, channels, locks, shared mutable state, the scheduler, or
  cache/HTTP concurrency: `mise run race`.
- `telemetry/registry`: `mise run telemetry-live-check`.
- `publisher/`: `mise run test-publisher-e2e`. A push runs `mise run test-publisher`.
  Never publish with `nwsl-publisher run`, or install or remove its job, unless asked.
- `engine/src/clinching`: `mise run test-engine-full`. A push runs the fast
  engine tests.

Keep each `gosec` suppression narrow and justified.

On macOS, use approved execution outside Codex's command sandbox for commands
that launch the E2E browser (`mise run test-e2e`, `mise run verify`, or
`go test -tags e2e ...`). Chrome can abort during macOS application registration
inside that outer sandbox and show a crash popup. Keep Chromium's own sandbox
enabled (`ChromiumSandbox: true`).

Page requests read only the local SQLite cache; only the scheduler,
`cmd/sync`, and `nwsl-publisher run` ([publisher/README.md](publisher/README.md))
call ASA.

ASA data is CC BY-SA 4.0. Commit ASA-derived fixtures only under paths that
`REUSE.toml` marks `CC-BY-SA-4.0`; see
[ASA source data "License"](docs/asa-source-data.md#license).

Cloudflare compresses responses, so weigh page-size trade-offs
by compressed (gzip or zstd) size, not raw size. See
[README "Runtime and deployment"](README.md#runtime-and-deployment).

## Running the server

Pitchfork already runs the primary checkout's server in watch mode at
<https://nwsl.localhost:7777>; it restarts on edits, so never start another
there. The server restarts on every edit and can be briefly unreachable after
one. If it doesn't answer, wait and retry for up to about 30 seconds, then run
`pitchfork status server` and `pitchfork logs server --tail`: a failed build
from your own edit is the usual cause, and it is yours to fix. Use
`cmd/preview` only if Pitchfork stays down for a reason unrelated to your
edits, and say so in your report. In a linked worktree, run `pitchfork start server`: it serves a snapshot
of the primary cache with the scheduler off, and `pitchfork status server`
prints its URL. Never start a server with the scheduler on, run `cmd/sync`, or
run `mise run backfill-evaluation-data` outside the primary checkout unless asked.
Details: [README "Linked worktrees"](README.md#linked-worktrees).

`config.env` may be a 1Password-backed FIFO: never read, display, copy or diff
it. Set `NWSL_CONFIG_FILE=/dev/null` for isolated local runs. Secrets and real
telemetry configuration stay out of source, tests and docs.

Before changing behavior, read the owning guide listed in
[README "Documentation"](README.md#documentation); update it with the change.

A setting that only works in production (production keys or hostnames)
defaults to off, and the production environment sets it explicitly, so
switching it is a one-value edit. Local servers take overrides from
`pitchfork.toml`; they have no `.env` files.

## Design and copy

- Use American spelling (defense, not defence) and the Oxford comma. Soccer
  terms (pitch, match, fixture) are fine.
- Visitors know the league: don't explain NWSL basics in the UI, only this
  site's own methods.
- Present past seasons and the current one the same way.

## Production

Production is static files on Cloudflare, which `nwsl-publisher` builds and publishes
from the owner's Mac every five minutes
([publisher/README.md](publisher/README.md#the-job)). Its job is set up from here, and
installing it is a deploy. Edge and telemetry configuration live in other, private
repositories; your user-level instructions may say where. The Go server no longer
serves visitors ([cleanup plan](docs/static-site-cleanup-plan.md)).

Apply, deploy or touch production only when the user asks in this session.
Judge Cloudflare data from before and after the switch, late on December 21, 2026
(05:41 UTC on December 22), separately.

## Hand-offs

End any report that leaves the user something to do with a numbered
**You do** list: each step names the repository or dashboard page, the exact
command or setting, and how to tell it worked, in the order they must happen.
Before reporting that something is unpushed, unmerged, unapplied or
undeployed, check it again; the user often acts between turns.

## Terms and decisions

`GLOSSARY.md` defines the project's terms, and `docs/adr/` records decisions.
Plan work in GitHub issues, local files, or checked-in docs, whichever fits.
A plan for another session to implement lists every choice the user made,
including small ones.
