# How competitions, seasons and stages work

Most pages are about one season and stage, the pair ASA filters by. The
[catalog](../publisher/src/catalog.rs) lists the stages the site has, and the facts
about each that ASA's data can't tell us. The [records](../publisher/src/records.rs)
have what ASA said. Neither invents facts the other lacks.

## The catalog

A catalog `Stage` has a season, a kind (`RegularSeason`, `Playoffs`, `CupGroups`,
`CupKnockout`, or `CupFinal`), and a size: how many matches it has, which tells a
whole list from a short one. A regular season also has a `League`: what its places
earn, and the points the league took from teams. Everything else about a stage, such
as its address and its bracket, follows from those.

| Stage | Seasons | Main page |
| --- | --- | --- |
| Regular Season | 2016–2019, 2021–2027 | Standings |
| Playoffs | 2016–2019, 2021–2027 | Bracket |
| Challenge Cup Group Stage | 2020–2023 | Standings in 2020, and matches below the bracket after |
| Challenge Cup Knockout Round | 2020–2023 | Bracket |
| Challenge Cup Final | 2024–2027 | Bracket |

ASA has no 2020 regular season, so the 2020 Challenge Cup group stage is that
season's first stage. The current Playoffs are `Size::Filling`: their matches are
published as teams qualify, so a short list may be right.

