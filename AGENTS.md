# Agent guide

Git hooks from `hk.pkl` fix and lint staged files on commit (including the
telemetry catalog) and run gitleaks and the engine and publisher tests on push,
when what they cover changed. Never bypass them with `HK=0` or `--no-verify`. An
agent Stop hook may also run `hk run check --safe` on modified files when you
finish; fix what it reports. Where the hooks aren't installed, run `hk check`
and `mise run test` instead.

The hooks leave these to you:

- After the final edit to `publisher/`, `engine/src`, `engine/templates`, or `e2e/`:
  `mise run test-e2e`.
- After an edit to `engine/src/clinching` or `engine/src/clinching_answers`:
  `mise run test-engine-full`. A push runs the fast engine tests.

Never publish with `nwsl-publisher run`, or run a `prod-` task other than
`prod-status`, unless asked.

On macOS, use approved execution outside Codex's command sandbox for commands
that launch the E2E browser (`mise run test-e2e`, `mise run verify`, or
`playwright test`). Chrome can abort during macOS application registration
inside that outer sandbox and show a crash popup. Keep Chromium's own sandbox
enabled (`ChromiumSandbox: true`).

Only `nwsl-publisher run` and the primary checkout's preview
([publisher/README.md](publisher/README.md#the-previews-syncs)) call ASA.

ASA data is CC BY-SA 4.0. Commit ASA-derived fixtures only under paths that
`REUSE.toml` marks `CC-BY-SA-4.0`; see
[ASA source data "License"](docs/asa-source-data.md#license).

Cloudflare compresses responses, so weigh page-size trade-offs
by compressed (gzip or zstd) size, not raw size. See
[README "Runtime and deployment"](README.md#runtime-and-deployment).

## Running the site

What keeps running is a Pitchfork daemon, and what starts and ends is a mise task.

`pitchfork start preview` serves the static site from the records in
`data/static-site/records`, waits until it answers, and prints its address. It builds the
site again after each edit. A build takes a while: if the site stops answering, look at
`pitchfork logs preview --tail`. A failed build from your own edit is the usual cause, and
it is yours to fix. `pitchfork start snapshot.md25.preview` shows the season as it was at
an earlier point; see [publisher/README.md](publisher/README.md#snapshots-of-the-season).
In the primary checkout, `preview` also asks ASA for what is due, at most once an hour. In
a linked worktree, and for a snapshot, it never does.

`mise run dev-load-records` loads the records from ASA, and publishes nothing. In a linked
worktree, don't run it unless asked: the daemon copies the primary checkout's records
the first time. Details: [publisher/README.md](publisher/README.md#commands).

`publisher-job.env` may be a 1Password-backed FIFO, holding the job's keys: never
read, display, copy, or diff it. Secrets and real telemetry configuration stay out of source,
tests, and docs.

Before changing behavior, read the owning guide listed in
[README "Documentation"](README.md#documentation); update it with the change.

A setting that only works in production (production keys or hostnames)
defaults to off, and the publisher's job sets it explicitly, so switching it is a
one-value edit.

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
repositories; your user-level instructions may say where.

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
