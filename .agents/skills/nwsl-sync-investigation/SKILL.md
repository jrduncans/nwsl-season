---
name: nwsl-sync-investigation
description: Investigate why the NWSL site is missing or late with a result, fixture, or xG, or shows "no answers about the next matchday", "results may be delayed", or an old page, and why a publisher pass failed. Read-only diagnosis of what a pass asked ASA, what it believed, what it built, and what it published, from the records, the job's log, and Honeycomb traces; do not use to publish, install, or repair unless explicitly requested.
---

# NWSL sync investigation

Every five minutes, `nwsl-publisher` makes one pass: ask ASA for what is due, check the answer, save it in the records, build the pages it changes, and publish them. Find the step where the fact was lost. Before drawing conclusions, read [What a pass asks for](../../../publisher/README.md#what-a-pass-asks-for) and [What it believes](../../../publisher/README.md#what-it-believes), and the code they link when a claim needs proof.

## Where to look

| Evidence | Tells |
| --- | --- |
| <https://nwsl.jrduncans.com/last-fetched.json> | When ASA last gave a good answer about each stage, and which matches have no result yet |
| `mise run prod-status` | When the job last ran, whether it is paused, and the end of its log |
| `/Library/Logs/nwsl-publisher/publisher.log` | What each pass printed. Anyone can read it |
| Honeycomb, dataset `nwsl-publisher` | One trace for each pass. [The telemetry guide](../../../docs/telemetry/README.md) has queries, and [the catalog](../../../docs/telemetry/catalog/publisher.md) every name |
| `data/static-site/records` | A development copy of the records. It is only as new as the last `mise run dev-load-records`, or in the primary checkout, the preview's last sync (at most hourly, while it runs), so it doesn't show what production knows. Only the job can read production's |

For Honeycomb, use the `honeycomb:production-investigation` skill first. Query only names in the catalog. The Go server's telemetry, from before December 22, 2026 (05:41 UTC), is about a different program: judge it separately.

## Steps

1. Establish the stage, the match, whether a result or xG is missing, and the time. A page never asks ASA for anything.
2. **Was a pass made?** A pass that crashes or can't read its key sends no trace, so look for gaps, and then in the log.
3. **Was the match due?** Work it out from its kickoff and what we have, with the tables in the guide. A pass makes at most three checks, in a fixed order, so something due can wait for the next one.
4. **What did ASA say?** In the trace, `publisher.check` has the stage, whether it was about matches or xG, how many matches it named (0 for the whole stage), and how many changed. A failed one has the whole reason as its `status_message`.
5. **Did we believe it?** A check that succeeds and changes nothing may have left the match out, which says nothing about it, or had nothing new. An answer that was refused leaves the records alone, and is kept beside them as `….rejected.json`.
6. **Did the page change?** `publisher.build` has how many pages were drawn, and names up to 10 changed files.
7. **Was it published?** `publisher.publish` has the version that went live. There is none when nothing changed. If the live page differs from what was built, suspect the publish or Cloudflare.

## Messages on pages

- **"No answers about the next matchday"** on a clinching page: the season isn't whole, or has an abandoned match ([`clinching.rs`](../../../publisher/src/build/clinching.rs)). Nothing is waiting to run: every build works the answers out again.
- **Results may be delayed:** the browser shows it when a kickoff in `last-fetched.json` was between 2.5 and 72 hours ago. It doesn't say whose fault that is.
- **The bracket or its odds may be out of date:** ASA's last answer about the current Playoffs couldn't be used.

xG is asked for apart from results, and stays due while it's missing. A missing result says nothing about xG, nor the other way around.

## Limits

Stay read-only. `mise run dev-load-records` asks ASA and changes this checkout's records, so ask first; in a linked worktree, don't run it unless asked. Never publish with `nwsl-publisher run`, or install, pause, resume, or remove the job, unless the user asks. Never read `publisher-job.env` or the job's keys.

## Report

Say which step lost the fact, with the evidence for each step before it, the times (in UTC), and the match and stage. Keep what is confirmed, inferred, and missing apart. End with the narrowest safe next action.
