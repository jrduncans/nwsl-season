# NWSL Season

The language of a site that tracks the current NWSL season and lets visitors
explore recorded results across the archive.

## The site

**Publisher**:
The Rust program, `nwsl-publisher`, that gets match data from ASA, builds the static
site, and publishes it to Cloudflare.
_Avoid_: site, static site program

**Static site**:
The pages and other files that the publisher makes.
_Avoid_: publisher

## Explore

**Explore view**:
One way of charting the archive in Explore, identified by its view key, such as
Match by match or Parity.
_Avoid_: tab, panel, page

**View group**:
One of the four families of Explore views, by scope: Compare teams (every team,
one season), Team profile (one team), League trends (the league across
seasons), and Records (every team-season or match, ranked).
_Avoid_: section, category

**Display**:
One of the alternative presentations within Compare teams, such as Outlier plot
or Table, which show the same population.
_Avoid_: sub-view, mode

**Scoring basis**:
Whether goal and xG figures include penalties or exclude them (non-penalty).
Official points and ASA xPoints always include penalties.
_Avoid_: penalty mode

**Points-only selection**:
An Explore selection whose plotted values and eligibility rules are all official
points or xPoints, so the scoring basis cannot change anything shown.

## Competitions

**Season**:
A year, holding every competition played in it.

**Competition type**:
A recurring kind of competition: Regular Season, Playoffs or Challenge Cup.
In conversation the bare name often means the type; this term is for when
precision matters.

**Competition**:
One season's instance of a competition type, such as the 2026 Regular Season or
the 2024 Playoffs.
_Avoid_: edition, season (for the regular season)

**Stage**:
A phase of a competition. Most competitions have exactly one; only the
2020–2023 Challenge Cups split into a group stage and a knockout round. Each
season page covers one stage.
_Avoid_: scope, season-stage

**Competition status**:
Whether a competition is Upcoming, In progress or Complete.
_Avoid_: season phase, active

**Decided stage**:
A stage whose result is known: its competition status is Complete, or the
catalog serves its season as history. Its schedule difficulty and clinching URLs
redirect to the stage page.
_Avoid_: finished, retired

## Matches

**Match**:
One contest between two teams, whether scheduled, played or abandoned.
_Avoid_: game, fixture

**Matchday**:
The league's numbered round of regular-season matches, as published by ASA.

**Match page**:
One match's page: both teams' ranks and the default model's outlook factors,
using only matches completed before kickoff. Once it's finished, also its timeline.

**Team page**:
One team's season: its place, next match, chances, and results in every competition.
_Avoid_: club page, team profile

**Win chance**:
Each result's chance at a minute of a finished match, from the predicted goals before
kickoff, the score, and the time left. In the Playoffs, it's each team's chance to advance, or to
win the title in the final.
_Avoid_: win probability, in-game odds

**Predicted goals**:
The default model's scoring rate for one side in one match, as shown on the
match page.
_Avoid_: expected goals (that is xG)

**xG per shot**:
A team's xG in a match, divided by its shots. It uses ASA's xG for the match, which can
be less than its shots' own xG added up.

**Quality chance**:
A shot worth 0.15 xG or more, penalties included. Each shot counts, so a rebound can be
a second one.
_Avoid_: big chance

**Points won from behind**:
The points a team won in matches where it trailed at any time: 3 for a win, or 1 for a
draw.
_Avoid_: comeback points

**Points dropped from ahead**:
The points a team missed in matches where it led at any time: 2 for a draw, or 3 for a
loss. A match where both teams led can also count toward points won from behind.
_Avoid_: blown leads

## Season outcomes

**Season outcome**:
A top-of-table result a team can secure over a regular season: the Shield, a
home playoff game, a playoff bye or the playoffs.
_Avoid_: achievement, qualification (for the umbrella), target

**Shield**:
The season outcome for finishing first in the regular season.

**Home playoff game**:
The season outcome for earning a seed that hosts the team's first playoff match:
the top four since 2021, the top two in 2016–2019.
_Avoid_: top-four seed, top 4, home playoff seed

**Playoff bye**:
The season outcome for earning a seed that skips the opening playoff round, in
seasons that had byes.

**Playoffs**:
The season outcome for qualifying for the postseason, and the competition type
that follows the regular season.

