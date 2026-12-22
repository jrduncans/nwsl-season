# Static site design: sync, build, publish

Status: being built, since December 2026. Steps 1 to 4 of
[Getting there](#getting-there) are done: every page is drawn, and the models are
evaluated without Go. How the finished parts work is in
[publisher/README.md](../publisher/README.md); where the two differ, that one is
right. This design replaces steps 5 to 7 of the
[earlier plan](static-site-architecture.md#implementation-plan), which attached
publishing to the Go server and rewrote it afterward.

## The shape

One Rust program, `nwsl-publisher`, with no web server and no database. It runs on
the Mac every five minutes, does one pass, and exits.

```mermaid
flowchart LR
    ASA["ASA API"] -->|"only what's due"| SYNC["Sync"]
    SYNC <--> RECORDS[("Records: one file per stage")]
    RECORDS --> BUILD["Build what changed"]
    BUILD --> PUBLISH["Publish what changed"]
    PUBLISH --> CF["Cloudflare"]
    CF --> VISITORS["Visitors"]
```

Four ideas keep it small:

1. **Each part only reads what the part before it left.** Sync writes records.
   Build turns records into files. Publish sends the files that changed.
2. **We know what changed before writing anything.** A normal pass writes and
   publishes only the files a change affects.
3. **The same records always build the same files.** Build reads no clock and no
   network. Anything that depends on the time of day is decided in the browser.
4. **A failure is picked up by the next pass.** If a request or an upload fails,
   the same thing is still due, or still unpublished, five minutes later.

## Records

One JSON file per stage, such as `records/2026/regular-season.json`, and one for
teams. A match is one line, so a change is easy to read in a diff:

```json
{"changed": "2026-09-13T21:55:00Z",
 "matches": [
  {"id": "aDQ0WBZ3qE", "kickoff": "2026-03-14T20:00:00Z", "matchday": 1, "home": "4wM4rZdqjB", "away": "eV5D2w9QKn", "status": "FullTime", "score": [2, 1], "minutes": 98, "asa_updated": "2026-03-14T22:15:00Z", "xg": {"all": [1.5168, 0.9371], "points": [1.769, 0.947], "penalty": {"xg": [0, 0], "goals": [0, 0]}}},
  ...
 ]}
```

All 1,595 matches come to well under 1 MB this way. Today's SQLite file is 1 GB,
nearly all of it history that no page shows.

- A match also has `knockout`, `extra_time`, `penalties`, and `shootout` when ASA
  gives them. A field ASA left out stays out, which is different from false or
  zero.
- `stadium` is ASA's ID. It decides whether a final has a host, and the time zone
  that Explore dates a match in.
- `changed` is when a match in the stage last changed, not when it was last
  checked. The sitemap's dates come from it.
- A pass writes a new file beside the old one and then swaps it in, so a crash
  leaves the old one whole.
- A lock file stops two passes from running at once.
- The records hold what pages and calculations use. ASA's raw answers aren't kept,
  except the latest one we rejected for each stage, to show what was wrong.
- When things were last checked, and which matches are missing from ASA's list, go
  in a separate small file, `checks.json`. A stage's file is written only when a
  match in it changes. Losing `checks.json` only means checking everything again.
- Everything else (standings, clinching, forecasts) is calculated during build
  and stored nowhere.

## Sync

### What to ask for

There are two kinds of check, each for matches or for xG:

- **Due matches:** one request naming the matches in a stage that are due.
- **The whole stage:** one request for everything in it. This finds new,
  rescheduled, and removed matches, and corrections to older ones.

A match is due when its last successful check is older than this:

| The match | Result checked every | xG checked every |
| --- | --- | --- |
| Has no final result, from 2 hours after kickoff | Pass | |
| Has no final result, more than 3 days after kickoff | 6 hours | |
| Has a final result, up to 3 days after kickoff | 6 hours | |
| Is completed without xG, up to 5 days after kickoff | | Pass |
| Has xG, up to 5 days after kickoff | | 6 hours |

A result is final when the match was abandoned, or finished with both scores.

A whole stage is due when its last successful whole check is older than this. If
several rows apply, the shortest wins:

| The stage | Whole stage checked every |
| --- | --- |
| Has never been loaded | Due now: matches first, then xG once there are any |
| Has a match marked missing | 1 hour (matches only) |
| Is the current Playoffs, from the end of the regular season until every match is finished | 1 hour (matches only) |
| Has more matches to play, or none published yet | 7 days |
| Has nothing left to play | 30 days |

These are today's intervals, with two differences. A match still without a
result after 3 days is checked every 6 hours, where today it is checked every 5
minutes forever. An unfinished stage also gets a weekly check of all its xG.

A pass makes at most three checks, one at a time. The current season always
comes first, in this order: due results, due xG, stages never loaded, missing
matches and the current Playoffs, then weekly checks. Past seasons get what's left:
stages never loaded, newest first, then at most one 30-day check. So a past
season that keeps failing can't hold up a live result.

A stage counts as loaded once ASA gives a valid answer, even an empty one, such
as the Playoffs before they're set.

`checks.json` has the time of each match's last result check and last xG check, and
of each stage's last whole checks. What's due is worked out from those
times on each pass, and no due times are stored. An accepted answer sets the
time for everything that was asked about, including a match ASA left out.
Otherwise a match on the 6-hour interval would be asked about again five minutes
later.

### Taking in an answer

Both kinds of check go through the same rules. The whole answer is checked
before any of it is used. If it fails, the records stay as they are, and what
was asked for stays due.

The one difference is a match that isn't in the answer. Only a whole-stage check
can mark a match missing or remove it. When a check of due matches leaves one
out, that says nothing about it: we keep ours, and ask again at its usual
interval.

| ASA sends | What happens |
| --- | --- |
| An undecided fixture: not played, no score, and blank or identical teams | Skip that row. ASA lists an undecided final this way. |
| Any other malformed row, or a duplicate match | Reject the answer |
| An unknown team | Fetch the team list once, then check the answer again |
| An empty whole-stage list, where we have matches | Reject the answer |
| A whole-stage list that doesn't add up, for a stage whose size we know | Reject the answer |
| A finished match we have as unfinished | Take it |
| An unfinished match we have as finished | Keep ours |
| Anything new about a match we have as abandoned | Take it, unless its update time is earlier. It may be resumed or replayed. |
| A finished match that differs from ours | Take it if its update time is later |
| An unplayed match that differs from ours | Take it, because ASA can leave out the update time before kickoff |
| xG for a match without it, or different xG | Take it |
| No xG for a match that has it | Keep ours |
| xG for a match we don't have as finished | Ignore it |
| A new or different penalty split | Take it, even if the xG is the same |
| No penalty split, one that doesn't add up, or a failed request for it | Keep ours, take the match's xG, and report it |
| A 0-0 shootout with no shootout played | Store no shootout |
| A whole-stage list that does add up, without a match we have | Remove the match |
| A whole-stage list without a match we have, for a stage whose size we don't know | Mark it missing. Remove it only if it's still missing at least an hour later, or a day later if it has a result. |
| A match whose teams changed | Take it, and drop the xG recorded for the old teams |

The catalog knows the size of almost every stage: the 2026 regular season has 16
teams, 30 matches each, and 240 in all. Known awarded results count toward that,
since ASA doesn't list those matches. A short list is therefore caught at once,
however long ASA keeps sending it.

The hour's wait is for stages without a known size, which today is only the
current Playoffs. ASA has alternately left out a played semifinal and the final.
Requests for named matches do it too: 86 of 1,247 came back without a match they
named.

The penalty split comes from a second request, made only when the xG request
returned something. That part of ASA's API refuses match IDs, so a check of due
matches asks for their dates, with a day on each side.

### What today's sync has that this doesn't

| Today | Why it isn't needed |
| --- | --- |
| Leases in the database | One pass at a time, held by a lock file |
| Stored due times, for every match and stage | Worked out each pass from when things were last checked |
| Separate code for storing full and targeted answers | One set of rules for both |
| History of every check (most of the 1 GB) | Each pass reports to Honeycomb |
| Startup catch-up, backfill, sweep, and prune commands | An empty or old record is simply due |
| Stored clinching, qualification, and venue results | Fast enough to calculate during build |
| Purging caches after a change | Publish compares files |

## Build

If no records changed since the last successful build, there are no pages to
build. The pass updates only `/last-fetched.json`, which holds the check times
shown in page footers. Comparing with the last successful build, not the last
pass, means a change isn't lost when a build fails.

Otherwise, build works out what to do in two steps:

1. **Which pages could have changed?** Each page is given only the facts it needs
   from the records, so it can't depend on anything else. The build saves a
   fingerprint of what each page was given, and skips a page when that is the same.
   A result in the 2026 regular season doesn't touch the 2019 pages.
2. **Which of them did change?** A page that comes out the same as before isn't
   written or published.

One result changes about 100 of the site's 2,454 files. A new version of the
program rebuilds everything, because the code behind any page may have changed.
Step 2 still leaves out what came out the same.

The whole build finishes before any file is written. If any part fails, nothing is
published.

Production keeps a copy of the site on disk, to compare with and to publish from.
Each file is named by the fingerprint of its contents, and one list says which
address has which file:

```json
{"/seasons/2026/regular-season": "99dfbe9bacb3.html"}
```

This is the same kind of list Cloudflare asks for. `site save` in Go stores its
copies this way now.

There are two of these lists: the site as last built, and the site as last
published. Publish sends the difference between them, and updates the second only
when Cloudflare has accepted the change. So if an upload fails, the next pass has
nothing to build but still has something to publish. A file is deleted once neither
list uses it.

- It calls the season engine directly. The browser's WebAssembly file is compiled
  from the same code.
- Dates are written in UTC, and the browser converts them, as now.
- The "results are late" notice depends on the time. `/last-fetched.json` also
  lists each stage's unfinished kickoff times, and the browser decides, using only
  the page's own stage. It skips matches more than 72 hours past kickoff, as the Go
  server does, so a postponed match doesn't leave the notice up.
- The model evaluation page reads its committed results file, as now.

## Publish

A publish sends Cloudflare a list of every path on the site, with a fingerprint of
each file's contents. Cloudflare answers with the ones it doesn't have, and only
those are uploaded. Then the site switches to the new list in one step.

That switch takes up to a few seconds to reach every Cloudflare location. Files
with a fingerprint in their name need care during it, because a page can ask for a
file that a location doesn't have yet, or no longer has. Cloudflare calls this
[version skew](https://developers.cloudflare.com/workers/versions-and-deployments/version-skew/).

### Explore's data

Four files change with each result. Pages don't name them. They read
`current.json`, which lists the current names, and then load those files.

This stays as it is, with one addition: if a file is missing, the page waits a
moment, reads `current.json` again, and reloads the set. It tries twice, then shows
the existing "charts could not load" message. A data update is then a single
publish. Old data files go on the 24-hour list described below, because the
non-penalty file loads last and must match the others: reading `current.json` again
could name a newer one.

### Forecast Lab and clinching data

While a season is in progress, each Forecast Lab has a data file, and so do the
clinching team pages. The browser loads it to work out a visitor's "what if" picks.
Today its name has a fingerprint, and the pages name it directly, so it would have
the same problem as scripts but with every result.

These get fixed names instead: `lab.json` and `team.json`. The browser checks for a
newer copy each time it loads one, and the name never goes missing. Explore needs
`current.json` because its four files must match each other. Each of these pages uses
only one, so there is nothing to match. A data update is a single publish.

The cost is one small request the first time a visitor uses the tool on a page: the
browser asks whether its copy is current, and downloads the file (about 20 KB) only
if it changed. It then reuses that copy until the page is closed or reloaded.

Two rare cases could still break a page that is already open: a release that changes
the file's format, and the season ending, when the file is no longer built. In the
first, the new format gets a new name. In both, the old file goes on the 24-hour
list described below. So the redirect from a finished season's clinching team pages
must not take in `team.json`, which is one level deeper.

### Scripts and styles

Pages name these directly, as in `site.AAA.css`, and they change only when the code
does. Two rules follow Cloudflare's advice:

**New files go first.** When pages need a script or style that isn't live yet, the
pass:

1. publishes the site as it was, plus the new files;
2. waits 30 seconds;
3. publishes the new pages.

**Old files stay for 24 hours.** They cover pages that were already open. A small
file, `retired.json`, lists each old file and when it was replaced:

```json
{"site.AAA.css": "2027-02-03T18:20:00Z"}
```

- When the new pages go live, each script or style they no longer use is added to
  the list, with the time.
- Every publish includes the current files and the ones on the list.
- Each pass drops files that have been listed for 24 hours, and publishes without
  them.
- If a listed file is used again, such as after undoing a change, it comes off the
  list.

A page left open for more than a day after a release may need a refresh.

### What we learned from publishing the Go site

- 12 pairs of match addresses differ only in letter case, and this Mac's disk
  treats such names as the same file. So we upload through Cloudflare's API, not
  from a folder laid out like the site.
- A header rule for a folder also applies to missing files in it, so a "not found"
  could be cached for a year. Give long cache lifetimes file by file. Only 100
  header rules are allowed, so files on the retired list go without one.
- Redirect rules need a second rule for the address with a trailing slash.
- The "Page not found" page is served at any depth, so its links must start at `/`.
- Cloudflare drops `charset` from content types, so every page must declare its
  own.

## Code

| Crate | Holds | Used by |
| --- | --- | --- |
| `engine` (exists) | League rules, forecasts, clinching, and the views visitors can change | The program and the browser |
| `nwsl-publisher` (new) | `catalog`, `records`, `asa`, `sync`, `build`, `publish`, `evaluate` | The program |

The deciding parts (what's due, how an answer is taken in, which files changed,
what to upload) take values and return values. Only thin code around them touches
the network, disk, or clock. Work happens one step at a time, so it needs no async
runtime.

- `nwsl-publisher run`: one pass. With `--until-loaded`, it repeats every few seconds
  until no stage is unloaded, for setting up or recovering.
- `nwsl-publisher preview`: the site on a local address, for development.
- `nwsl-publisher check`: build everything, and list how it differs from another copy of the
  site.
- `nwsl-publisher evaluate`: test the forecast models against past seasons and write the
  results file, as `cmd/backtest` does now.

## Development

Everything is local. Nothing needs Cloudflare.

Pitchfork runs `nwsl-publisher preview` at a local address, as it runs the Go server today.
It is a small web server, used only for development. It builds the site from a
folder of records and keeps the result in memory, so it writes no site files. It
looks up each address in that result, exactly as written, and follows the same
redirect and "not found" rules as Cloudflare. When a page, style, or script is
edited, it rebuilds. It never asks ASA for anything and can't publish.

- **Data** comes from a folder of records. A season sandbox is another folder, with
  later results removed.
- **A worktree** runs its own preview at its own address.
- **Sync** is tested against a stand-in for ASA, with no network.
- **Browser tests** run against the preview.
- **Skipping unchanged pages** is tested by making changes to records and checking
  that the result equals a full build.

## Running it

macOS's own scheduler, launchd, starts a pass every five minutes. It runs an
installed copy of the program, with its own folder for records and the site,
separate from any checkout. Installing a new copy is the release: the next pass
sees a new program, rebuilds, and publishes.

The job has a macOS account of its own, with no login. What sets it up is in this
repository, with the account's name and the folder as defaults that a local setting
can change. [publisher/README.md](../publisher/README.md#the-job) has the commands.

It needs a Cloudflare token and a Honeycomb key, and can't wait for a 1Password
approval every five minutes. They are in a file that only root can change and only the
job's account can read. A keychain would be no safer: with nobody logged in, whatever
unlocks it has to be on disk too. The token can change only this site, and the key can
only send data.

Honeycomb should be enough to find most problems. A small local log, which the owner
can read, covers a pass that couldn't report.

There is no VM. Its job is to isolate a server that answers the public, and this
program only makes outgoing requests. Once the Go server is gone, nothing else
needs the VM, Caddy, or the tunnel.

Each pass sends [one trace](../publisher/README.md#reporting-to-honeycomb) to
Honeycomb. One alert matters: no successful pass for a while. That covers failures of
the program and the Mac. If it stops, the site stays up and its data ages.

## Getting there

The Go site keeps serving visitors, unchanged, until the switch. It gets fixes but
no features, since a feature would have to be built twice.

1. **One slice through everything.** The 2016 regular season: load it from ASA,
   record it, build its standings page, see it in the local preview, and publish it
   to the test address. *Teaches:* whether these parts fit together, before there
   is much of them.
2. **Sync for a live season.** The rules above.
   *Proof:* feed it ASA's rows from the current database through the stand-in, and
   get the same matches as Go. Then replay a season as it happened, with failures,
   missing matches, and late corrections mixed in.
3. **Pages, one type at a time,** simplest first and Explore last.
   *Proof:* for the same data, each page matches the one Go draws. The
   [differences we want](../publisher/README.md#checking-against-go), such as the late
   results notice, are listed, not hidden.
4. **Move model evaluation.** `nwsl-publisher evaluate` gives the same results as
   `cmd/backtest`.
   *Proof:* from the same data, both write the same files, byte for byte, or both
   [refuse](../publisher/README.md#evaluating-the-models).
5. **Switch the real address** once the tests pass, without waiting for matchdays.
   The Go server keeps running for a short while, with its data up to date, as a way
   back. Then delete the Go code, and retire the VM, the tunnel, and the cache rules.
   If real matchdays turn up something the tests missed, fix it then.

   A Workers route puts the static site in front of the Go server at the same
   address. The DNS record and the tunnel stay as they are, so to go back while the
   server still runs, remove the route and purge the cache. The steps are in the
   README of `cloudflare-infrastructure`, and are tried first on `/seasons/`, an
   address that nothing links to. A problem with only the pages' contents doesn't
   need this: [put back an older version of the site](../publisher/README.md#the-job) instead.

Some of the code is as it is only to match Go. After the switch:

- 2016 to 2018 can put seeds 1 and 4 at the top of the bracket, as later years do.
  `draw` in `publisher/src/build/bracket.rs` has the exception.
- A forecast's seed can be a hash of anything that changes with what the model was
  given. The engine's `exp` has to stay, or something else that gives the same last
  digit on a Mac and in a browser. `f64::exp` doesn't.
- Model evaluation can use `f64::ln` and the engine's random numbers instead of Go's,
  in `publisher/src/evaluate/go.rs`. That changes the results slightly, so write new
  evidence with it.
- README's back-test section and the `nwsl-forecast-evaluation` skill should name
  `nwsl-publisher evaluate`, not `cmd/backtest`.
- [#390](https://github.com/jrduncans/nwsl-season/issues/390), a feature, can start.

What exists in Go now: saving and comparing the site is the check in step 3, and
goes when Go does. The Go publisher gets no more work, and step 1 replaces it.

## Still open

- **Matching Go's HTML exactly.** An exact match is the strongest check and the
  easiest to automate. It also carries over quirks of the current templates. The
  suggestion is to match first, and improve the HTML after the switch.
- **A copy of the records somewhere else.** They can be loaded again from ASA, so
  losing them costs an hour or two. A copy would also cover ASA going away.
- **The browser code.** The current JavaScript moves over as it is. Whether it
  becomes TypeScript is a separate decision.
