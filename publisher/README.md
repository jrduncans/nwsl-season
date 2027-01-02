# NWSL publisher

`nwsl-publisher` is the Rust program behind <https://nwsl.jrduncans.com>: it gets match
data from American Soccer Analysis (ASA), builds the site as files, and publishes the
ones that changed to Cloudflare. The files are the *static site*.
[Why it's built this way](#why-its-built-this-way) has the reasons.

It replaced a Go server on December 21, 2026. That code is in Git, at the tag
`go-server-final`. "Go" in tests means that server, whose
answers this program was checked against.

## How it works

Each part reads only what the part before it left, and
[`tests/layers.rs`](tests/layers.rs) checks that none uses a part that uses it. It checks the modules inside `build` the same
way: first those that pages are made from, and then the pages.

| Part | Does |
| --- | --- |
| [`catalog`](src/catalog.rs) | Lists the seasons and stages, and facts that ASA's data lacks, such as how many matches each has |
| [`seasons`](src/seasons.rs) | Works out which seasons the site has, from the catalog and the records |
| [`sync`](src/sync.rs) | Works out what is due ([`due`](src/sync/due.rs)), asks ASA for it ([`asa`](src/asa.rs)), and checks each answer ([`accept`](src/sync/accept.rs)) |
| [`records`](src/records.rs) | Keeps what we know as files |
| [`build`](src/build.rs) | Turns records into pages, with no clock and no network |
| [`saved`](src/saved.rs) | Keeps the built site on disk, and draws only the pages whose facts changed |
| [`publish`](src/publish.rs) | Sends Cloudflare a list of every file, and uploads the ones it lacks |
| [`pass`](src/pass.rs) | Does those in turn, once |
| [`telemetry`](src/telemetry.rs) | [Tells Honeycomb](#reporting-to-honeycomb) what the pass did |

[`evaluate`](src/evaluate.rs) is separate: it
[tests the forecast models](#evaluating-the-models) on past seasons' records.

The records are one file per stage, with a match on each line, and these others:

- `2016/regular-season.shots.json` has the shots of a stage's matches, with a match on
  each line. The Regular Season and the Playoffs have one. It is apart from the stage's
  own file because `changed` there dates the sitemap, and shots only add to a match's page.
- `2016/regular-season.passing.json` has how many passes each team tried and completed
  in a stage's matches, by the third of the field where they started, in the same way. The
  Regular Season and the Playoffs have one.
- `teams.json` has the teams. It is loaded when a match names one it lacks.
- `stadiums.json` has the name and state of each stadium that a match names and
  [`venues`](src/venues.rs) doesn't list. It appears with the first.
- `checks.json` says when ASA last gave a good answer about each stage, when an
  answer last failed, which the current Playoffs' pages warn about, and which
  matches are missing from ASA's list. It also has when each recent match was
  last asked about, and whose shots didn't add up. Delete it to check everything again, such as after adding
  a field to the records.
- `next-season.json` says when ASA was last asked for [the season after the current
  one](#the-offseason), how many matches it had, and since when they haven't added up.
  Delete it to ask again in the next pass.
- `preview-synced.json` says when the [local preview](#the-previews-syncs) last
  synced. Only development records have it.
- `2016/regular-season.rejected.json` appears if an answer was rejected. It has
  the reason and the answer. No other raw answers are kept. A next season's list that
  doesn't add up is kept in the same way.

A field that ASA left out of a match stays out, which is different from false or zero.
A stage's file is written only when a match in it changes, and `changed` says when that
was. Each file is replaced whole, so a crash leaves the old one, and a lock file stops
two passes from running at once.

The records have no copy of their own. Without them, a pass with `--until-loaded` gets
everything that ASA still has.

### What a pass asks for

When the current season is over, a pass first asks for the next one, at most
[once a day](#the-offseason).

Then it makes at most three checks. Each asks for results or xG, either for a whole
stage or for the matches in it that are due, or for the shots of up to 40 matches,
or for the passes in some matches. They go in this order:

1. The current season's matches that are due for a look at their results.
2. The current season's matches that are due for a look at their xG.
3. Stages of the current season that were never loaded.
4. Every hour, the current season's Playoffs from the end of the regular season until every match is finished,
   or while a match is missing. ASA can list a match that won't be played, so the
   number of matches doesn't tell whether the list is done.
5. The rest of the current season: every 7 days, or 30 once it has nothing left to
   play. Its Challenge Cup is every day until ASA lists a match, because the match can
   be days away by then.
6. The current season's matches that are due for a look at their shots.
7. The same for their passes.
8. Past stages that were never loaded, newest first.
9. One past stage that was last checked 30 days ago.
10. Past matches whose shots are due, newest season first.
11. Past matches whose passes are due, newest season first.

After those, it asks for ASA's stadiums if a match names one that
[`venues`](src/venues.rs) doesn't list and we haven't asked about. While ASA
doesn't say which state it is in, that is again every 7 days. If the answer can't be used,
the next pass asks again, and it doesn't count as a problem, because the site has
[another way to tell the time zone](../docs/explore-guide.md#venue-local-dates).

Results and xG in past seasons are only checked with their whole stage. In the current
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

Shots are due as often as xG, for matches in the Regular Season and the Playoffs. If
ASA's don't add up, or the match's score or xG has changed since we got them, it is every
six hours until they fit again. A past season's are loaded once, and asked for again when the match's score or xG changes,
or after 30 days if ASA had none or they didn't add up. A match that has a goal
[without its scorer](../docs/asa-source-data.md#shots-nwslgamesshots), kept before we took
names, is asked for once more. Loading all of them takes about 50
requests, or an hour and a half of passes.

Passes are due for the matches in the Regular Season and the Playoffs that have xG. They are
asked for by the matches' dates, with one request for each third of the field, so three can get a
whole season's. Matches whose passes were kept without the thirds are due again, and keep
what they have until then. In the current season, that is
every hour until they come, and then every 6 hours, up to 5 days after kickoff. Later than
that, it is every 6 hours if they are missing, don't add up, or came with another xG than
the match has now. A past season's are loaded once, and then treated like its shots.

A check of the whole stage counts as a check of each match's result or xG. Later corrections
are found by those checks. A stage's first xG comes from one too, unless that has to
wait.

After an answer about a whole stage that we couldn't use, the same check waits an
hour. That includes xG whose penalties failed to load, though the xG itself is kept.
Matches are asked about again in the next pass, or in 6 hours if ASA answered but their
penalties don't add up. If ASA doesn't answer at all, the pass ends and the next one tries again.

Shots and passes wait an hour too, for all of a stage's matches, after an answer that made
no sense. If ASA doesn't answer about either, the rest of the pass goes on without them.

If the second try fails too, for the current season, every pass counts as failed until
one works, including those that only wait. Otherwise the passes in between would look
fine, and the alert for an hour without a good one would never come.

ASA lists only finished matches unless a request names the other statuses, so every
request for matches does.

### What it believes

A whole answer is checked before any of it is used. If it fails, the records stay as
they are. The one difference between the two kinds of check is a match that isn't in the
answer. Only a check of a whole stage can remove it. ASA often leaves out a match that
it was asked about by ID, so that says nothing.

| ASA sends | What happens |
| --- | --- |
| An undecided fixture: not played, no score, and blank or identical teams | Skip that row. ASA lists an undecided final this way |
| Any other malformed row, a duplicate match, or one we didn't ask about | Reject the answer |
| An unknown team | Load the teams once, then check the answer again |
| A whole-stage list that is empty, where we have matches, or that doesn't fit the stage's size in the catalog | Reject the answer |
| A finished match we have as unfinished | Take it |
| An unfinished match we have as finished | Keep ours |
| Anything new about a match we have as abandoned | Take it, unless its update time is earlier. It may be resumed or replayed |
| A finished match that differs from ours | Take it if its update time is later |
| An unplayed match that differs from ours | Take it, because ASA can leave out the update time before kickoff |
| A match whose teams changed | Take it, and drop the xG of the old teams |
| A 0–0 shootout with no shootout played | Keep no shootout |
| xG for a match without it, or different xG | Take it |
| No xG for a match that has it | Keep ours |
| xG for a match we don't have as finished | Ignore it. It is asked for again once we have the result |
| A new or different penalty split | Take it, even if the xG is the same |
| No penalty split, one that doesn't add up, or a failed request for it | Keep ours, take the match's xG, and report it |
| Shots that give the match's score, with [own goals worked out](../docs/asa-source-data.md#shots-nwslgamesshots) | Take them |
| Shots that don't | Keep ours, take the other matches', and report it |
| No shots for a match | Keep ours, and ask again |
| Shots for a match we didn't ask about, by a team that isn't in it, or with a score that goes down | Reject the answer |
| Passes where each team's row agrees with the other's | Take them |
| Passes where they don't, or only one team's | Keep ours, take the other matches', and report it |
| No passes for a match | Keep ours, and ask again |
| Passes for a match we didn't ask about | Ignore them. A request by date gets others |
| A team's passes in a match twice | Reject the answer |
| A whole-stage list that fits the stage's size, without a match we have | Remove the match |
| The current Playoffs' list, without a match we have | Mark it missing. Remove it if it's still missing an hour later, or a day later if it has a result |

The current Playoffs are the only stage without a known size, because they grow as teams
qualify. ASA has left out a played semifinal and the final from one answer to the next.
A stage of the current season may have nothing yet, so an empty answer is fine until we
have a match in it, or xG. A past season's matches and xG can't be empty. ASA doesn't list
awarded matches. The two in 2021 count toward its size, but aren't in the records.

The penalty split comes from a second request, made only when the first returned some
xG. That part of ASA's API refuses match IDs, so a check of due matches asks for their
dates, with a day on each side.

[`goals`](src/goals.rs) works out a match's goals, in order, from its shots. Use
`MatchShots::goals` for them: it gives none if the match has changed since.

### The offseason

A new season comes in without a new version of the program. The catalog can list it as
soon as the league announces its format. It isn't on the site until it *arrives*, which
is when its regular season has a record.

The current season is over once its regular season and its Playoffs are finished, and
no other match that ASA listed is left. From then on,
[`next_season`](src/sync/next_season.rs) asks ASA for the next regular season once a
day, or an hour after a failure. A failure doesn't fail the pass, because the site is no
worse off.

| ASA has | Outcome | What happens |
| --- | --- | --- |
| No matches | `none` | Nothing |
| A list that doesn't add up, such as part of a schedule | `incomplete` | It is kept as `<season>/regular-season.rejected.json`, and the log says why |
| The same, for three days | `stuck`, once, then `incomplete` | Honeycomb sends an email, because a person has to look |
| The whole schedule | `added`, once | The season arrives, and Honeycomb sends an email |

The same pass then builds the site with the new season. The home page turns to it, and
the season before is presented as a past one: its Playoffs are taken to have all their
matches, and its Challenge Cup is left out if ASA never listed one. Nothing in the
catalog has to change for that.

**What counts as the whole schedule** depends on whether the catalog lists the season:

- **Listed:** the list fits the size there, as for any other stage.
- **Not listed:** the season is worked out from the one before. Every team has to host
  every other exactly once, and there have to be more teams than playoff places. That
  was so in each season from 2022 to 2026, and in none before. The number of teams comes from
  the list. The places, the Playoffs, and the Challenge Cup are taken from the season
  before, so they are wrong if the league changed them.

So each offseason:

1. When the league announces the format, add the season to the top of
   [`catalog`](src/catalog.rs), with its sources in the
   [competitions guide](../docs/competitions-guide.md#the-catalog). Give its Playoffs
   `Size::Filling`, and the season before's `Size::Matches`; a test checks this. Deploy
   whenever you like: the season stays off the site until it arrives.
2. When the email says that a season was added, check its format against the league's rules.
   If the catalog doesn't list it yet, add it. What the catalog says replaces what was
   worked out.
3. Look in the log of that pass for `build: check these time zones`. It names each new
   stadium whose zone the site worked out from
   [a state with two, or from the home team](../docs/explore-guide.md#venue-local-dates), or
   couldn't work out. Check where it is, and add it to
   [the list](src/venues.rs). The line repeats in each pass until then.
4. If the email says that the schedule doesn't add up, read why in the log. If the
   catalog has the wrong size, fix it and deploy. If ASA's list is wrong, there is nothing to
   do but wait: it is still asked once a day.

`mise run dev-load-records` does the same with the development records.

### The built site

It is a folder of files named by their contents, and two lists of
which address has which: `built.json` and `published.json`. What to publish is the
difference between them, apart from [old files](#publishing) that stay for a day.
Cloudflare's header and redirect rules are on the lists too, as `/_headers` and
`/_redirects`.

Scripts, styles and images come from [`static`](static). Templates and those files are compiled in, so a change to one needs a rebuild.

### Which pages are drawn again

Every pass reads all the records and works out the facts each page needs, such as a
season's teams, scores, and xG. `drawn.json` has a fingerprint of the facts each page
was last drawn from, and the name of the file that came out. If the fingerprint is
the same, the page keeps that file. A new version of the program draws every page, but not
every [link preview](#link-previews).

A page is a [`Page`](src/build/page.rs): its facts, and a function that draws it from
those alone. So a fact that's left out doesn't compile, rather than leaving the page
out of date. A fact the page doesn't use draws it again for nothing.

[`tests/rebuild.rs`](tests/rebuild.rs) changes records one at a time. After each, it
checks which pages were drawn, and that the site is the same as if all of them had
been. Its tests are by area, in [`tests/rebuild/`](tests/rebuild). Add each new page to
them.

### The sitemap

[`sitemap.xml`](src/build/sitemap.rs) lists the pages that search engines should
find. A stage is there once it has a match, and a regular season's
[team pages](../docs/standings-and-schedule-guide.md#team-pages) with it. Explore's
[list](src/build/explore/listed.rs) leaves out some pages that exist: a team's Match
by match in a season it didn't play in, Head to head for two teams that haven't met,
and the newest season under its own address.

A past season's pages have the date of its last match. The current season's have the
time that a match in the stage last changed (`changed` in its record), and the
home page's and Explore's have the latest of all. Model evaluation changes only with the program, so it has no
date.

### Brackets

[`catalog`](src/catalog.rs) has the slots of each bracket, and where each slot's teams
come from: a seed, or the winner of an earlier slot. [`bracket`](src/build/bracket.rs)
finds each match's slot. The order of kickoff tells its round. Then it needs the
winners of the slots before it, and where two slots would do, the seeds choose.

Seeds are places in the regular season, worked out from its record. The Playoffs get
them only once that table is final, and a team that the rules can't separate from
another has none. A match that fits no slot, or has no winner, leaves a gap and a
warning on the page, rather than stopping the build. [`bracket_page`](src/build/bracket_page.rs)
draws it.

Until the table is final, the current Playoffs' address has a page that says only
that there are no matches yet, which nothing links. Their bracket is drawn as soon as
it is final, before ASA lists a match. Then the seeds decide the bracket: they fill the slots that have no
match yet, and a match goes only in the slot that its teams were sent to, so a round
that ASA has listed part of can't land in the wrong slots. Each slot whose teams are
known and whose match is left to play shows its odds, which the match list shows too.
The final is played at a neutral stadium unless one finalist uses it most at home.

While the seeds decide the bracket, a match that doesn't fit it, or has no winner,
makes the page list the matches below it, as the match list does. If ASA's last
answer about the current Playoffs' matches as a whole couldn't be used
(`matches_failed` in `checks.json`), the bracket says it may be out of date, and so
does the match list until it has a match.

### Match pages

A match in the regular season or the Playoffs has a page that compares its two teams
([`match_page`](src/build/match_page.rs)). In the regular season, it ranks them among
the teams with a result before kickoff, so a later result changes no ranks, and
says which team comes in short of rest or with a third match in nine days. In the
Playoffs, it ranks them over the whole regular season, and names the round. The
final also says whether it is at one finalist's stadium, by the same rule as the
odds. Its link to Explore's Head to head shows once both teams have a regular-season
result. It links to the matches before and after it that each team has in the stage, so a
new match can change its neighbors' pages. A finished match with shots also has a timeline
([`timeline`](src/build/timeline.rs)). If it was a season high or low for either team, it says
so ([`highs_lows`](src/build/highs_lows.rs)), against all their others, so a later
result can change it.

A match near the top of one of Explore's Matches lists says so
([`records`](src/build/explore/matches.rs)), so a result can change the pages of the matches
it moves, in any season.

In the current season, each match page also shows the default model's outlook,
predicted goals, and factor breakdown ("How the model gets there"). A regular-season
match fits the model to earlier results (or all results if upcoming) with the full
schedule's load; a playoff match fits it to the regular season without schedule load.
The current season's final includes three venue variants (neutral, home, and away) so
visitors can switch assumptions in the browser.

### Link previews

A link to a match or team page, shared somewhere that shows previews, has an image of its
own ([`share`](src/build/share.rs)). Every other page has `share.png`.

- **A match** shows the score, the date, the xG, and any extra time or penalties. Before it
  is played, it shows only the teams and the date. The chances are left out on purpose:
  every result changes them, and so would draw and upload the image of each match that is
  left.
- **A team** shows its place, points, and chances to make the playoffs, finish first, and
  win the championship, which are the ones on its page. Once the season is over, it shows
  the place, points, record, and what the team earned. A place that the rules can't settle
  is left out.

An image is at its page's address below `/share`, with a fingerprint, such as
`/share/seasons/2026/teams/bay-fc.0123456789ab.png`. The fingerprint covers what the image
says, the code and fonts that draw it, and for chances, the engine. So a site that keeps
images by address gets the new one, the page knows the address before the image is drawn, and
a new version of the program draws only the images whose address is new. A change to
[`share.rs`](src/build/share.rs), the files in its folder,
[`team_chances.rs`](src/build/team_chances.rs), the fonts, or the wordmark draws and uploads
all of them, about 1,600 and 30 MB. The tests are in a file of their own, which doesn't count.

There are far too many for a header rule each, so one rule for `/share/*` lets other sites
show them. It doesn't have them cached for longer, because it applies to missing files too.
A replaced image stays for a day, [as scripts do](#publishing). The site has about 3,900
files with the images, of the 20,000 that Cloudflare's free plan allows; the most that a day
can add is another set of images, after a change to how they are drawn.

[`canvas`](src/build/share/canvas.rs) fills outlines in five colors, and writes a PNG with a
palette, at about 19 KB. The letters are two weights of Saira, kept as outlines and kerned
pairs in [`fonts`](fonts), which [`brand_mark.py`](../scripts/brand_mark.py) makes. They
cover English and Western European names. A letter that they lack comes out as a box, and a
test checks every team's name.

### Late results

A page of a stage with matches left has a hidden notice that results may be delayed. A
page can't know the time it's read at, so `/last-fetched.json`, which every pass
writes, lists each stage's unplayed kickoffs under `unfinished`, and `last-fetched.js`
shows the notice if one of them was between 2.5 and 72 hours ago.

### Forecasts

The [engine](../engine/src/forecast_models.rs) has the models, which work out the
goals each side of a match is expected to score. [`forecasts`](src/build/forecasts.rs)
gives them a season from the records, and works out the seed for each simulation. The
seed is a hash of what the simulation is given: the scores so far, the goals expected in
each match left, and each team's chance to advance against each other one. So the
chances change only when one of those does. The match list of a season in progress shows the
default model's chance of each result in its upcoming matches, which need no
simulation. The current Playoffs show the same model's chances too, fitted to the
regular season, with each team's chance to go on after a draw.

The forecast of a regular season that isn't over ([`forecast_lab`](src/build/forecast_lab.rs)) is a
page for each model, and `/forecast/data/2026-regular-season.json`, which has what each model expects
of every match left, its seed, the bracket, and the places each team has settled.
The engine's `forecast_lab` plays 50,000 seasons for each page and draws its
contents, and the browser does the same from that file when a visitor assumes
results or compares models. The default model's page is at `/forecast`, and its own
model's address leads there.

The current Playoffs' forecast ([`playoffs_lab`](src/build/playoffs_lab.rs)) takes over
the same addresses from the moment the regular season's table is final until they are
over. Its data file, `/forecast/data/2026-playoffs.json`, has the bracket, the seeds, the
matches so far, and each model's chances to advance in a match between any two teams.
The engine's `playoffs_forecast` plays the rest of the bracket 50,000 times for each
page, and again for each winner of each match left before the final. Each model's seed
also hashes how far the Playoffs are: the seeds, and the match and winner in each slot,
so a new result changes every chance.
While the matches don't fit the bracket, or ASA's last answer about them couldn't be
used, the odds are withheld, and the page says why.

A regular season's [race](../docs/forecast-lab-guide.md#the-race) works
out the same chances after each matchday, for past seasons too. A result draws only its own
season's page again, and those of the two seasons after it. A new version of the program
plays out all of them, about 230 forecasts, which takes a few seconds.

Between seasons, `/forecast` is [an early look](../docs/forecast-lab-guide.md#between-seasons)
at the next one ([`early_forecast`](src/build/early_forecast.rs)): one more forecast, of a
stand-in schedule.

### Explore's pages

[`explore/page.rs`](src/build/explore/page.rs) plans Explore's pages. Compare teams has
one for each season, and each League trends and Records view has one. The four Team profile views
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
it changes. Tests in `tests/rebuild/` list what each kind of change draws.

A page has its text and tables both with penalties and without them, and `site.css`
shows one or the other. [`text`](src/build/explore/text.rs) puts "non-penalty" into
a label, by the same rules as `explore.js`.

### Explore's data

Explore's charts read their data from JSON files at `/explore/data/`.
[`explore`](src/build/explore.rs) builds them from every regular season.
`common.json` has each team's seasons on both bases, the thresholds for the
Shield and the Playoffs, the league's parity, the views, and each team's name and
address. `matches.json` has every match, for Match by match, Matches, and Head to
head, and a page loads it only for those views.
[`payload`](src/build/explore/payload.rs) writes the JSON, with
each number that has a fraction rounded to 6 places, and `<`, `>` and `&` escaped.
Head to head dates each match in its stadium's time zone, from
[`venues`](src/venues.rs).

`all.json` and `non-penalty.json` have the rest, on one basis each: the league's
goals and xG a match and its home advantage in each season, every team's values and
ranks, the best and worst of each season, and what Match by match compares a team
with, such as the average playoff team. A team's matches are places in
`matches.json`'s list, so each match is stored once. While a season is underway, its
playoff teams and Shield favorite are the ones the default model projects, from the
same simulation as the forecast's page ([`baseline`](src/build/baseline.rs)).

`views.json` has every view's panel, as HTML, which `explore.js` adds to a page when
someone picks another view.

Each of these files is `versioned`: it is served at its address with the start of its
fingerprint added, such as `common.0123456789ab.json`, and cached for a year.
Each one gets its own header rule, which counts toward Cloudflare's limit of
100. Every page finds them through `current.json`, which browsers check each time. It
names what the other files became, so it is made once they are drawn.

Where a regular season's finishing order is tied at a threshold's place, that threshold
only says the order is ambiguous. No season has such a tie.

### Clinching

[`clinching`](src/build/clinching.rs) asks the
[engine](../engine/src/clinching.rs) which outcomes each team of a regular season has
clinched, and what the next matchday can settle, including which teams it can knock
out of the playoffs. The build works the answers out again each time, which
takes well under a second.
The standings use them for their badges and elimination marks, and the clinching
page shows them.

The [clinching page](src/build/clinching_page.rs) lists, in table order, each team
that has clinched something or that the next matchday can settle something for.
[`clinching_scenarios`](src/build/clinching_scenarios.rs) groups a team's scenarios
by its own results, and makes them as few and as short as it can.
[`clinching_words`](src/build/clinching_words.rs) then says what each result needs
from the other matches, as one list where it can ("all of", "any of", "at least 2
of"). Before any team has clinched or can, the page lists what each one clinches by
winning its own matches. Without matchday answers, it says that they are
pending. On decision day, when the next matchday is the rest of the season, the season
engine draws each contender's answers instead: [`clinching_data`](src/build/clinching_data.rs) gives the engine's
[`clinching_team`](../engine/src/clinching_team.rs) the season, and the engine words what each result clinches and what
ends the team's season. The engine considers no score beyond the most lopsided
result, and the most goals by one team, of the finished regular seasons before (with
their awarded matches) and this one so far.

From the time the matches left are few enough to answer for the rest of the season,
each contender has a page of its own
([`clinching_team_page`](src/build/clinching_team_page.rs)), which the season engine
draws from the same data, published as `clinching/data/team.json`, with the default
model's forecast: its seed, and the goals expected in each match left. The engine runs
that forecast once for all of the pages. When a visitor
assumes results, the browser runs the engine (`engine.wasm`) on `team.json` and draws
the page again.

Before then, from the first time a matchday can settle something, each contender's
page is an outlook ([`clinching_outlook`](src/build/clinching_outlook.rs)): a line for each outcome, saying that the team has
clinched it or can't get it, or how many wins clinch it without help, with the chance
of it. The chances are the forecast's: the default model plays the rest of the
season and the Playoffs' bracket with nothing assumed, so they differ from the full
pages' forecast, which leaves the bracket out. The build runs that once for all of
the pages.

The answers rest on points alone while matches are left. Until the season has every
match the catalog says it will, and none is abandoned, each one is unresolved, and an
abandoned match leaves no matchday answers at all.

## Commands

Development data goes in `data/static-site`, which Git ignores. The site serves the
season engine and built frontend assets that browsers run, so it can't be compiled before
`mise run build-engine` and `mise run build-assets`; the tasks below run both first.

```sh
mise run dev-load-records --until-loaded   # load every stage from ASA, and build
mise run dev-load-records       # load only what's due, and build
pitchfork start preview         # serve the site, and print its address
mise run evaluate-models        # test the forecast models against past seasons
mise run test-publisher         # no network: stand-ins for ASA and Cloudflare
mise run test-e2e               # its browser tests
```

Neither `dev-load-records` publishes anything. Loading every stage, its shots, and its passes
takes about 210 requests and a few minutes. It stops early, and fails, if ASA doesn't answer or the stages
left have to wait an hour.

In a linked worktree, the preview copies the primary checkout's records the first time,
and never asks ASA for anything. To refresh the copy, stop it and delete
`data/static-site/records`.

### The preview's syncs

In the primary checkout, the preview asks ASA for what is due when it starts, and then
every hour while it runs ([`syncing`](src/preview/syncing.rs)). It uses the same sync as
a pass, so new sync code meets the real ASA before it is deployed. It publishes nothing.

- The site answers first, and the sync runs beside it. If the sync fails, or a load by
  hand has the records, the site stays as it was, the log says why, and the next try is
  an hour later.
- Pitchfork starts the preview again after each edit, so a start less than an hour after
  the last sync waits for the rest of that hour. A sync that failed counts. To sync at
  the next start anyway, delete `data/static-site/records/preview-synced.json`.
- The site is built again only if the records aren't the ones it has, including any
  loaded by hand since.
- `mise run dev-load-records` fails with "another pass is running" while a sync is under
  way. Run it again.

`pitchfork logs preview` shows each sync, on lines that start with `sync:`. Out of
season, most say that nothing is due.

Syncing is off unless `nwsl-publisher preview` gets `--sync`, which only the `preview`
daemon in [`pitchfork.toml`](../pitchfork.toml) passes.
[`scripts/dev-preview`](../scripts/dev-preview) drops it in a linked worktree, and a
snapshot refuses it.

### Snapshots of the season

A snapshot serves the site with the current season taken back to an earlier point, for
pages that today's records don't have:

```sh
pitchfork start snapshot.md25.preview
```

| Snapshot | Results through | Shows, in 2026 |
| --- | --- | --- |
| `md18` | Matchday 18 | No team can clinch or be eliminated yet |
| `md22` | Matchday 22 | Some clinches and eliminations, with five matchdays left |
| `md25` | Matchday 25 | Two matchdays left |
| `md26` | Matchday 26 | Decision day |
| `playoffs` | The regular season | The seeded bracket, and the Playoffs' forecast |

Each has an address of its own, and can run beside the others and the usual preview. To
add another matchday, name it in [`pitchfork.toml`](../pitchfork.toml). The Playoffs' matchdays follow the regular season's, so
after 2026's 27, `md28` has the quarterfinals' results.

A snapshot is worked out from this checkout's records each time it starts
([`snapshot`](src/build/snapshot.rs)), and nothing is saved. It leaves out results, xG,
shots, and passes from after its last kickoff, and playoff matches whose teams weren't known yet. The
schedule is today's, not the one ASA had then, and past seasons are whole. Only the
current season can be taken back, and only to a point it has passed.

[`tests/replay.rs`](tests/replay.rs) replays the 2026 season, in about 15
seconds, with ASA failing, leaving matches out, moving them, and correcting them
late. At ten dates, from the published schedule to the end of the Playoffs, it also
builds the site. Each build has to match one made from nothing, every link in it has to work, and
the pages have to say what fits the date.

The publisher waits for each file it writes to reach the disk, so that losing power
can't leave half of one. The tests turn that off
(`skip_waiting` in [`disk.rs`](src/disk.rs)), because it took most of their time.

The tests in [`tests`](tests) are one program, so that the slow ones run beside each
other. List a new file in [`main.rs`](tests/main.rs), or it won't run. To run one file's:

```sh
cargo test --package nwsl-publisher --test integration rebuild::
```

The browser tests are in [`e2e`](../e2e). To run some of them by hand:

```sh
mise run test-e2e season-marks   # by file name
```

[`static-site.spec.ts`](../e2e/tests/static-site.spec.ts) covers what serving files brings,
such as redirects and the page for unknown addresses.

[`examples/preview_tests`](examples/preview_tests) serves the site that they open, without the images for [link previews](#link-previews),
which took half the time of a build. Its
[`scenarios.rs`](examples/preview_tests/scenarios.rs) makes up the matches of each
named scenario, such as `season-trend`, and saves them as records. The regular seasons
of `half-season`, `late-season`, and `playoffs-waiting`, and of the scenarios like them,
are dated from today, or from a time given after the folder. The site is built once, so
a test of what a result changes opens a second site, such as `late-season-won`. To see
how the tests do on another day, such as after New Year, set it for the site and the
browser together:

```sh
NWSL_E2E_TODAY=2027-01-15T12:00:00Z mise run test-e2e
```

To look at a scenario, name it and an empty folder:

```sh
cargo run --package nwsl-publisher --example preview_tests -- season-trend "$(mktemp -d)"
```

## Evaluating the models

`nwsl-publisher evaluate` tests the forecast models against past regular seasons. For
each day of a season, each model gets only what was known before it, then
is scored on that day's matches and on the final table. A day starts at 10:00 UTC, early
morning in North America, so an evening's matches share one.

```sh
mise run evaluate-models   # under a minute, after a minute to build it the first time
```

**Every season counts, and the same.** A model has settings, such as how many matches a
team's start to the season counts for. To score a season, it gets the settings that did best
at final points (points CRPS) in all the other seasons. So no season helps to choose what it
is scored with, and when a model was made doesn't matter.
[`choices`](../engine/src/forecast_models.rs) lists the settings to choose from.

**A model replaces the default** if, on average over the seasons:

1. it is better at final points, by more than 1.5 times the standard error of the difference, and
2. it is worse at none of match log loss, playoff Brier, Shield Brier, and position RPS by
   more than its standard error.

The standard error comes from how much the difference varies from season to season. If
several models pass, the best at final points is recommended.
[`report`](src/evaluate/report.rs) has the rule in code. The owner decides whether to switch.

- **It is a low bar.** A model that is no better would still clear the first part about one
  time in twelve. That suits a choice that is easy to undo. But trying many ideas gives luck
  many chances, so say how many were tried, and look for a gain in most seasons too.
- **It can't undo how an idea was found.** Someone who has seen these seasons picked which
  models and settings to try. A new season is the only clean test of that, so run this again
  after each one: add it to `Protocol`'s seasons.
- **The Model evaluation page shows something else:** the models with the site's settings, so
  that it is about the forecasts visitors see. Some of these seasons helped to choose those
  settings, so the rule doesn't use those scores. The seasons count the same there too.
- **80% ranges of points** aren't part of the rule. The report says how often they were
  right with the site's settings, by part of the season.
- Tables are scored over 5,000 simulated seasons. All models draw the same random numbers.
- Kickoffs are the ones ASA has now, so a match that was moved counts as if its last date
  had always been known.

Until December 2026, models were designed on four seasons and judged on six others, and had
to win five of those six. That threw away most of what the seasons could say, and turned down
models that were better on average.

This writes `report.json` and `report.md` to `work/evaluate-models`, which Git ignores,
and never to the published evidence in `docs`. To replace that, which needs the
owner's approval, copy the two files over `docs/model-evaluation-v2.json` and
`docs/model-evaluation-v2.md`. The Model evaluation page has the JSON compiled in, so
it changes with the next build of the program.

The records hold everything it needs: each match's kickoff, status, score, and
xG, how much of the xG and goals were penalties, and the teams' names, which order teams that
the rules can't separate.

It refuses to write anything unless every season passes its audit and has xG for at least 95%
of its matches. `--allow-incomplete` writes a report marked incomplete, for looking into a
problem.

To work on a new model, add it to `Model`, with its `settings` and `choices`, and to
`Model::CANDIDATES`, which is empty otherwise. Leave it out of `Model::ALL`, which is what
the forecast shows, until it is chosen. Then compare it with the default alone:

```sh
mise run evaluate-models --models new-model-v1 --allow-incomplete --iterations 1000
```

`--no-tuning` gives each model only the settings that it has on the site.

## Reporting to Honeycomb

With `--honeycomb <file>`, a file with a `HONEYCOMB_API_KEY=` line,
`nwsl-publisher run` tells Honeycomb about each pass, as
[one trace](src/telemetry.rs) in the dataset `nwsl-publisher`:

| Span | Has |
| --- | --- |
| `publisher.pass` | The whole pass. It failed if any part did, as the exit code says |
| `publisher.next_season` | Asking for [the next season](#the-offseason): how many matches ASA had, and what came of it |
| `publisher.check` | One request to ASA: the stage, how many matches it asked about, and how many changed |
| `publisher.build` | How many pages were drawn, and which files changed |
| `publisher.publish` | How many files were uploaded, and the version that is live. There is none when nothing changed |

A failed span has the whole error as its `status_message`. A failed
`publisher.next_season` doesn't fail the pass. The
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
mise run prod-deploy         # set it up, or put in a new version
mise run prod-keys           # replace its keys with the ones in publisher-job.env
mise run prod-status         # when it last ran, and the end of its log
mise run prod-pause          # stop making passes, even after a restart
mise run prod-resume         # start again, and publish the site as it is now
mise run prod-remove --yes   # take it all off the Mac
```

[`scripts/publisher-job`](../scripts/publisher-job) does the work: it builds as
you, then asks for your password. Deploying, which plain `mise deploy` does too, is the
release: the program is built from the commit that is checked out, and a pass starts at
once, draws every page again, and publishes what changed. If a pass is running, deploying
stops it, and the new one does the rest. The task waits for that pass, prints what it
logged, and fails if the pass did. While the job is paused, deploying doesn't start it.

To go back to an older version of the program, check out its commit and deploy that.
It ignores anything in the records that it doesn't know.

To put back an older version of the site at once:

1. `mise run prod-pause`. Otherwise the next change would replace it. After an
   hour, Honeycomb's alert for no good pass goes off, which is expected.
2. In Cloudflare's dashboard, open the Worker's **Deployments** and roll back to the
   version you want. The log names each version. Only the last 100 are offered.
3. Fix the cause and deploy the fix.
4. `mise run prod-resume`. The first pass publishes even if nothing changed.

The job has an account of its own, `_nwsl-publisher`, which can't log in:

| Where | What | Who |
| --- | --- | --- |
| `/Library/Application Support/nwsl-publisher/nwsl-publisher` | The program | Only root can change it |
| `/Library/Application Support/nwsl-publisher/keys` | The keys | Only root can change it, and only the job can read it |
| `/Library/Application Support/nwsl-publisher/data` | The records, and the site as built and published | Only the job |
| `/Library/Logs/nwsl-publisher/publisher.log` | What each pass printed. macOS starts a new one at 1 MB and keeps five | Anyone can read it |

The first install copies `data/static-site`, so the job knows what is already
published and doesn't ask ASA for every season again.

In the log, each pass starts with a `pass:` line that has its time, and ends with
`result: ok` or `result: failed: …`. A pass without one is still running, or stopped
partway. A [dashboard](https://github.com/jrduncans/dashboard) on the Mac reads these
lines, and the `next season:` ones, so change it along with them.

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

A new version takes a few seconds to reach all of Cloudflare, which it calls
[version skew](https://developers.cloudflare.com/workers/versions-and-deployments/version-skew/),
and people keep pages open for longer. [`release`](src/publish/release.rs) keeps both
from asking for a file that isn't there:

- **New scripts and styles go first.** If the new pages need one that isn't live, the
  pass publishes the site as it was with those files added, waits 30 seconds, and then
  publishes the new pages. If it stops in between, the next pass does the rest.
- **Old files stay for 24 hours.** `retired.json` says when the site stopped having
  each script, style, image, or data file. Every publish includes them, without header
  rules, because those are limited. The first pass after their day publishes without
  them. A file that the site has again comes off the list.

New data files don't go first, because they change with every result. Instead,
`explore-start.js` tries again if one is missing: it waits two seconds, reads
`current.json` again, and loads the set again, twice at most. A page that needs
`matches.json` later, and can't load it, reloads itself, because a newer list wouldn't
match the data it has.

If a release changes the format of one of these files so that the last `explore.js`
can't read it, give the file a new name. A page that still has the old script then
finds its file missing and says that the charts could not load, instead of failing
without a word.

The forecast's data files and `team.json` have fixed names instead. The forecast's say
which stage they are for, so that a page left open when the Playoffs begin doesn't read
theirs. A page uses only one of them, so
there is no set to match, and the browser checks for a newer copy when it loads one. If
a release changes the format of one, give it a new name, so that pages already open
still get the old format for their 24 hours.

A finished season's clinching team pages redirect, but only one level down, so an open
page can still load `clinching/data/team.json`. `*` in our redirects means one name,
which is a placeholder in Cloudflare's rules (`:name`), because Cloudflare's own `*`
takes in every address below.

Files are uploaded through Cloudflare's API, not from a folder laid out like the site.
Some match addresses differ only in letter case, and a Mac's disk takes those for the
same file.

## Why it's built this way

**Files, not a server.** Every page has a fixed address and reads no query string
([ADR 0003](../docs/adr/0003-server-answers-only-fixed-paths.md)), so all of them can be
made ahead of time. Visitors then don't depend on the Mac: if it's off, the site stays
up and only its data ages. Nothing on the Mac answers the public, so it needs no VM or
tunnel to keep that apart.

**Finished pages, with data files for the interactive parts.** Finished pages load fast,
and work for search engines and link previews. Drawing everything in the browser would
lose that, and a page for every choice in Explore or the forecast would be too many
files.

**"What if" picks are worked out in the browser.** They cost us nothing there, so they
need no rate limit or bot check. A Worker on Cloudflare's Free plan gets 10 ms of CPU for
each request, far less than a forecast takes. In desktop Chrome, a forecast comparison
took about 0.1 seconds. It was never timed on a phone.

**Rust, for both.** The browser has to draw the same page that the build does. The
season engine is one copy of the rules and of those pages, compiled into this program
and into WebAssembly for the browser.

**A build reads no clock and no network.** The same records always build the same files,
so comparing files is enough to know what to publish. Whatever depends on the time, such
as the late results notice, is decided in the browser. The times of the last checks are
in `/last-fetched.json`, because in the pages they would change all of them on every
pass.

**A later pass picks up a failure.** What's due is worked out each time from when things
were last checked, and what to publish from the two lists. So after a failure, the same
thing is still due, or still unpublished. The next pass does it, or one an hour later
where [a check has to wait](#what-a-pass-asks-for).

**Plain files, not a database.** All the records come to under 1 MB, and one pass runs at
a time. Standings, clinching, and forecasts are quick enough to work out in each build,
so they aren't stored.

**On the Mac, not in the cloud.** It costs nothing, and an outage only makes new results
wait. Running it on Cloudflare would need a paid plan, and the records loaded and saved
around each pass. That's worth it only if it's cheap, because the gain is small.

**The keys are in a file, not a keychain.** The job runs with nobody logged in, so
whatever unlocked a keychain would have to be on the disk too.