**Place threshold**:
The lowest finishing place that secures a season outcome, such as eighth for
the playoffs. Bare "threshold" is fine when the measure is clear.
_Avoid_: cutoff, cut line

**Points threshold**:
The points or PPG of the team that finished at a past season's place threshold:
roughly what it took to secure that outcome that year.
_Avoid_: cutoff, cut line

**Playoff line**:
The line drawn in standings just below the playoffs' place threshold.

## Clinching

**Clinched**:
Proved to secure a season outcome whatever the remaining results.

**Not clinched**:
Some possible remaining results would leave the team without that season
outcome. It never means the team is eliminated.

**Unresolved**:
The site cannot honestly settle whether a team has clinched, because data is
missing or a tiebreak would decide it.

**Eliminated**:
Proved unable to secure a season outcome, because enough opponents already have
more points than the team can reach by winning every remaining match.
_Avoid_: inferring it from not clinched or from standings position

**Slate**:
The next batch of unplayed matches that clinching scenarios are calculated for;
usually the next matchday.
_Avoid_: round, week, matchday (as a synonym)

**Scenario**:
One combination of match results that on its own is enough for a team to clinch,
or be eliminated from, a season outcome. A team can have several.
_Avoid_: path, clause

**Clinching answer**:
What one set of the team's own results gives it for a season outcome or exact
finish: yes, no, a short list of rival limits, or a chance when too many rivals
matter.
_Avoid_: scenario (one combination of results, of which an answer covers many)

**Rival limit**:
The most points a rival may take from its other matches for a clinching answer
to hold, or for an exact finish sometimes the fewest.

**Assumed tiebreak**:
A tiebreak order a clinching answer takes for granted because the other needs a
scoreline no past match has had. The row names it as an exception. It covers
scores only, never results.

**Outside help**:
Results a scenario needs from matches the team is not playing in.

**No-help scenario**:
A run of the team's own wins, possibly beyond the slate, that clinches without
outside help.
_Avoid_: no-help path, season-long path

## Measures

**xPoints**:
ASA's retrospective expected points for one team in one match, from 0 to 3,
based on the quality of the shots in that match.
_Avoid_: expected points, xPts (except as a tight column header)

**xPPG**:
xPoints per match played.

**Share of passes**:
The passes a team tried, completed or not, out of both teams' in its matches.
_Avoid_: possession, pass share

**Share of final-third passes**:
The same, counting only the passes that started in each team's final third, the third
of the field that it attacks. In a tight space, "final-third passes" or "final-third share".
_Avoid_: field tilt, attacking third, opposing third

**Pass completion**:
The passes a team completed, out of those it tried.
_Avoid_: pass accuracy, success rate

**Season high**, **season low**:
A match in which a team had more, or less, of a measure than in any it had finished before in
that regular season and its Playoffs.
_Avoid_: season best, record (which is for matches since 2016)

**Schedule difficulty**:
How hard a team's remaining regular-season matches are, judged by its
opponents' records, venue and schedule load.
_Avoid_: strength of schedule, SOS

**Schedule load**:
The extra strain on a team in a match, combining two parts: short recovery time
since its previous match, and accumulated load from playing several matches in
a short span.
_Avoid_: congestion, fixture load

**Opponent adjustment**:
A team's goals, xG, points and xPoints in each played match, rescaled to what
they would be against an average opponent at a neutral venue with even rest,
using the default forecast model's opponent ratings. It describes matches already played;
Schedule difficulty describes remaining ones.
_Avoid_: strength of schedule, opponent-adjusted form

## Forecast

**Forecast**:
The page at `/forecast`, and what it works out: how the rest of the current season could
go, and between seasons, an early look at the next one.
_Avoid_: Forecast Lab

**Projected points**:
A team's mean final points total across simulated seasons.
_Avoid_: expected points

**Forecast model**:
A named, versioned method for estimating the scores of remaining matches, such
as xG Poisson (schedule load). Plain "model" is fine in context.
_Avoid_: preset, score model

**Race**:
Each team's playoff and Shield chances after every matchday of a season, which today's
default model works out from the results through it. It isn't a log of the forecasts that
the site showed then.
_Avoid_: forecast history

**Fixed outcome**:
A visitor's assumption that a specific match ends in a home win, draw or away
win, without fixing the score.
_Avoid_: fixed result, fixed scoreline
