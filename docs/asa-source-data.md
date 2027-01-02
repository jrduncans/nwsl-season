# ASA source data

This is the catalog of [American Soccer Analysis](https://www.americansocceranalysis.com/)
data the site keeps, and what uses each field. For when the publisher asks for it,
and which answers it takes, see [the publisher
guide](../publisher/README.md#what-a-pass-asks-for). The bundled
[ASA OpenAPI definition](asa_openapi.json) is the upstream contract.

## License

ASA licenses its API data under
[CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/). The site
footer credits ASA, links the license, and says that figures calculated from
the data are shared under the same license; keep it on every page. Commit ASA
data, or data calculated from it, only under a path that
[`REUSE.toml`](../REUSE.toml) marks `CC-BY-SA-4.0`, and add new paths there.
The `reuse` commit hook checks that every file has a license, but it can't
tell ASA data from our own, so it won't catch ASA data under an MIT path.
Any future export must carry the same credit and license.

## Scope

ASA's NWSL season filters begin in 2016 and use these stages: `Regular Season`,
`Playoffs`, `NWSL Challenge Cup Group Stage`, `NWSL Challenge Cup Knockout
Round`, and `NWSL Challenge Cup Final`. `game_id` accepts comma-separated IDs on
`/nwsl/games` and `/nwsl/games/xgoals`, which is what lets targeted checks batch
every due match in a stage into a single request. `/nwsl/games/shots` accepts nothing
else.

The publisher calls seven endpoints: `/nwsl/teams`, `/nwsl/stadia`, `/nwsl/games`,
`/nwsl/games/xgoals`, `/nwsl/teams/xgoals`, `/nwsl/games/shots`, and `/nwsl/teams/xpass`. Player, goalkeeper, match-flow, manager,
referee, player xPass, and goals-added resources exist but no page uses them, so it does not
fetch them.

What it keeps is in the [records](../publisher/src/records.rs), one file for each
stage. The "Kept as" columns below name their fields. ASA's own rows aren't kept, except
in the last answer about a stage that couldn't be used.

## Teams (`/nwsl/teams`)

| ASA field | Kept as | Used by |
| --- | --- | --- |
| `team_id` | The key in `teams.json` | Every calculation |
| `team_name` | `name` | Display name |
| `team_short_name`, `team_abbreviation` | `short_name`, `code` | Shorter names |

Teams are global, not per season; a season's participants come from its matches.
The list is loaded when a match names a team it lacks.

## Stadiums (`/nwsl/stadia`)

| ASA field | Kept as | Used by |
| --- | --- | --- |
| `stadium_id` | The key in `stadiums.json` | Match dates in the venue's time zone |
| `stadium_name` | `name` | The log |
| `province` | `state` | The [time zone](explore-guide.md#venue-local-dates) of a stadium that the program doesn't list |

Only stadiums that the program doesn't list are kept, and the list is loaded only when a
match names one. In December 2026, ASA gave no state for 17 of its 49 stadiums. Its
coordinates aren't used: more stadiums lack them, and one has the wrong sign.

## Games (`/nwsl/games`)

| ASA field | Kept as | Used by |
| --- | --- | --- |
| `game_id` | `id` | Match identity |
| Requested `season_name` / `stage_name` | The record's file | Keeping stages apart (ASA's row has no stage, so the request supplies it) |
| `date_time_utc` | `kickoff` | Display, when to ask for a result, scenario slates, forecast and evaluation cutoffs |
| `status` | `status` | Completed/remaining split and every calculation boundary |
| `home_team_id`, `away_team_id` | `home`, `away` | Standings, matches, schedule strength, forecasts, clinching |
| `home_score`, `away_score` | `score` | Standings, tiebreaks, models |
| `matchday` | `matchday` | Regular-season grouping and scenario slates |
| `last_updated_utc` | `asa_updated` | Choosing between two versions of the same match |
| `stadium_id` | `stadium` | Match dates in the venue's time zone, and whether a final is at a finalist's stadium |
| `knockout_game`, `expanded_minutes` | `knockout`, `minutes` | Knockout matches and display |
| `extra_time`, `penalties`, `home_penalties`, `away_penalties` | `extra_time`, `penalties`, `shootout` | Bracket winners and shootout tallies |

Absent is kept distinct from false or zero for the extra-time and shootout
fields. A PreMatch row without scores whose home and away team IDs are blank or
identical is a placeholder for an undecided fixture and is not kept. Neither are
referee, manager and attendance.

## Game xG (`/nwsl/games/xgoals`)

| ASA field | Kept as | Used by |
| --- | --- | --- |
| `game_id`, `home_team_id`, `away_team_id` | Not kept | Checked against the match |
| `home_team_xgoals`, `away_team_xgoals` | `xg.all` | Standings xG, matches, match outlooks, xG forecasts, evaluation |
| `home_xpoints`, `away_xpoints` | `xg.points` | Expected-points standings |

Team-model xG is the forecasting input. The player-model xG and difference
fields in the response are not kept.

A completed match without xG has no `xg`, whether or not ASA has been asked for it.
xG has no source update timestamp and no finality
marker, so stable responses never prove a value is final. That is why
corrections are watched for a fixed window rather than until values stop
changing.

## Penalty-pattern team xG (`/nwsl/teams/xgoals`)

With `split_by_games=true&shot_pattern=Penalty` the endpoint returns one row
per team per game, restricted to penalty shots (zeros when none were taken;
`xpoints` and `points` are not filtered). Without `shot_pattern` its
`xgoals_for` equals the match-level team-model xG. It rejects `game_id` with HTTP
500, but `start_date`/`end_date` with `stage_name` (and no `season_name`) return
the same rows as a season query. Penalty data exists from 2016.

| ASA field (home/away team row) | Kept as | Used by |
| --- | --- | --- |
| `xgoals_for` | `xg.penalty.xg` | npxG in Explore |
| `goals_for` | `xg.penalty.goals` | Non-penalty goals |

Both teams' rows are needed, or `penalty` is left out. The [rules for taking in an
answer](../publisher/README.md#what-it-believes) say when a split is refused.

## Shots (`/nwsl/games/shots`)

One row per shot, for the matches in `game_id`. The publisher asks for the Regular Season
and the Playoffs, at most 40 matches at a time: such an answer is up to 0.8 MB, and a whole
season's is close to the 4 MiB that [`asa`](../publisher/src/asa.rs) reads. [Match
pages](forecast-lab-guide.md#match-page) count them, and draw the match's timeline from
them.

| ASA field | Kept as | What it is |
| --- | --- | --- |
| `game_id` | The key in the shots file | |
| `period_id` | `period` | 1 and 2 for the halves, 3 and 4 for those of extra time |
| `game_minute` | `minute` | Minutes gone on the match clock. The second half starts at 45, whatever the first half's stoppage time |
| `expanded_minute` | `expanded` | Minutes played, so each period follows the last one's stoppage time |
| `shot_order` | `order` | ASA's order of everything in the match, not only shots |
| `team_id` | `team` | The team that shot |
| `goal` | `goal` | |
| `pattern_of_play` | `penalty` | Whether it is `Penalty` |
| `shot_xg` | `xg` | |
| `shot_psxg` | `psxg` | How likely it was to go in, given where it was placed. 0 if it was off target, and for most blocked shots |
| `home_score`, `away_score` | `before` | The score before the shot |
| `shooter_player_name` | `scorer` | For goals only. Empty if ASA doesn't say, though it has for every goal so far |
| `assist_player_name` | `assist` | For goals only. ASA has `"0"` for none |

Each match also keeps the `score` and match `xg` that it had when ASA gave its shots, to
tell when to ask again. Not kept: locations, body part, player IDs, and who took a shot that
wasn't a goal. Adding one means loading every match's shots again, about 50 requests.

A goal without `scorer` was kept before December 2026, when we didn't take names. Its match
is asked about once more, and until then its page shows the goal without a name.

A team's shot xG doesn't add up to its match xG. The shots belong to ASA's player model,
and the match xG is often lower when a team has several shots close together. It is lower
by more than 0.02 for 142 of 2026's 480 team-matches, and never higher by more than
rounding.

**Own goals** aren't listed: `own_goal` is always 0. The score before each shot tells of
them. If it went up without a goal in the list, that was an own goal by the other team, though not by whom. The
time is known only to be between two shots, and if it came after the last shot, only the
final score tells of it. So the order of goals is certain, but never show an own goal's
minute as if it were known. [`goals`](../publisher/src/goals.rs) works this out. Of the
1,422 regular-season matches from 2016 to 2026, 126 had an own goal, 130 in all, and 10 of
those came after the last shot.

**Extra time** is like the halves. **Shootouts** aren't listed at all: the three in the
Playoffs since 2016 have no rows. If ASA ever lists the kicks as a fifth period, the
publisher leaves them out.

A match's shots are refused if they don't give its final score. So are those with more than
one own goal after the last shot, which would most likely be a list that stops too soon, or
with one for each team between the same two shots, whose order nobody could tell. Neither
has happened: all 1,470 matches through 2026 add up.

## Passes (`/nwsl/teams/xpass`)

With `split_by_games=true` the endpoint returns one row per team per game. The publisher
asks for the Regular Season by `stage_name`, `start_date`, and `end_date`, as for
penalties, so one answer has a whole season's, in about 0.3 MB. It asks three times, with
`pass_origin_third` as `Defensive`, `Middle`, and `Attacking`, each for the passes that started
in that third of the field, seen from the team that made them. It asks only about matches
that have xG. [Explore](explore-guide.md#share-of-passes) and [a match's
page](forecast-lab-guide.md#match-page) work out the rest from them.

| ASA field | Kept as | What it is |
| --- | --- | --- |
| `game_id` | The key in the passes file | |
| `team_id` | The key in `attempted` | |
| `attempted_passes_for` | `tried` in `thirds`, and `attempted` | The passes that the team tried, completed or not. `attempted` has the three thirds added up |
| `pass_completion_percentage_for` | `completed` in `thirds` | The fraction completed, from 0 to 1, in four decimal places. Times the passes tried, and rounded, it gives the count |
| `attempted_passes_against` | | The same for its opponent. Only checked against the opponent's row |

Each match also keeps the `xg` that it had when ASA gave its passes, to tell when to ask
again.

Not kept: how many of them an average team would have completed (xPass), and how far up
the field they went. The thirds add up to what ASA gives for the whole in all 1,422
regular-season matches from 2016 to 2026, so the whole isn't asked for.

Both teams' rows are needed, and each has to agree with the other, or a match has no
passes. All 1,422 regular-season matches from 2016 to 2026 do. ASA has no possession, as a
share of time or otherwise.

## Derived data

Standings, schedule difficulty, forecasts, clinching, and Explore are worked out from
the records each time the site is built, and never kept as data. The [model
evaluation](model-evaluation-v2.md) is checked in, and [run
again](../publisher/README.md#evaluating-the-models) only on purpose.
