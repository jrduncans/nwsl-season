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
every due match in a stage into a single request.

The publisher calls four endpoints: `/nwsl/teams`, `/nwsl/games`, `/nwsl/games/xgoals`
and `/nwsl/teams/xgoals`. Player, goalkeeper, shot, match-flow, stadium, manager,
referee, xPass and goals-added resources exist but no page uses them, so it does not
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
the same rows as a season query. Penalty data exists from 2016. `/nwsl/games/shots`
sums to the player model and is not used.

| ASA field (home/away team row) | Kept as | Used by |
| --- | --- | --- |
| `xgoals_for` | `xg.penalty.xg` | npxG in Explore and the npxG model |
| `goals_for` | `xg.penalty.goals` | Non-penalty goals |

Both teams' rows are needed, or `penalty` is left out. The [rules for taking in an
answer](../publisher/README.md#what-it-believes) say when a split is refused.

## Derived data

Standings, schedule difficulty, forecasts, clinching, and Explore are worked out from
the records each time the site is built, and never kept as data. The [model
evaluation](model-evaluation-v1.md) is checked in, and [run
again](../publisher/README.md#evaluating-the-models) only on purpose.
