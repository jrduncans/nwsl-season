# NWSL publisher

`nwsl-publisher` is the Rust program behind <https://nwsl.jrduncans.com>: it gets match
data from American Soccer Analysis (ASA), builds the site as files, and publishes the
ones that changed to Cloudflare. The files are the *static site*. The
[design](../docs/static-site-design.md) explains why.

It replaced the Go server on December 21, 2026. The Go code is still here until the
[cleanup](../docs/static-site-cleanup-plan.md) is done, and some commands compare with it.

## How it works

Each part reads only what the part before it left.

| Part | Does |
| --- | --- |
| [`catalog`](src/catalog.rs) | Lists the seasons and stages, and facts that ASA's data lacks, such as how many matches each has |
| [`sync`](src/sync.rs) | Works out what is due, asks ASA for it ([`asa`](src/asa.rs)), and checks each answer ([`accept`](src/sync/accept.rs)) |
| [`records`](src/records.rs) | Keeps what we know as files |
| [`build`](src/build.rs) | Turns records into pages, with no clock and no network |
| [`publish`](src/publish.rs) | Sends Cloudflare a list of every file, and uploads the ones it lacks |
| [`pass`](src/pass.rs) | Does those in turn, once |
| [`telemetry`](src/telemetry.rs) | [Tells Honeycomb](#reporting-to-honeycomb) what the pass did |

[`evaluate`](src/evaluate.rs) is separate: it
[tests the forecast models](#evaluating-the-models) on past seasons' records.

The records are one file per stage, with a match on each line, and three others:

- `teams.json` has the teams. It is loaded when a match names one it lacks.
- `checks.json` says when ASA last gave a good answer about each stage, when an
  answer last failed, which the current Playoffs' pages warn about, and which
  matches are missing from ASA's list. It also has when each recent match was
  last asked about. Delete it to check everything again, such as after adding
  a field to the records.
- `2016/regular-season.rejected.json` appears if an answer was rejected. It has
  the reason and the answer.

### What a pass asks for

A pass makes at most three checks. Each asks for results or xG, either for a whole
stage or for the matches in it that are due. They go in this order:

1. The current season's matches that are due for a look at their results.
2. The current season's matches that are due for a look at their xG.
3. Stages of the current season that were never loaded.
4. Every hour, the current season's regular season while ASA has no schedule for it,
   and its Playoffs from the end of the regular season until every match is finished,
   or while a match is missing. ASA can list a match that won't be played, so the
   number of matches doesn't tell whether the list is done.
5. The rest of the current season: every 7 days, or 30 once it has nothing left to
   play.
6. Past stages that were never loaded, newest first.
7. One past stage that was last checked 30 days ago.

Matches in past seasons are only checked with their whole stage. In the current
season, when a match is due depends on its kickoff and what we have:

| The match | Result | xG |
| --- | --- | --- |
| No result, from 2 hours to 3 days after kickoff | Every pass | |
| No result, later than that | Every 6 hours | |
| Has a result, up to 3 days after kickoff | Every 6 hours | |
| Abandoned, since it may be resumed | Every 6 hours | |
| Finished without xG, up to 5 days after kickoff | | Every pass |
| Finished without xG or its penalties, later than that | | Every 6 hours |
| Has xG, up to 5 days after kickoff | | Every 6 hours |

A check of the whole stage counts as a check of each match in it. Later corrections
are found by those checks. A stage's first xG comes from one too, unless that has to
wait.

After an answer about a whole stage that we couldn't use, the same check waits an
hour. That includes xG whose penalties failed to load, though the xG itself is kept.
Matches are asked about again in the next pass, or in 6 hours if ASA answered but their
penalties don't add up. If ASA doesn't answer at all, the pass ends and the next one tries again.

If the second try fails too, for the current season, every pass counts as failed until
one works, including those that only wait. Otherwise the passes in between would look
fine, and the alert for an hour without a good one would never come.

ASA lists only finished matches unless a request names the other statuses, so every
request for matches does.

### What it believes

The catalog has each stage's size, so a short list is rejected. A match that is
left out when we ask about it by ID is kept, because ASA often does that. An answer
with a match we didn't ask about is rejected. Three cases are different:

- **The current Playoffs** grow as teams qualify. A match that ASA stops listing is
  marked missing, and removed if it's still missing an hour later, or a day later
  if it has a result.
- **A stage of the current season** may have nothing yet. An empty answer is fine
  until we have a match in it, or xG. A past season's matches and xG can't be empty.
- **Awarded matches** aren't listed by ASA. The two in 2021 count toward its size,
  but aren't in the records.

xG for a match that isn't finished in our records is ignored. If the match has been
played, it is asked for again once we have the result.

Add a new season to the catalog only once ASA has its whole schedule. Until then
nothing is published: the site stays up, but as it was. `mise run publisher-run` says
whether it loads and builds, so run that before installing the new version. At the
same time, replace `Size::Filling` on the old
season's Playoffs with the number of matches. A test checks this.

### The built site

It is a folder of files named by their contents, and two lists of
which address has which: `built.json` and `published.json`. What to publish is the
difference between them, apart from [old files](#publishing) that stay for a day.
Cloudflare's header and redirect rules are on the lists too, as `/_headers` and
`/_redirects`.

Scripts, styles and images come from the Go server's
[`internal/app/static`](../internal/app/static), so there is one copy to edit.
Templates and those files are compiled in, so a change to one needs a rebuild.

### Which pages are drawn again

Every pass reads all the records and works out the facts each page needs, such as a
season's teams, scores, and xG. `drawn.json` has a fingerprint of the facts each page
was last drawn from, and the name of the file that came out. If the fingerprint is
the same, the page keeps that file. A new version of the program draws every page.

A page is a [`Page`](src/build.rs): its facts, and a function that draws it from
those alone. So a fact that's left out doesn't compile, rather than leaving the page
out of date. A fact the page doesn't use draws it again for nothing.

[`tests/rebuild.rs`](tests/rebuild.rs) changes records one at a time. After each, it
checks which pages were drawn, and that the site is the same as if all of them had
been. Add each new page to it.

### The sitemap

[`sitemap.xml`](src/build/sitemap.rs) lists the pages that search engines should
find, in the same order as Go's. A stage is there once it has a match. Explore's
[list](src/build/explore/listed.rs) leaves out some pages that exist: a team's Match
by match in a season it didn't play in, Head to head for two teams that haven't met,
and the newest season under its own address.

A past season's pages have the date of its last match. The current season's have the
time that a match in the stage last changed (`changed` in its record), and Explore's
have the latest of all. Model evaluation changes only with the program, so it has no
date.

### Brackets

[`catalog`](src/catalog.rs) has the slots of each bracket, and where each slot's teams
come from: a seed, or the winner of an earlier slot. [`bracket`](src/build/bracket.rs)
finds each match's slot. The order of kickoff tells its round. Then it needs the
winners of the slots before it, and where two slots would do, the seeds choose.

Seeds are places in the regular season, worked out from its record. The Playoffs get
them only once that table is final, and a team that the rules can't separate from
another has none. A match that fits no slot, or has no winner, leaves a gap and a
warning on the page, rather than stopping the build.

Until the table is final, the current Playoffs' address has a page that says only
that there are no matches yet, which nothing links. Their bracket is drawn as soon as
it is final, before ASA lists a match. Then the seeds decide the bracket, as in Go: they fill the slots that have no
match yet, and a match goes only in the slot that its teams were sent to, so a round
that ASA has listed part of can't land in the wrong slots. Each slot whose teams are
known and whose match is left to play shows its odds, which the match list shows too.
The final is played at a neutral stadium unless one finalist uses it most at home.

While the seeds decide the bracket, a match that doesn't fit it, or has no winner,
makes the page list the matches below it, as the match list does. If ASA's last
answer about the current Playoffs' matches as a whole couldn't be used
(`matches_failed` in `checks.json`), the bracket says it may be out of date, and so
does the match list until it has a match, as in Go. Go no longer records such an
answer, so it never says this now.

### Match pages

A match in the regular season or the Playoffs has a page that compares its two teams
([`match_page`](src/build/match_page.rs)). In the regular season, it ranks them among
the teams with a result before kickoff, so a later result changes nothing on it, and
says which team comes in short of rest or with a third match in nine days. In the
Playoffs, it ranks them over the whole regular season, and names the round. The
final also says whether it is at one finalist's stadium, by the same rule as the
odds. Its link to Explore's Head to head shows once both teams have a regular-season
result.

In the current season, each match page also shows the default model's outlook,
predicted goals, and factor breakdown ("How the model gets there"). A regular-season
match fits the model to earlier results (or all results if upcoming) with the full
schedule's load; a playoff match fits it to the regular season without schedule load.
The current season's final includes three venue variants (neutral, home, and away) so
visitors can switch assumptions in the browser.

### Late results

Go writes the earliest unplayed kickoff into each page, so its script can say that
results may be delayed once a match should have finished. A page here can't know the
time it's read at, so `/last-fetched.json`, which every pass writes, also lists each
stage's unplayed kickoffs under `unfinished`. A page of a stage with matches left has
the hidden notice, named by its stage, and `last-fetched.js` shows it if one of those
kickoffs was between 2.5 and 72 hours ago, the same window as Go's. That script is
shared with Go, whose pages have no such notice, so there it changes nothing.

### Forecasts

The [engine](../engine/src/forecast_models.rs) has the models, which work out the
goals each side of a match is expected to score. [`forecasts`](src/build/forecasts.rs)
gives them a season from the records, and works out the seed for each simulation. The
seed is a hash of what the model was given, down to the last bit of the xG, so that it
equals Go's and the chances do too. The match list of a season in progress shows the
default model's chance of each result in its upcoming matches, which need no
simulation. The current Playoffs show the same model's chances too, fitted to the
regular season, with each team's chance to go on after a draw.

A regular season in progress has a [Forecast Lab](src/build/forecast_lab.rs): a
page for each model, and `forecast/data/lab.json`, which has what each model expects
of every match left, its seed, the bracket, and the places each team has settled.
The engine's `forecast_lab` plays 50,000 seasons for each page and draws its
contents, and the browser does the same from `lab.json` when a visitor assumes
results or compares models. The default model's page is at `forecast`, and its own
model's address leads there.

The current Playoffs have one too ([`playoffs_lab`](src/build/playoffs_lab.rs)), from
the moment the regular season's table is final until they are over, and the regular
season's leads there, model by model. Its `lab.json` has the bracket, the seeds, the
matches so far, and each model's chances to advance in a match between any two teams.
The engine's `playoffs_forecast` plays the rest of the bracket 50,000 times for each
page, and again for each winner of each match left before the final. Each model's seed
also hashes how far the Playoffs are, as Go's does: the seeds, the match in each slot,
and every playoff match as Go's cache has it, so a new result changes every chance.
While the matches don't fit the bracket, or ASA's last answer about them couldn't be
used, the odds are withheld, and the page says why.

### Explore's pages

[`explore/page.rs`](src/build/explore/page.rs) plans Explore's pages. Compare teams has
one for each season, and each League trends view has one. The four Team profile views
have one for each team, besides:

- **Match by match** has one for each team in each season, whether or not the team
  played in it, because the season stays chosen when someone picks another team.
- **Head to head** has one for each two teams with a match in any stage, in both
  orders. They may not have met yet: match pages link it before they do.

A page has what its view shows first: the controls, the notes, and the tables.
`explore.js` draws the charts, and any other choice, from the data files below.

Each view has a panel in [`panels`](src/build/explore/panels.rs), whose facts are only
the text and numbers in it. So a new score draws Parity again only if it changed
someone's points, and Scoring trend only if one of its notes changed. A result draws
Match by match again for its two teams, in its season, and Head to head for the two of
them, but Rankings and Season by season for every team whose ranks or league records
it changes. Tests in `tests/rebuild.rs` list what each kind of change draws.

A page has its text and tables both with penalties and without them, and `site.css`
shows one or the other. [`text`](src/build/explore/text.rs) puts "non-penalty" into
a label, by the same rules as `explore.js`.

### Explore's data

Explore's charts read their data from JSON files at `/explore/data/`.
[`explore`](src/build/explore.rs) builds them from every regular season.
`shared.json` has each team's seasons on both bases, the thresholds for the
Shield and the Playoffs, the league's parity, every match for Head to head, the
views, and each team's address. All of it is worked out the way Go's `history`
package does it, and the files match Go's byte for byte, numbers included.
[`payload`](src/build/explore/payload.rs) writes JSON as Go's `payload` does:
each number with a fraction rounded to 6 places, and `<`, `>` and `&` escaped.
Head to head dates each match in its stadium's time zone, from
[`venues`](src/build/explore/venues.rs).

`all.json` and `non-penalty.json` have the rest, on one basis each: the league's
goals and xG a match and its home advantage in each season, every team's values and
ranks, the best and worst of each season, and what Match by match compares a team
with, such as the average playoff team. A team's matches are places in
`shared.json`'s list, so each match is stored once. While a season is underway, its
playoff teams and Shield favorite are the ones the default model projects, from the
same simulation as Forecast Lab's page ([`baseline`](src/build/baseline.rs)).

`views.json` has every view's panel, as HTML, which `explore.js` adds to a page when
someone picks another view.

Each of these files is `versioned`: it is served at its address with the start of its
fingerprint added, such as `shared.0123456789ab.json`, and cached for a year.
Each one gets its own header rule, which counts toward Cloudflare's limit of
100. Every page finds them through `current.json`, which browsers check each time. It
names what the other files became, so it is made once they are drawn.

Where a regular season's finishing order is tied at a threshold's place, Go
uses the Playoffs and recorded exceptions to break it. No season needs that, so
here that threshold only says the order is ambiguous.

### Clinching

[`clinching`](src/build/clinching.rs) asks the
[engine](../engine/src/clinching.rs) which outcomes each team of a regular season has
clinched, and what the next matchday can settle, including which teams it can knock
out of the playoffs. It keeps the evidence that Go stores with each answer, so that
`publisher-check` can compare all of it. Go stores the answers once for each change to a
season; the build works them out again each time, which takes well under a second.
The standings use them for their badges and elimination marks, and the clinching
page shows them.

The [clinching page](src/build/clinching_page.rs) lists, in table order, each team
that has clinched something or that the next matchday can settle something for.
[`clinching_words`](src/build/clinching_words.rs) words each scenario as Go does:
it groups a team's scenarios by its own results, then says what each of them needs
from the other matches, as one list where it can ("all of", "any of", "at least 2
of"). Before any team has clinched or can, the page lists what each one clinches by
winning its own matches. Where Go has no matchday answers, it says that they are
pending. On decision day, when the next matchday is the rest of the season, Go draws
each contender's answers through the season engine instead, and so does the page
here: [`clinching_data`](src/build/clinching_data.rs) gives the engine's
[`clinching_team`](../engine/src/clinching_team.rs) the season, as Go's
`clinchingTeamData` does, and the engine words what each result clinches and what
ends the team's season. The engine considers no score beyond the most lopsided
result, and the most goals by one team, of the finished regular seasons before (with
their awarded matches) and this one so far.

From the time the matches left are few enough to answer for the rest of the season,
each contender has a page of its own
([`clinching_team_page`](src/build/clinching_team_page.rs)), which the season engine
draws from the same data, published as `clinching/data/team.json`, with the default
model's forecast: its seed, and the goals expected in each match left. The engine runs
that forecast once for all of the pages, as Go takes it from its cache. When a visitor
assumes results, the browser runs the engine (`engine.wasm`) on `team.json` and draws
the page again.

Before then, from the first time a matchday can settle something, each contender's
page is an outlook ([`clinching_outlook`](src/build/clinching_outlook.rs)), as Go's
`clinchingTeamOutlook` draws it: a line for each outcome, saying that the team has
clinched it or can't get it, or how many wins clinch it without help, with the chance
of it. The chances are Forecast Lab's: the default model plays the rest of the
season and the Playoffs' bracket with nothing assumed, so they differ from the full
pages' forecast, which leaves the bracket out. The build runs that once for all of
the pages.

The answers rest on points alone while matches are left. Until the season has every
match the catalog says it will, and none is abandoned, each one is unresolved, and an
abandoned match leaves no matchday answers at all, as in Go.

## Commands

Development data goes in `data/static-site`, which Git ignores. The site serves the
season engine that browsers run, so it can't be compiled before
`mise run engine-build`; the tasks below run that first.

```sh
mise run publisher-run --until-loaded   # load every stage from ASA, and build
mise run publisher-run          # load only what's due, and build
pitchfork start site       # preview at the address `pitchfork status site` prints
mise run publisher-check        # compare with the Go site
mise run publisher-check-sync   # compare every match with the Go server's database
mise run publisher-evaluate     # test the forecast models against past seasons
mise run publisher-check-evaluation   # compare that with Go's
mise run test-publisher         # no network: stand-ins for ASA and Cloudflare
mise run test-publisher-e2e     # its browser tests, after `mise run e2e-install` once
```

Neither `publisher-run` publishes anything. Loading every stage takes about 100 requests
and a few minutes. It stops early, and fails, if ASA doesn't answer or the stages
left have to wait an hour.

[`tests/replay.rs`](tests/replay.rs) replays the 2026 season, in about a minute
and a half, with ASA failing, leaving matches out, moving them, and correcting them
late. At ten dates, from the published schedule to the end of the Playoffs, it also
builds the site. Each build has to match one made from nothing, every link in it has to work, and
the pages have to say what fits the date.

`publisher-check-sync` loads every stage from the ASA rows saved in
`data/nwsl-season.sqlite`, through a stand-in, so it needs no network. It fails if
any match differs from what Go stored.

The browser tests are in [`e2e`](../e2e), and open this site. Three of them are about
how the Go server syncs, and open that instead: `TestJ4IncompleteInventory`,
`TestJ6ASAErrors`, and `TestJ7SchedulerPath`. `mise run test-e2e` runs them too, and
`test-publisher-e2e` leaves them out. To run some of the tests by hand:

```sh
mise run e2e-preview   # after a change to the site, or the tests open the old one
NWSL_CONFIG_FILE=/dev/null go test -tags e2e -count=1 -run '^(TestExplore|TestPages$)' ./e2e/
```

For as long as the Go server is here, `NWSL_E2E_GO=1` before `go test` opens that, to
compare the two.

On Go, some fail from January 1, 2027, because its clock ends the 2026 season then.
The three about its sync are skipped from that day. The static site takes the current
season from its catalog.

[`static_site_test.go`](../e2e/static_site_test.go) covers what the browser sees
differently from the Go site, such as redirects and the page for unknown addresses.

[`examples/preview_tests`](examples/preview_tests) serves the site that they open. Its
[`scenarios.rs`](examples/preview_tests/scenarios.rs) makes up the matches of each
named scenario, such as `season-trend`, and saves them as records. The regular seasons
of `half-season`, `late-season`, and `playoffs-waiting`, and of the scenarios like them,
are dated from today, or from a time given after the folder. The site is built once, so
a test of what a result changes opens a second site, such as `late-season-won`. To see
how the tests do on another day, such as after New Year, set it for the site and the
browser together:

```sh
NWSL_E2E_TODAY=2027-01-15T12:00:00Z mise run test-publisher-e2e
```

While the Go server's own test data exists, `TestStaticScenariosMatchGo` checks that
both have the same matches. To look at a scenario, name it and an empty folder:

```sh
cargo run --manifest-path publisher/Cargo.toml --example preview_tests -- season-trend "$(mktemp -d)"
```

### Checking against Go

`publisher-check` builds the whole site with Go and with Rust from the same data, and
lists the addresses that differ. It does this for the local cache and for copies of
it from earlier in the 2026 season, because a season in progress has pages that a
finished one doesn't:

| Copy | 2026 |
| --- | --- |
| `current` | As it is in `data` |
| `preseason` | Nothing played |
| `matchday2` | 11 matches played |
| `matchday18`, `matchday22`, `matchday25`, `matchday26` | Played through that matchday |
| `playoffs` | Regular season finished, no playoff matches yet |
| `semifinals` | One semifinal played, the other to play, and the final not listed yet |

```sh
scripts/publisher-check semifinals matchday25   # only these
```

It makes `preseason`, `matchday2` and `semifinals` itself if they're missing. Delete
one from `data` to make it again. The others are the
[season sandboxes](../README.md#season-sandboxes), and the check fails without them.
What it compared is in `work/publisher-check/<copy>`, as `go` and `records`.

[`scripts/publisher-records.sql`](../scripts/publisher-records.sql) makes the records from what
Go stored. The ones in `data/static-site` won't do, even for `current`: ASA may have
corrected a match since Go last asked.

It fails if any address differs, or only one site has it. None do in any copy. It
allows only these differences:

- The scripts, styles, and images that only this site has. Go saves only those that a
  page links to, such as the season engine, which only a season in progress uses.
- The [late-results notice](#late-results), which Go writes only once a match should
  have finished, and its copies were saved long after their kickoffs.
- What `/last-fetched.json` has.
- The names of `lab.json` and `team.json`. Go's have a fingerprint, so their cache
  headers differ too.
- The times in the sitemap. Past seasons' dates must match.

No copy has an abandoned match, a tie that the rules can't settle, or xG without a
penalty split, so those need tests of their own.

It also compares the [clinching](#clinching) answers with the ones Go stored in the
copy, which [`scripts/publisher-clinching.sql`](../scripts/publisher-clinching.sql) writes to
`work/publisher-check/<copy>/clinching.json`.

## Evaluating the models

`nwsl-publisher evaluate` tests the forecast models against past regular seasons, by the
[rules in the main README](../README.md#command-line-tools), as Go's `cmd/backtest`
does. For each day of a season, each model gets only what was known before it, then
is scored on that day's matches and on the final table.

```sh
mise run publisher-evaluate   # under a minute
```

This writes `report.json` and `report.md` to `work/publisher-evaluate`, which Git ignores,
and never to the published evidence in `docs`. To replace that, which needs the
owner's approval, copy the two files over `docs/model-evaluation-v1.json` and
`docs/model-evaluation-v1.md`. The Model evaluation page has the JSON compiled in, so
it changes with the next build of the program.

The records hold everything it needs: each match's kickoff, status, score, xG, and
penalty split, and the teams' names, which order teams that the rules can't separate.
Records loaded from ASA give the same results as Go's cache does.

It refuses to write anything unless every season passes its audit and each final-test
season has xG for at least 95% of its matches. `--allow-incomplete` writes a report
marked incomplete, for looking into a problem.

To work on a new model, add it to `CANDIDATES` in [`evaluate`](src/evaluate.rs), and
score it on development seasons only, with the others still counting as history:

```sh
mise run publisher-evaluate --score-seasons 2017,2019,2022,2024 --candidates new-model-v1 \
  --allow-incomplete
```

### Checking the results against Go

`mise run publisher-check-evaluation` runs both on the same data and fails if a byte of
either report differs. It takes under a minute, with fewer simulations than the
evidence has; `mise run publisher-check-evaluation 20000` has as many. Besides the standard
evaluation, it tries development seasons alone, other options, and copies of the cache
with an abandoned match, missing xG and penalty splits, an unfinished season, and a
season missing. Where Go refuses, ours has to refuse for the same reasons.

To match Go's last digit, [`go`](src/evaluate/go.rs) has Go's logarithm and its random
numbers. These differ on purpose:

- `--json` and `--markdown` are required. Go writes over the published evidence unless
  told otherwise.
- There is no `-stage`, because only regular seasons have rules here, and no
  `-comparison-window`, because `development` is the only one that Go accepts.
- `--generated-at` is in whole seconds if it isn't given.
- A team with two matches at the same time fails the season's audit, with the reason.
  Go stops with an error, even with `-allow-incomplete`.
- A match whose team isn't in `teams.json` stops it with an error. Go fails the
  season's audit.
- The advice after a refusal names this program's commands.

## Reporting to Honeycomb

With `--honeycomb <file>`, a file with a `HONEYCOMB_API_KEY=` line,
`nwsl-publisher run` tells Honeycomb about each pass, as
[one trace](src/telemetry.rs) in the dataset `nwsl-publisher`:

| Span | Has |
| --- | --- |
| `publisher.pass` | The whole pass. It failed if any part did, as the exit code says |
| `publisher.check` | One request to ASA: the stage, how many matches it asked about, and how many changed |
| `publisher.build` | How many pages were drawn, and which files changed |
| `publisher.publish` | How many files were uploaded, and the version that is live. There is none when nothing changed |

A failed span has the whole error as its `status_message`. The
[catalog](../docs/telemetry/catalog/publisher.md) has every name, and a test checks
that the program sends only those. `service.version` is the commit in
`NWSL_PUBLISHER_VERSION` when the program was compiled, or its fingerprint without one.

It is sent once, at the end of the pass, straight to Honeycomb. If that fails, the
pass says so on standard error and is otherwise unharmed. So a pass that crashes, or
can't read the key, has no trace. The key and the Cloudflare token are never in a
trace.

## The job

On the owner's Mac, launchd runs `nwsl-publisher run` every five minutes. It publishes
to the Cloudflare Worker `nwsl-static`, which has only static files, and answers for
<https://nwsl.jrduncans.com>.

```sh
mise run publisher-job install        # set it up, or put in a new version
mise run publisher-job keys           # replace its keys with the ones in publisher-job.env
mise run publisher-job status         # when it last ran, and the end of its log
mise run publisher-job pause          # stop making passes, even after a restart
mise run publisher-job resume         # start again, and publish the site as it is now
mise run publisher-job remove --yes   # take it all off the Mac
```

[`scripts/publisher-job`](../scripts/publisher-job) builds as you, then asks for
your password. Installing is the release: the program is built from the commit that is checked out,
and the next pass draws every page again and publishes what changed. While the job is
paused, installing doesn't start it.

To go back to an older version of the program, check out its commit and install that.
It ignores anything in the records that it doesn't know.

To put back an older version of the site at once:

1. `mise run publisher-job pause`. Otherwise the next change would replace it. After an
   hour, Honeycomb's alert for no good pass goes off, which is expected.
2. In Cloudflare's dashboard, open the Worker's **Deployments** and roll back to the
   version you want. The log names each version. Only the last 100 are offered.
3. Fix the cause and install the fix.
4. `mise run publisher-job resume`. The first pass publishes even if nothing changed.

The job has an account of its own, `_nwsl-publisher`, which can't log in:

| Where | What | Who |
| --- | --- | --- |
| `/Library/Application Support/nwsl-publisher/nwsl-publisher` | The program | Only root can change it |
| `/Library/Application Support/nwsl-publisher/keys` | The keys | Only root can change it, and only the job can read it |
| `/Library/Application Support/nwsl-publisher/data` | The records, and the site as built and published | Only the job |
| `/Library/Logs/nwsl-publisher/publisher.log` | What each pass printed. macOS starts a new one at 1 MB and keeps five | Anyone can read it |

The first install copies `data/static-site`, so the job knows what is already
published and doesn't ask ASA for every season again.

To use other names, set `NWSL_PUBLISHER_ACCOUNT` or `NWSL_PUBLISHER_FOLDER` in
`mise.local.toml`, before the first install. Only root may be able to change the
folder's parents. `/usr/local` won't do where Homebrew gave it to you.

### Its keys

The first install reads the keys from `publisher-job.env`, which Git ignores. Mount it
from a 1Password Environment with two variables, so they are never in a file of yours:

- `CLOUDFLARE_API_TOKEN` can edit only the Worker `nwsl-static`. The private
  `cloudflare-infrastructure` repository makes the Worker and says how to make the
  token.
- `HONEYCOMB_API_KEY` is an ingest key, which can only send data. It has to be allowed
  to create datasets, for the first trace.

Keep the `keys` file out of backups. Backup programs run as root, so they can read it.

## Publishing

`nwsl-publisher run` publishes only when given all three of `--account`, `--worker` and
`--credentials`, a file with a `CLOUDFLARE_API_TOKEN=` line. It reads none of them
from the environment. Otherwise it says what it would publish.
[The job](#the-job) gives it all three.

A publish replaces the whole site at that Worker. `published.json` is what this folder
last published, not what the Worker has, so publish to a Worker from one folder only: the job's.
`live.json` has the Worker's name and the version that went live. If it is missing or
names another Worker, the next pass publishes everything again, and keeps the files that
the site no longer has for another 24 hours.

A new version takes a few seconds to reach all of Cloudflare, and people keep pages
open for longer. [`release`](src/publish/release.rs) keeps both from asking for a file
that isn't there:

- **New scripts and styles go first.** If the new pages need one that isn't live, the
  pass publishes the site as it was with those files added, waits 30 seconds, and then
  publishes the new pages. If it stops in between, the next pass does the rest.
- **Old files stay for 24 hours.** `retired.json` says when the site stopped having
  each script, style, image, or data file. Every publish includes them, without header
  rules, because those are limited. The first pass after their day publishes without
  them. A file that the site has again comes off the list.

New data files don't go first, because they change with every result. Instead,
`explore-start.js` tries again if one is missing: it waits two seconds, reads
`current.json` again, and loads the set again, twice at most.

A finished season's clinching team pages redirect, but only one level down, so an open
page can still load `clinching/data/team.json`. `*` in our redirects means one name,
which is a placeholder in Cloudflare's rules (`:name`), because Cloudflare's own `*`
takes in every address below.