The newest season in the catalog isn't on the site until ASA has its whole schedule. A
past season's Challenge Cup is left out if ASA never listed one. A season that ASA has and
the catalog doesn't is worked out from the season before
([the offseason](../publisher/README.md#the-offseason)).

### Verified regular-season inventories

Each regular season in the catalog has its team count, matches per team, and what its
places earn.

These are published schedule sizes, not totals inferred from ASA's matches.
Awarded matches count toward the official inventory.

| Seasons | Teams | Matches per team | Matches | Evidence |
| --- | --- | --- | --- | --- |
| 2016 | 10 | 20 | 100 | [Reign schedule](https://medium.com/@ReignFC/the-wait-is-over-2016-season-schedule-released-287b959eea39), [tenth club announcement](https://www.orlandocitysc.com/news/orlando-pride-set-sunday-s-debut-match-portland) |
| 2017 | 10 | 24 | 120 | [Spirit schedule](https://washingtonspirit.com/2017/03/01/nwsl-announces-washington-spirit-2017-regular-season-schedule/) |
| 2018 | 9 | 24 | 108 | [League format announcement](https://www.nwslsoccer.com/news/nwsl-announces-boston-breakers-to-cease-operations) |
| 2019 | 9 | 24 | 108 | [Reign schedule announcement](https://www.reignfc.com/news/2019/2/22/reign-fc-announce-schedule-for-2019-nwsl-season-sp35b) |
| 2021 | 10 | 24 | 120 | [League schedule](https://www.nwslsoccer.com/news/nwsl-announces-full-2021-regular-season-schedule), [awarded-match evidence](historical-outcomes-audit.md#2021-two-awarded-matches-missing-from-asa) |
| 2022 | 12 | 22 | 132 | [League schedule](https://www.nwslsoccer.com/news/nwsl-announces-full-2022-regular-season-schedule) |
| 2023 | 12 | 22 | 132 | [League schedule](https://www.nwslsoccer.com/news/nwsl-announces-full-2023-season-schedule) |
| 2024 | 14 | 26 | 182 | [League format](https://www.nwslsoccer.com/news/national-womens-soccer-league-announces-2024-schedule-footprint-competition-calendar) |
| 2025 | 14 | 26 | 182 | [League competition rules](https://images.nwslsoccer.com/image/private/t_q-good/prd/kqbdfpjgywmisiyhhtnp.pdf) |
| 2026 | 16 | 30 | 240 | [League competition rules](https://images.nwslsoccer.com/image/private/t_q-good/prd/tstudhfledlk7z8ygtzd.pdf) |
| 2027 | 16 | 30 | 240 | [League schedule](https://www.nwslsoccer.com/news/national-womens-soccer-league-announces-2027-season-schedule) |

### Verified regular-season rules

A `League` records how many places earn each season outcome. The last of them, the
playoff places, is where the standings draw their line. The tiebreak order isn't
there: the [standings](standings-and-schedule-guide.md#standings) choose it by season.

| Seasons | Shield | Playoff bye | Home playoff game | Playoffs | Evidence |
| --- | --- | --- | --- | --- | --- |
| 2016 | top 1 | — | top 2 (semifinal hosts) | top 4 | [League and Dash championship-site announcement](https://www.houstondynamofc.com/news/bbva-compass-stadium-host-2016-nwsl-championship) |
| 2017 | top 1 | — | top 2 | top 4 | [Championship-site announcement](https://www.nwslsoccer.com/news/orlando-city-stadium-to-host-2017-nwsl-championship) |
| 2018 | top 1 | — | top 2 | top 4 | [Championship-site announcement](https://www.nwslsoccer.com/news/providence-park-to-host-2018-nwsl-championship) |
| 2019 | top 1 | — | top 2 | top 4 | [Championship-site announcement](https://www.nwslsoccer.com/news/north-carolina-to-host-2019-nwsl-championship-on-october-27) |
| 2021 | top 1 | top 2 | top 4 (seeds 3–4 host quarterfinals) | top 6 | [League schedule](https://www.nwslsoccer.com/news/nwsl-announces-full-2021-regular-season-schedule), [playoff schedule](https://www.nwslsoccer.com/news/nwsl-announces-2021-playoff-schedule) |
| 2022 | top 1 | top 2 | top 4 | top 6 | [League schedule](https://www.nwslsoccer.com/news/nwsl-announces-full-2022-regular-season-schedule), [playoff schedule](https://www.nwslsoccer.com/news/national-womens-soccer-league-announces-schedule-for-2022-nwsl-playoffs-presented-by-budweiser) |
| 2023 | top 1 | top 2 | top 4 | top 6 | [League schedule](https://www.nwslsoccer.com/news/nwsl-announces-full-2023-season-schedule), [playoff schedule](https://www.nwslsoccer.com/news/national-womens-soccer-league-announces-schedule-for-2023-nwsl-playoffs-presented-by-bud-light) |
| 2024 | top 1 | — | top 4 (quarterfinal hosts) | top 8 | [League competition rules](https://images.nwslsoccer.com/image/private/t_q-good/prd/b5oyowmb2pda4fbg4sxc.pdf) |
| 2025 | top 1 | — | top 4 | top 8 | [League competition rules](https://images.nwslsoccer.com/image/private/t_q-good/prd/kqbdfpjgywmisiyhhtnp.pdf) |
| 2026 | top 1 | — | top 4 | top 8 | [League competition rules](https://images.nwslsoccer.com/image/private/t_q-good/prd/tstudhfledlk7z8ygtzd.pdf) |
| 2027 | top 1 | — | top 4 (as in 2026) | top 8 | [League schedule](https://www.nwslsoccer.com/news/national-womens-soccer-league-announces-2027-season-schedule) (seven postseason matches), [Louisville's schedule](https://www.racingloufc.com/news/2026/12/15/racing-louisville-fc-2027-nwsl-regular-season-schedule-unveiled/) (top eight qualify) |

The 2027 Playoffs are taken to have the same rules as 2026's: the higher seed hosts
quarterfinals and semifinals, and nobody has a bye. The league's 2027 schedule fits that,
with eight teams and seven matches. If the league announces something different, correct
the catalog.

The 2016–2019 and 2021–2023 Championships were played at predetermined sites, so
they never count toward the home playoff game.

A stage's records are accepted only if the number of teams, matches, and matches per
team agree with the catalog ([what the publisher
believes](../publisher/README.md#what-it-believes)), so a page never has to wonder
whether a season is whole. Awarded matches count toward the size, and aren't in the
records: for 2021, 118 played matches and two documented awards make the 120.
Scoring distributions and xG averages use the 118 played matches; official standings
and historical margins include awards.

### What a stage's pages depend on

A stage's kind and how far along it is decide its pages. Schedule difficulty belongs to a
regular season in progress, and clinching to one that isn't over. Past seasons have
neither (see [Decided stages](#decided-stages)). The [race](forecast-lab-guide.md#the-race)
belongs to every regular season. The [forecast](forecast-lab-guide.md) isn't a stage's: it
has one address, and is always about the current season.

Where a fact is not verified, the page omits it rather than guessing. The one exception
is a season that the catalog doesn't list yet: its places, Playoffs, and Challenge
Cup are taken to be those of the season before, until someone checks them. A season or a
stage that the catalog doesn't have, and any page a stage doesn't have, is "Page not
found".

## URLs and navigation

| Address | Page |
| --- | --- |
| `/seasons/{season}/regular-season` | Standings, with `/schedule-difficulty`, `/race`, and `/clinching` below it |
| `/seasons/{season}/matches` | The season's matches, its Playoffs before its regular season |
| `/seasons/{season}/playoffs` | The bracket |
| `/seasons/{season}/challenge-cup` | The Challenge Cup, from 2021 |
| `/seasons/2020/challenge-cup-group-stage`, `/seasons/2020/challenge-cup-knockout-round` | [2020](#the-challenge-cup)'s standings and bracket |
| `/forecast` | The forecast, with `/forecast/{model-id}` for the other models |

Regular Season and Playoffs matches also have pages, at
`/seasons/{season}/{stage}/matches/{id}` (see
[Match page](forecast-lab-guide.md#match-page)). Model evaluation belongs to no season: it
lives at `/model-evaluation`, linked from every page's footer and from the forecast.

`/` is the [home page](#home-page). `/seasons` redirects to the newest season's regular
season, or to its Playoffs once they have a bracket, which is as soon as the regular
season's table is final. `/seasons/2026` doesn't exist.

**Addresses that moved.** Until December 2026, each stage had its own match list
(`…/fixtures`), the race was `…/regular-season/forecast-history`, each stage of the
Challenge Cup had a page, and the forecast was at its stage's `…/forecast`. Those
addresses redirect for good (`301`), so that search engines list the new ones. Only
seasons through 2026 have them ([`redirects.rs`](../publisher/src/build/redirects.rs)).

### Home page

`/` ([`home.rs`](../publisher/src/build/home.rs)) shows the newest season as it stands,
with links to Explore and every past season. What it leads with changes over the year:

| When | It leads with |
| --- | --- |
| Before the first result | Each team's playoff and Shield chances, and the first matches |
| During the regular season | The table with those chances, the next matches, and the Shield race |
| During the Playoffs | The bracket, the championship odds, and the final table |
| After the Playoffs | The final table, how the title was won, and how the Shield was |

- The numbers are the other pages' own. The table's order is the standings' default: per
  match while the season is underway, and total once it's over. The championship odds are
  the forecast's, and the Shield race is the
  [race](forecast-lab-guide.md#the-race)'s, for the three teams
  closest to it.
- On a phone, the round being played comes first, as a list, and the rounds before it
  come after the championship odds.
- If Playoff results are missing or don't fit the bracket, the page says so and links the
  matches instead.
- It works without JavaScript, except that times are in UTC then.

### Menu

The header of every page has a season picker and the menu
([`menu.rs`](../publisher/src/build/menu.rs)):

- **The season's pages**: Standings, Race, Matches, and Clinching or Playoffs. Playoffs
  takes the place of Clinching once the regular season's table is final, and so in every
  past season. 2020 has no Race.
- **The site's pages**: Forecast and Explore, which have no season. On them, and on pages
  that aren't in the menu, the season's pages are the newest season's.

A rule divides the two. On a phone, they are two rows.

Pages that share a heading are tabs below it: Table and Schedule difficulty, while a
regular season is in progress; and Season and Challenge Cup, for a season with both.

Changing the season keeps the page. Where the other season has no such page:

| From | To |
| --- | --- |
| Clinching or Playoffs | The one that the season has |
| Race | 2020's standings |
| Challenge Cup | The season's matches |
| Schedule difficulty, Forecast, or Explore | The season's standings |
| A team | The season's standings, if the team didn't play in it |

The page's own item has `aria-current="page"`. A page below one, such as a match's,
marks it with `aria-current="true"`. The picker's targets are links in the page. Without
JavaScript it can't navigate, so links to each season take its place.

### The Challenge Cup

From 2021, a season's Challenge Cup is a tab of its matches: the bracket or the final,
and below it, for 2021 to 2023, the group stage's matches.

In 2020 there was only the Challenge Cup, so it has the season's own pages. Its group
stage was one table of every team, which stands in for the standings
([`cup_standings.rs`](../publisher/src/build/cup_standings.rs)). Teams level on points,
goal difference, and goals were separated by cards, which the matches don't tell, so the
catalog has the one tie that came to that
([source](historical-outcomes-audit.md#2020-challenge-cup)).

The current Playoffs appear in the menu once ASA lists one of their matches
**or** the regular season's table is final. Other stages appear once they have a match.

## Before ASA has published a stage

A stage without matches has no page and nothing links it, apart from the current
Playoffs. Until the regular season's table is final, their address has a page that says
only that there are no matches yet. A Playoffs page whose bracket the seeds fill says
that ASA hasn't published the schedule, **or** this site hasn't picked it up. When
ASA's last answer about the Playoffs couldn't be used, the bracket, even a full one,
says that published details may be newer than the page.

## Competition status

How far along a stage is (`Phase` in
[`stage.rs`](../publisher/src/build/stage.rs)) decides how it is presented:

| Phase | Condition | Presentation |
| --- | --- | --- |
| `Unlisted` | Playoffs with a bracket from the seeds, before ASA lists a match | The bracket, with expected pairings |
| `Upcoming` | Nothing has been played | Every page is there, with every team and nothing filled in (see [Before the first match](#before-the-first-match)) |
| `Underway` | Some matches are over and some aren't | The full explorer |
| `Over` | Every match is over, and in the current Playoffs, the whole bracket has winners | A `final standings` table caption, totals by default, no remaining-schedule UI, matches without an Upcoming toggle |

`FullTime` and `Abandoned` both end a match, but a table with an abandoned match is
never final, because that match may be replayed. So such a season has no seeds.

Once the regular season's table is final, the forecast is of the Playoffs, and Playoffs
replaces Clinching in the menu.

### Before the first match

Between the schedule and the first result, the menu has the same items as during the
season. The standings list every team by name, without a place. The race has a chart for
each team, with its preseason chances and no lines. Clinching says what there is to
clinch. There is no schedule difficulty to compare yet, so that address redirects to the
standings (`307`).

## Decided stages

Schedule difficulty and clinching scenarios answer how a stage
will finish. Once it is decided they have nothing left to answer, so the
menu and sitemap drop them and every one of a regular season's URLs for them redirects
(`307`) to the stage page, which shows the result
([`redirects.rs`](../publisher/src/build/redirects.rs)). The
redirect is temporary because a corrected result can reopen a stage, and a
browser may remember a permanent one for good. The same applies to every cataloged season, including
ones before these tools existed, so a remembered or hand-written URL lands
somewhere useful.

- A stage is decided once its phase is `Over`.
- Clinching paths redirect whatever team they name; each lands on the same stage page.
- Seasons before 2026 never had a forecast page, but its old addresses in them, for the
  regular season and the Playoffs, redirect the same way.

## Knockout brackets

A knockout stage's page is its bracket. The season's matches list its matches in order.
The catalog holds each bracket: its slots, round by round, and where each slot's teams
come from, a seed or the winner of an earlier slot. NWSL playoffs have never reseeded. The
six-team 2021–2023 brackets give seeds 1 and 2 byes: seed 1 hosts the 4–5
winner in Semifinal 1 and seed 2 hosts the 3–6 winner in Semifinal 2, as every
semifinal from those seasons shows. A bye-seed slot takes one prior
winner rather than two.

[`bracket.rs`](../publisher/src/build/bracket.rs) puts each match in its slot, by the
order of kickoff, the winners of the slots before it, and the seeds, never by matchday
or home venue ([more](../publisher/README.md#brackets)). A winner exists only for unequal
regulation/extra-time scores or a valid paired shootout tally. Unknown slots are
`TBD`. A match that fits no slot is a warning on the page, which still shows the other
matches and links to the Matches page. Cards label each match and stack the two
teams, with aligned seeds, crests and full names. A light teal band, styled
like a table header, holds the match label above the kickoff (or Date TBD) and
the stat column headers; the Team header is announced but not shown. Cards
without stat columns keep the label and kickoff on one line. Team rows span the
card width, and the winner's row is bold. Upcoming outlooks put each
team's advance chance in its row under one Advance header (Champion in the final), above an always-visible
three-part 90-minute win / extra time / win bar. The ends name the teams by code;
the top row always corresponds to the left segment, regardless of seed or
published venue order. The Matches list keeps side-by-side Home vs Away teams,
with each advance chance beneath its team name and the same code-labeled bar
below. Home owns the left segment, and the Knockout match tag stays with the
usual match metadata. Completed bracket cards put Goals and xG in separate
right-aligned columns in each team row, emphasize the winner, and mute the loser.
The xG column is omitted when neither side has a value; a single missing side
reads `—`. Cards show a column header row only when there are Goals or Advance
columns, so unresolved placeholders have no lone Team heading. Penalty shootout tallies
sit beside each team's goals (`2 (5)` versus `2 (4)`), with accessible text naming
the penalty decision and both tallies. After extra time remains below the rows.
Final seeds annotate team identities in every bracket round and in upcoming and
completed Matches-list rows, including historical results, only when safe
regular-season completion and the official total rank resolve that team's seed.
Unavailable seeds are omitted. These annotations never reorder published sides
or change historical match placement. Unresolved entrants name their feeder
match (for example, Winner of Quarterfinal 1); known entrants in an unplayed
match keep that feeder as a caption, which completed matches drop.
Bracket cards after the first round list teams in bracket-path order: the
winner of the upper feeder match sits on top, whatever the published home/away
order, so connectors never cross. Scores, xG, shootout tallies and outlooks move
with their teams; the Matches list keeps Home vs Away.
At desktop widths, later matches center between their feeders and elbow
connectors join each feeder to its destination team row. Layout measures card
heights so wrapped names and match outlooks cannot overlap. Fixed paths follow
the catalog, whatever the kickoff order. A bye semifinal accepts its prior
winner against a team absent from earlier rounds, and its bye side reads
First-round bye while unplayed. At 390px rounds
stack in round order with feeder labels. Without JavaScript, desktop rounds
spread their cards over a shared height and omit connectors.

Round-jump buttons accompany the stacked phone bracket and any bracket that
overflows horizontally. On phones they jump to a round heading; on wider
screens they scroll the bracket to that round. A horizontal-scroll hint appears
only when content actually overflows. Full-width desktop brackets keep their
existing layout without extra controls. These navigation aids require JavaScript.

Once the regular season is safely complete, Playoffs can show opening-round
expectations before matches arrive. They combine the
catalog's seed pairs with official **total** standings.
Unavailable adjustments or undetermined tiebreaks leave affected seeds TBD;
an abandoned match or a missing score cannot
certify entrants. Cards show seeds, kickoff (or Date TBD), and match outlooks when both teams are known.
Expectations exist only on the page; placeholder matches supply no date or
participants. Once ASA has published every match, the publication note disappears.

With this seed context, partially published matches are matched by participants,
not by publication or kickoff order. Published sides and results take precedence
in matched slots; only source results supply winners and later advancement.
Games that disagree with resolved seed pairs or cannot be placed against known
advancement produce visible diagnostics and a chronological published-match
fallback on the playoff page, with a link to the Matches page.
A game naming a team without a resolved seed is not a disagreement: it fills the
one opening-round slot whose resolved sides it includes, provided its other
participant holds no resolved seed. If several slots could hold it, it stays
unplaced, the bracket is unresolved, and the published-match list shows it.
In past seasons the matches decide the bracket, and the seeds only choose between two
slots that would both do.

Group stages render chronological matches with date headings, never
`Matchday` headings. Only 2020's has a table.

### Forecast use of postseason state

The Playoffs' forecast reuses the bracket that the seeds decide. It can forecast
before ASA publishes a match. Completed results,
including confirmed shootout advancement, fix winners; only unresolved rounds
are sampled. Published home/away assignments inform quarterfinal and semifinal
venue effects. The designated-site final is neutral in the model unless it is
played at a finalist's usual stadium (see the
[forecast guide](forecast-lab-guide.md#playoff-assumptions)); that never
makes the final a hosting entitlement.
Published kickoffs are linked from the bracket; playoff recovery and load
adjustments are omitted and model fitting stays regular-season-only.

Unresolved playoff seeds, ambiguous results, missing advancement, or mismatched
source games withhold championship odds with a visible explanation. They do not
silently restart rounds. Final points, qualification, and recorded playoff
eliminations remain factual where provable. See
[the forecast guide](forecast-lab-guide.md#championship-forecasting-after-the-regular-season)
for the full evidence boundary and stale-scenario recovery.

## Derived historical outcomes

Explore's thresholds derive official points and finishing order from the regular
season's results. The catalog supplies only facts that ASA's matches can't establish:
`awarded` matches and `deductions`. An ordinary season needs neither. The [exception
audit](historical-outcomes-audit.md) explains each one. A tie that the rules leave
open at a cutoff withholds that outcome; no season has one.
