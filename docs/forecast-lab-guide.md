# How Forecast Lab works

This guide describes the current **Forecast Lab** implementation at
`/seasons/{season}/forecast`. It follows a forecast from the cached match
snapshot through a complete simulated season, explains what a fixed outcome
does, and draws a clear line between an outlook and a mathematical clinching
proof.

## The short version

Forecast Lab completes the season 50,000 times using one selected, versioned
forecast model. In every simulated season it preserves played results, samples a
score for every remaining cached match, calculates the regular-season table,
then plays the configured fixed-seed playoff bracket to a champion. It
aggregates both regular-season and Championship outcomes.

- Official standings contain only real completed results. A forecast is a
  model-based outlook, not an updated table.
- A fixed outcome is a visitor assumption that a particular home win, draw, or
  away win occurs. It is not a model prediction and it does not fix an exact
  scoreline.
- Every model runs against the same match snapshot, fixed outcomes, playoff
  place threshold, and number of simulations. A comparison shows how model assumptions
  change the outlook.
- The page is reproducible for unchanged input: its random seed is derived
  from the selected model and cached match data. Every scenario plays the same
  random seasons, so a change from the baseline comes from the results it
  assumes.

```mermaid
flowchart TD
    A["Latest successful cached match snapshot"] --> B["Select active model and optional comparison"]
    B --> C["Fit each model from completed data"]
    C --> D["Prepare every remaining match once"]
    D --> E["Sample a complete season 50,000 times"]
    E --> F["Calculate the official total-points table for each season"]
    F --> G["Simulate the fixed-seed playoff bracket"]
    G --> I["Aggregate points, positions, playoffs, Shield, and Championship chances"]
    I --> H["Render the forecast and an optional model comparison"]
```

The default model is currently **xG Poisson (schedule load)**
(`xg-poisson-schedule-load-v1`). It starts from the established xG Poisson
forecast, then adjusts the two teams' relative rates for exact recovery time
and accumulated load. The frozen adjustment passed the checked-in
development and final-test protocol; see [Model evaluation
v1](model-evaluation-v1.md).

## What Forecast Lab needs before it can run

Forecast Lab is a request-time calculation over the latest successful cache;
an ordinary page request does not call ASA or write a forecast back to SQLite.
It requires at least one cached match and validates the data it uses:

- teams and match IDs must be unique, and each match must reference known
  teams;
- completed (`FullTime`) matches must have non-negative scores;
- remaining (`PreMatch`) matches must not already have scores; and
- each fixed assumption must name a still-remaining cached match and use a
  valid home-win, draw, or away-win outcome.

Matches with other statuses are not invented into a season result. If the
cached match inventory does not match the configured regular-season size, the
forecast can still run, but the page warns that it includes only the matches
currently in the cache.

The xG model reads only validated, available ASA **team-model** xG for
completed matches. Missing xG is deliberately not substituted with actual goals.
Coverage and a separate xG-refresh timestamp are not displayed in Forecast Lab.

At server startup, the scheduler begins bootstrapping missing public historical
regular seasons. The two previous seasons needed by the venue-based models are
encountered first among the historical inputs, after current-season work. Those
historical runs persist teams, matches, xG, and compact venue summaries, but
skip qualification and scenario calculations because forecasts consume only
the historical home/away aggregate. Each successful match and xG write
updates the summary transactionally, so later forecasts read two small
aggregate rows rather than recalculating historical seasons on every request.
See [How synchronization works](sync-logic-guide.md) for the complete refresh
flow and terminology.

Explore's Match by match benchmarks reuse the default model's baseline forecast
with no fixed outcomes. Projected final points select its playoff and top-4
comparison groups; highest Shield probability selects its Shield favorite,
including all tied favorites. The comparison lines show those teams' recorded
match averages. Explore uses its existing cached archive snapshot and shares
Forecast Lab's executor and result cache. Projection failures leave comparisons
unavailable while preserving the rest of Explore; there is no current-standings
fallback. Completed-season groups and the Shield winner use factual standings.
See [the Explore guide](explore-guide.md#match-by-match) for coverage and membership rules.

## The model catalog

Every model has a stable ID. Changing its formula or constants requires a new
ID, so a shared URL always says which model produced its outlook.

| Model | ID | Completed-data input | Main assumption |
| --- | --- | --- | --- |
| Current pace | `current-pace-v1` | Scores and table points | A team's observed points pace directly scales its future scoring rate. It does not model opponent defense. |
| Results Poisson | `results-poisson-home-two-seasons-v1` | Scores | Current-season team attack and goals-conceded rates use league venue rates pooled with the two previous seasons. |
| xG Poisson | `xg-poisson-home-two-seasons-v1` | Available ASA team-model xG | The Results Poisson formula applies to available xG rather than goals; missing xG stays missing. |
| xG Poisson (recent form) | `xg-poisson-recent-form-v1` | Available ASA team-model xG and kickoff dates | An experimental alternative: each team's xG attack and defense discount older current-season matches exponentially, while the two-season league home-field baseline stays unchanged. |
| xG Poisson (schedule load) | `xg-poisson-schedule-load-v1` | Available ASA team-model xG, match kickoffs, and the two previous regular seasons | The selected xG Poisson model adjusts relative team strength for short recovery and a third match within nine elapsed days. |
| xG Poisson (npxG strength, schedule load) | `xg-poisson-npxg-strength-v1` | Available ASA team-model xG and penalty splits, match kickoffs, and the two previous regular seasons | The schedule-load model with team attack and defense rated on non-penalty xG; league scoring rates still include penalties. Available for comparison, not the default. |

All six models turn a match into independent home and away Poisson score
distributions. Their scoring rates are bounded between `0.20` and `4.50` goals
per side, which keeps sparse early-season data from producing implausibly
extreme scorelines.

### Results Poisson and xG Poisson

The two Poisson models share the same structure. For Results Poisson, let `M`
be completed matches from the current and two previous regular seasons, `HG`
and `AG` their home and away goals, and use the fixed league priors of 20
matches at 1.50 home goals and 1.20 away goals:

```text
league_home = (HG + 20 * 1.50) / (M + 20)
league_away = (AG + 20 * 1.20) / (M + 20)
league_rate = (league_home + league_away) / 2
```

For a team with `P` completed matches, `GF` goals for, and `GA` goals against,
the eight-team-match shrinkage produces:

```text
attack  = ((GF + 8 * league_rate) / (P + 8)) / league_rate
defense = ((GA + 8 * league_rate) / (P + 8)) / league_rate
```

`defense` is a goals-conceded multiplier, so a value above one raises an
opponent's expected scoring rate. For home team `H` and away team `A`:

```text
lambda_home = clamp(league_home * attack_H * defense_A, 0.20, 4.50)
lambda_away = clamp(league_away * attack_A * defense_H, 0.20, 4.50)
```

The simulator independently samples `Poisson(lambda_home)` and
`Poisson(lambda_away)`.

`xg-poisson-home-two-seasons-v1` uses this exact calculation with available
team-model xG in place of `HG`, `AG`, `GF`, and `GA`. Only completed matches
with available xG contribute to its fit. Historical xG affects only the league
home/away rates; each team's attack and defense still use the current season.
Incomplete xG coverage can make its outlook different from Results Poisson for
two reasons: the input values differ, and the model may have fewer observed
matches. It does not fall back to results.

### xG Poisson (recent form)

`xg-poisson-recent-form-v1` is a comparison model rather than the default. It
uses the same Poisson construction and league home/away rates as
the baseline xG Poisson model, but replaces each team's unweighted xG totals
with an exponentially weighted total. For a completed match `d` days before
the most recently completed match in the cached season:

```text
weight = 2^(-d / 60)
```

The match at the cutoff has weight 1; a match 60 days old has weight 0.5, and
one 120 days old has weight 0.25. The weighted xG-for, xG-against, and match
weight replace `GF`, `GA`, and `P` in the standard eight-match shrinkage
formula. This smooth decay has no date cliff and does not give an unevenly
scheduled team an arbitrary fixed number of “recent” matches. The 60-day
half-life is a deliberately fixed experimental constant, not a user control.
The checked-in historical evaluation found that it did not meet the
precommitted replacement rule: its final-test match log loss was slightly
worse than the default and the paired interval crossed zero. It remains an
available comparison model.

### xG Poisson (schedule load)

`xg-poisson-schedule-load-v1` is the selected default. It first calculates the
unclamped home and away rates from `xg-poisson-home-two-seasons-v1`. For each
team, recovery pressure is zero with at least six elapsed days since its prior
match, rises linearly between six and five days, and saturates at one with
five days or less. A separate accumulated-load flag is set when the current
match is the team's third or later appearance and its second-prior kickoff
was no more than nine elapsed days earlier.

For recovery pressure `r` and accumulated-load indicator `L`, the congestion
value is:

```text
congestion = 0.04 * r + 0.075 * L
adjustment = (away_congestion - home_congestion) / 2

lambda_home = clamp(base_home * exp(adjustment), 0.20, 4.50)
lambda_away = clamp(base_away * exp(-adjustment), 0.20, 4.50)
```

This symmetric form preserves the two base rates' geometric mean: equal load
cancels, while the more congested team becomes relatively weaker. FullTime and
PreMatch matches with valid UTC kickoffs establish the schedule; abandoned or
unsupported matches do not contribute. The constants were strongly shrunk
and frozen using development seasons before the model was evaluated once on
the held-out final-test seasons.

The standings indicator and Schedule difficulty page reuse this exact load
calculation. Their descriptive strength measure starts from venue-adjusted
opponent PPG and multiplies each match by
`exp(team_congestion - opponent_congestion)`. Thus the schedule becomes harder
when the evaluated team is more loaded, easier when its opponent is more
loaded, and unchanged when their load is equal. The venue-only and raw PPG
measures remain visible as comparisons.

Explore's opponent adjustment (`forecast.OpponentAdjustments`) applies this
model to completed matches, with an average team in place of the judged team
and the judged match left out of the fit. A test checks its factors and the
average team's expected points (from the same rates) against the fitted model,
before factors are normalized to average 1 across the season. See the
[Explore guide](explore-guide.md#match-by-match).

### xG Poisson (npxG strength, schedule load)

`xg-poisson-npxg-strength-v1` is offered in Forecast Lab and the model
evaluation but is not the default. It is `xg-poisson-schedule-load-v1` with team attack and defense
rated on non-penalty xG: ASA's penalty-kick xG is subtracted from each side of
every current and historical match, and the multipliers are measured against
the league npxG mean so they stay centred on one. The league home and away
scoring rates stay on all-shots xG, so simulated scorelines still include the
league's usual penalty goals. Priors, the two-season venue window, the clamp
and the schedule-load adjustment are unchanged. A match without an observed
penalty split is left out of team strengths, as a match without xG is.

The design was frozen after one development comparison. Two alternatives were
dropped: fitting the venue rates on npxG as well (which removes penalty goals
from simulated scorelines and was worse on match log loss), and keeping 25% of
penalty xG in team strengths (no better than 0%). First-half penalty xG
correlates only about 0.07 with second-half penalty xG across 2016–2025, against
about 0.55 for npxG.

Its one final-test run did not meet the replacement rule: final-test match log
loss was 0.0018 lower than the default, but the paired interval
[-0.0061, +0.0025] crossed zero, and Shield Brier and position RPS were
slightly worse. `xg-poisson-schedule-load-v1` remains the default. See
[the model evaluation](model-evaluation-v1.md).

Live forecasts take the league npxG venue rate from the prior-season venue
summaries, which derive npxG totals from stored penalty splits when read; the
npxG totals are used only when every prior-season xG match has a split.
Otherwise the npxG league rate comes from the current season alone. Backtests
pool the rate from cutoff-safe historical matches. Penalty splits and npxG
totals are part of the forecast result key, so a split that arrives after its
xG refreshes cached forecasts.

### Current pace

Current pace uses the same home-goal, away-goal, and 20-match priors to
establish baseline scoring rates. It then turns points per game into each
team's multiplier. With `TP` total points awarded in `M` completed matches:

```text
league_ppg = (TP + 40 * 1.35) / (2 * M + 40)
team_ppg   = (team_points + 8 * league_ppg) / (team_matches + 8)

lambda_home = clamp(league_home * home_ppg / league_ppg, 0.20, 4.50)
lambda_away = clamp(league_away * away_ppg / league_ppg, 0.20, 4.50)
```

It is intentionally simple: a team's own observed points pace affects its
rate, while the opponent's defensive record does not. The priors make all
three models usable before teams have completed a match.

## One simulated season

Go fits the selected model once, which reduces every remaining match to the
goals each side is expected to score, and every possible playoff pairing to the
home side's chance to advance. It sends those numbers, the results so far and
the bracket to the [season engine](../engine/README.md), Rust code compiled to
WebAssembly, which plays the season. The engine lists the chance of every score
in each remaining match once. Each iteration then:

1. retains all completed cached results;
2. samples one scoreline for every remaining match, honoring any fixed
   outcome;
3. calculates a full table using the 2026 official total-points ordering;
4. adds each team's points and finishing position to its aggregate; and
5. uses that table's seeds to play the configured playoff bracket and credits
   the winner with one Championship.

The official ordering uses points, goal difference, wins, goals scored,
head-to-head points, and head-to-head goals scored. If those accessible rules
cannot separate a tied group because the cache lacks disciplinary points, the
simulator gives each tied team an equal share of every position occupied by the
group. It therefore does not let a deterministic display fallback create a
spurious probability advantage.

The production default is 50,000 simulated seasons, which take about 0.15
seconds on the development Mac with half the season left. A simulation can't be
interrupted once it starts, because that makes WebAssembly about nine times
slower, so a cancelled request or the forecast timeout takes effect before the
next one starts. After verified regular-season completion, it
reuses the known final table and retains cached playoff advancement, sampling
only unresolved rounds. If final seeds or source advancement cannot be verified,
it retains the table and withholds championship odds.
A forecast without an eligible fixed bracket retains the single-table shortcut.

### Playoff assumptions

The [2026 competition rules](https://images.nwslsoccer.com/image/private/t_q-good/prd/tstudhfledlk7z8ygtzd.pdf)
define an eight-team bracket. Quarterfinals pair 1–8, 4–5,
2–7, and 3–6; the first two winners meet and the last two winners meet in the
semifinals. Published home/away assignments get the model's venue effect in those two
rounds; unpublished pairings give the higher seed home advantage. The Championship has a designated venue, so its chance is the
average of each team being the home side. This removes a systematic
home assignment advantage; it does not attempt to model a team's actual travel
or local support at that venue. The exception is a final played at a
finalist's own stadium: ASA has no neutral-site flag, so once the final is
published, `championshipHost` compares its stadium ID with each finalist's
usual stadium (the one it used most for regular-season home matches; a tie
leaves it unknown). A match gives that finalist the ordinary home venue effect
in the simulation, the bracket and match outlooks, and the match page. Until
the final is published, or when neither finalist matches, it stays neutral.
Unpublished venue changes in earlier rounds are not known in advance.
Otherwise the model uses home/away assignment rather than stadium identity; it does not
adjust for a published stadium move, travel, or local support.

A team advances by winning in 90 minutes, or by its share of the draws: each
team takes them in proportion to its chance to win in 90 minutes. The simulator
draws only who advances, from that one chance. This is an approximation
for extra time and penalties, rather than a separate extra-time or shootout
model. The selected forecast model is fitted to completed regular-season data
once. Playoff results do not refit it. Published playoff kickoffs remain available on the linked bracket page.
All playoff pairings use the underlying venue rates without recovery or
accumulated-load adjustments, including when dates are published. Applying
those adjustments would require modeling the full conditional playoff schedule
and load; this change does not introduce that model.

During the regular season, when accessible standings rules cannot separate a
tied seed group, each simulation randomly assigns that group's seeds. Every
tied team gets an equal opportunity without using display order as a tiebreak.
Once the regular season is complete, an unresolved playoff seed instead
withholds championship odds until the source can certify the bracket.

```mermaid
flowchart TD
    A["Completed cache results"] --> D["One simulated season"]
    B["Unfixed match"] --> C["Sample from the model score distribution"]
    E["Fixed H / D / A match"] --> F["Sample from the scores with that outcome"]
    C --> D
    F --> D
    D --> G["Official total-points standings calculation"]
    G --> H["Playoff bracket from those seeds"]
    G --> I["Points and position histograms"]
    H --> J["Championship counts"]
    I --> K["Expected values, 80% intervals, and probabilities"]
    J --> K
```

The bracket view omits eliminated teams from the Champion list as playoff results are recorded.

## Championship forecasting after the regular season

Once Regular Season forecasting is supported, its final standings are safe,
and a compatible fixed bracket is verified, Forecast Lab moves to
`/seasons/{season}/playoffs/forecast`. The Playoffs menu includes Forecast lab;
the Regular Season menu drops it. A Regular Season forecast request without
fixed results redirects relatively and temporarily (`307`) with `v`, `m`, `c`,
and a qualified `team` filter. Fixed-result links show the out-of-date page,
recovering to the Playoffs Forecast Lab with model choices preserved.

Once the Playoffs are decided, a forecast would only show the settled result,
so both Forecast Labs retire: the Playoffs menu drops Forecast lab, and each
forecast URL redirects permanently to its own stage page (see
[Decided stages](competitions-guide.md#decided-stages)). Historical seasons
have verified rules but gain no forecast capability for the same reason; their
forecast URLs redirect the same way. Forecast Lab's season picker links them to
their stage page directly. A season with the forecast capability keeps its
forecast after a newer season starts, until its playoffs are decided.

Model evaluation, linked from the forecast settings, lives at
`/model-evaluation`: its evidence is checked in and belongs to no season.

The Playoffs Table lists qualifiers by title chance, breaking ties by seed.
Seed, crest and name share a centered identity row in Table and Heatmap. The
Champion column follows Team, then rounds read outward from it (Reach final,
then Reach semifinal), so a reader moves from the title toward earlier rounds.
On phones, Table, Heatmap, and By match show team codes beside the seed and
crest, with full names retained for assistive technology; desktop shows full
names.
Probability columns have enough width for their labels and values. The baseline
fits at 390px; comparison models scroll with the team column pinned. Long
elimination labels appear once under the team on phones, and affected round
cells read Out. Desktop keeps the full round labels in their cells.
Round headings say Reach
semifinal and Reach final to distinguish participation from winning the round.
Eliminated teams follow, later elimination first, then seed. Cumulative columns
show each unfinished round after the opening round and Champion; established
advancement reads Through and losses read Out in the recorded round. A model
comparison adds its Champion column. Heatmap shows exclusive run endings: Out
in quarterfinal, Out in semifinal, Runner-up, Champion, on the regular-season
heatmap's 0–100% shading scale. Each qualifier's row sums to 100%. Bracket
shows the candidates for each future position, with separate lists for both
sides of each match, plus Champion odds. Every available position list sums to 100%, including established 100%
participants; structurally possible teams with no sampled appearances retain
<0.1% formatting. Lists use the same simulation counts as Table. Each candidate
group names its feeder match; the Champion card's heading already names its
position. Later cards center between their visible feeders,
with elbow connectors landing on the relevant candidate group; measured heights
accommodate different list lengths. The forecast bracket scrolls horizontally
on phones, with round-jump buttons whenever the bracket overflows. Scroll hints
follow actual overflow at every width. Completed
finals retain the settled result. At 390px the tables scroll within the page.

The scenario builder has separate Match and Winner selectors. Changing Match
updates its two available winners locally; only Apply scenario changes the
forecast. Applied assumptions appear in an Active scenario summary above the
outlook, with individual Remove buttons and Reset scenario. They name their
match, for example Quarterfinal 3: Washington Spirit advances. Applying or
removing assumptions or resetting a scenario keeps the selected Table, Heatmap
or Bracket view, which is a local choice and never part of the link. A page
load starts on Table. Without JavaScript the baseline tables stay readable, and
scenarios need the script.

Scenarios choose a winner only for an upcoming slot with known participants,
from seeds or recorded advancement. Scenario values are
`p={slot-id}:{winner-id}:{participant-id}:{participant-id}`, with sorted
participant IDs, in the same fragment and endpoint as regular-season
scenarios. Including both participants detects a
changed opponent even if the selected winner remains. A recorded result also
makes the assumption stale. Assumptions cannot establish eligibility for a
later assumption. They affect Forecast Lab only, never public match outlooks.

If playoff results or in-progress matches are already cached while the
regular-season snapshot still contains pending results, championship odds are
withheld until final standings can be verified; stale regular data cannot
restart observed playoff rounds. Published playoff fixtures that have not
started, even with identified teams, leave the regular-season forecast in place.
The regular-season inventory and safe final results must be certified by the
same checks as the Playoffs handoff. The verified fixed bracket and resolved
final playoff seeds supply initial pairings even before ASA publishes fixtures.
Until any playoff fixture is cached, the page explains that pairings follow
those seeds and that unpublished schedule details remain unknown: an empty
cache cannot establish whether ASA has published them. The page always links
to the bracket for published dates and venues. Partially published
fixtures are matched by participants using `bracket.BuildWithSeeds`, so source
publication order cannot move a match into another round.

Only completed (`FullTime`) playoff results with valid scores establish winners.
Unequal final scores include extra time; a tied score needs an explicit shootout
flag and paired, non-negative, unequal penalty tallies. Recorded winners advance
without resampling that match. Eliminated teams show exactly `0%`, and a
confirmed champion shows `100%`. A zero count from finite simulation alone is
still displayed as `<0.1%`.

A failed latest playoff refresh also withholds odds because published
advancement may be newer than the cache. Unknown or in-progress statuses,
missing scores, tied results without confirmed
advancement, invalid shootouts, unidentified played participants, duplicate
placements, incompatible matchups, or later-round games without known prior
winners withhold **all** championship odds. This intentionally conservative
boundary avoids allocating probability through uncertain bracket branches.
The explanation remains visible; qualified teams with proven losses are marked
Out, with all other percentages withheld. Their recorded elimination rounds
retain the normal later-elimination-first ordering. Qualifiers require source-backed
final ranking; an unresolved tie crossing the cutoff cannot invent entrants.
Completed, valid, decisive rows are rebuilt into
the bracket without the problem rows, and if they still disagree no playoff
elimination is claimed. Unplayed placeholders do not become matches or winners.
Before the forecast runs, `simulation.CheckPostseason` asks the season engine
whether it could follow the progress, so progress it can't is withheld with an
explanation rather than failing the page.
A partial inventory of otherwise valid upcoming or completed playoff matches
can still be used; unpublished slots are simulated only when there is no source
conflict or unresolved result.

The same postseason construction feeds HTTP forecasts and baseline warming.
Its canonical identity includes certified seeds, recorded slot participants and
winners (not visitor-assumed scenario winners), and a digest of playoff source
fields including statuses, scores, shootouts, extra-time flags and kickoffs. It
participates in both the random seed and result-cache key; verified bracket
format also participates in cache identity. Every slot consumes one random draw
even when its winner is assumed, so assuming one match's winner leaves unrelated
matches on the same random stream.
Current-season playoff source changes trigger warming alongside the existing
regular-season and historical inputs. All these reads use local SQLite only.
Postseason results do not enter model fitting or regular-season standings.

## Fixed outcomes are conditional scorelines

The page's **Scenario** section holds the assumption builder, with the applied
fixed results listed below it (or a note that every remaining match is
simulated). The builder accepts only an outcome: home win (`h`), draw (`d`), or
away win (`a`). It does not replace a match with an arbitrary canonical
score such as `1–0` or `0–0`.

Instead, the simulator keeps only the scorelines with that outcome and samples
from those, each as likely compared with the others as before. This is the
model's conditional score distribution.

That distinction matters for goal-based and head-to-head tiebreakers. Even if
every remaining match is fixed as a win, draw, or loss, final positions can
remain uncertain because the model still samples plausible winning margins and
draw scores. Switching models preserves the fixed outcomes but can change those
conditional scoreline distributions.

## Reading the projected outlook

A **Forecast settings** disclosure starts closed on every page load, including
when a comparison is selected. Opening it directly exposes the active approach
and optional comparison selectors, the selected approach description, the Model
evaluation link, and counts for simulations, matches left, and fixed results.
There are no nested disclosures inside settings. Model choices keep applied
assumptions.

The outlook follows settings without a separate heading or introductory
instructions. Its caption identifies the active model, and each team row labels
its own Finish distribution disclosure. The Table | Heatmap selector is a tab
row, aligned left at every width: its radios are drawn as tabs
(`segmented-tabs`) with the selected one underlined in watermelon, and the
row's rule spans the section. The playoff forecast's Table | Heatmap | Bracket
| By match row is the same. Forecast Lab's **Assume result** is a neutral
segmented toggle (home win, Draw, away win), as for a setting; on phones its
team names become team codes, with full names retained for assistive
technology. The
footer shows the data-update timestamp; there is no
extra timestamp, xG-coverage display, or Copy link button above the outlook.
Scenarios can still be shared using the page address, which carries them after
`#`.

**Table** is the default outlook. A **Table | Heatmap** segmented selector
switches between the table and a league-wide finishing-position heatmap in the
same section. This is a local display choice: it does not navigate, run another
forecast, change assumptions or model choices, or alter the share URL. Returning
to Table preserves any expanded team distributions; unapplied assumptions also
stay in the builder. A new page load starts on Table. Without JavaScript, the
selector is disabled and the existing table and its disclosures remain usable.

### Table

Each row combines 50,000 internally consistent seasons; it is not a sequence
of independent per-match percentages.

| Value | Meaning |
| --- | --- |
| Projected points | Mean final points across simulated seasons. |
| 80% points interval | The 10th through 90th percentile final-points range. |
| Home playoff | Share of the position distribution that finishes first through fourth. |
| Playoffs | Share of the position distribution inside the configured playoff field. |
| Shield | First-place share of the position distribution. |
| Championship | Share of simulated seasons in which the team wins the playoff bracket. |
| Finish distribution | The 10th through 90th percentile finishing-position range and probability for every finishing place with non-zero probability. |

Exact `100%` and `0%` appear only for settled finishes: a proved clinch from
the standings' qualification run, a proved playoff elimination, or a points-only
elimination where enough teams already have more points than the team can
still reach. Playoff elimination also settles the top-four, Shield, and
Championship columns at `0%`. These proofs come from the real season, so they
still hold after fixing remaining results in a scenario, and they are shown only
when the qualification run for the current match snapshot completed.
Otherwise, a simulated share at or above 99.95% appears as `>99.9%`, and a share
below 0.05%, including zero simulated seasons, appears as `<0.1%`.

Expand a team's finish distribution to see positions in ascending order, with a
compact horizontal bar and the exact probability for each position. The bars
share one scale across all teams in the displayed forecast. Its ceiling rounds
the largest position probability on the page up to the next 10 percentage
points (up to 100%); the small 0% and ceiling labels make that scale visible.
This keeps team comparisons consistent while allowing a certain finish to use
the full bar width.

The table is sorted by projected points, then playoff chance, then home playoff
chance, followed by a stable team name/ID order. The full finish distribution
is available from each team row, so the range of plausible finishes remains
visible without presenting an average finishing position as a literal outcome.
On phones rank and team stay pinned while the other columns scroll; the team
and projected-points columns are narrow enough that Playoffs fits beside them
at 390px. Every team table here, including the heatmap and model comparison,
shows the crest and team code on phones, with full names retained for
assistive technology. The switch is the same one Matches makes.

### Finishing-position heatmap

The heatmap uses the active model's same simulated position distributions and
team order as the table, with a column for every finishing position. It does
not introduce an additional selected-team chart; individual distributions stay
in the table's expandable rows. Applied assumptions affect both views equally.

Playoff positions use teal and positions outside the configured playoff field
use amber. Both palettes use the same absolute 0–100% probability scale, rather
than scaling each row independently. Stronger shading means a higher chance.
Column labels and boundaries distinguish home-playoff places and the playoff
cutoff; first place is identified as the Shield without adding another color.

Every position stays visible, including rare and unsampled finishes. A positive
share below the display precision is labelled `<0.1%`; a blank cell means no simulated
finishes and is identified that way for screen readers. Neither is a proof that
the finish is impossible. The probabilities follow the forecast's existing
rounding, so displayed values may not sum to exactly 100%.

The heatmap scrolls horizontally on narrow screens while team labels stay
pinned, keeping every finishing position available on phones. Numeric labels
and the position headings supplement the color encoding without requiring
hover.

### Comparing models

An optional comparison runs the second selected model with the same teams,
matches, fixed outcomes, iteration count, and playoff rules. The table keeps
the active model as the main row and shows the comparison metrics plus
`active − comparison` deltas:

- expected-point deltas are shown to one decimal; and
- top-4, playoff, Shield, and Championship deltas are percentage points.

The models do not share forced random score samples. Each model has its own
deterministic seed because their score distributions are different. The
comparison is therefore about differing model assumptions, not a claim that
one model has proved the other wrong.

## Reproducible, shareable scenarios

**Pages are a fixed list.** The model is part of the path:
`/seasons/{season}/{stage}/forecast` is the catalog default and
`…/forecast/{model-id}` any other current model. A retired or default model ID
redirects to its canonical path; an unknown one is `404`. A page never reads
its query, so no link a crawler can follow starts a calculation: old query
links and guesses get the baseline page.

**The scenario goes after `#`**:

```text
…/forecast/{model-id}#c={comparison-model-id}&p={game-id}:{h|d|a}&p=...
```

- `c` is optional, must be a different supported model, and selects a
  comparison.
- Each `p` fixes one remaining match, at most 12.

**Forecast Lab scenarios are calculated in the visitor's browser.** Regular-season
and playoff Forecast Lab pages link three files: the season engine, the stage's
data file, and [`scenario-worker.js`](../internal/app/static/scenario-worker.js),
which feeds one to the other off the page's main thread. The data file,
`…/forecast/data/lab.{version}.json`, has what the engine needs for that stage:
for the regular season, the teams, matches, and what each model expects of every
remaining match; for the playoffs, the bracket, certified seeds, recorded
playoff matches, and each model's pairing advance chances. The browser fetches
all three the first time a visitor uses the scenario controls or opens a
scenario link. The engine returns the HTML of the page's scenario root
(`data-scenario-root`), and the script swaps it in. The server draws its own
page from the same data file with the same engine, so the same scenario gives
the same HTML in both places. If the browser can't run the engine or fetch a
file, the script asks the scenario endpoint instead. An open page keeps the data
file it linked, so its scenarios match its baseline even after a sync.

**The scenario endpoint** calculates the rest: clinching team pages, and
Forecast Lab's with `NWSL_BROWSER_SCENARIOS=false`. It is the
page's own path under `/api/`:
`/api/seasons/2026/regular-season/forecast?c=…&p=…`. The query must be canonical, with keys sorted, `p` values sorted by match ID
and Go's query escaping (`url.Values.Encode`); the script writes exactly that,
so the edge and the result cache reuse answers. The page shows its baseline
until the answer arrives. Apply scenario, Remove, Reset and the comparison
select are buttons that change the fragment and add a history entry. Back and
Forward replay it, and the model select opens the other model's page with the
fragment.

The endpoint refuses before simulating, and the browser's engine refuses the same
scenarios in the same words:

- `400` for an empty query, a non-canonical one, or a malformed, duplicate,
  unknown or over-limit scenario;
- `409` when an assumption names a match that has since completed, been
  removed or changed. The page keeps its baseline, shows the reason and offers
  **Clear assumptions**, which keeps the comparison, or **Clear scenario** when
  the scenario is only a comparison.

Version-1 and `?v=2&m=…` links are no longer read. The team selector is only a
presentation filter and is never part of the scenario.

At most two scenario calculations (new simulations; cached results need no
slot) run at once, process-wide. A request that finds both busy gets `503`, and
the page keeps its baseline, says scenarios are busy and offers Try again and
**Clear scenario**, which also drops the comparison, so it returns to the plain
page without another request. The
endpoint's other defenses (same-origin requests only, Cloudflare rules,
robots.txt, the Turnstile check) are in
[README "Runtime and deployment"](../README.md#runtime-and-deployment).

The random seed is the first eight bytes of a SHA-256 hash over the model ID,
sorted team IDs, sorted cached match IDs/statuses/scores, and model-specific
fitted input. The xG models add their xG values;
date-sensitive models also add the relevant canonical kickoff schedule.
Display names, refresh times, raw payloads, and unused xG rows do not affect the
seed. Fixed results don't either: every scenario plays the same random seasons
as the baseline, so a difference between them comes from the fixed results and
not from chance.

A link preserves model choices and assumptions, **not** a historical source
snapshot. It always uses the latest successful cache. When a match later
completes or disappears, an assumption that names it becomes stale, and the
page says so rather than silently reinterpreting it.

## Match page

`/seasons/{season}/{stage}/matches/{id}` exists for every published
Regular Season and Playoffs match; other competitions and unknown IDs return
`404`. On the Matches page, a row's score (or "vs") links to it, and a
stretched link makes the whole row clickable. Its accessible name starts with
the visible text, for example "2–1: Portland Thorns FC vs NC Courage, match
details". A bracket slot links the same way from its round label, but only
once ASA has published its fixture; expected pairings stay unlinked.

**As of kickoff.** Everything on the page comes from matches completed before
kickoff. For a completed target, the target and every completed match
kicking off at or after it are treated as unplayed before the model is fitted
and ranks are counted (`matchTrainingGames`). An upcoming target keeps every
completed result, so its odds equal the Matches page's outlook. Playoff matches use
the whole regular season, as the playoff outlooks do. A rebuilt prediction for
a past match can differ from what the Matches page showed before kickoff if ASA has
since revised xG or the default model has changed.

The page has three sections, in the order a reader asks: who's favored (or
how it went), how the teams rank, and how the model gets its number. The
model's per-side scoring rate is called **predicted goals** everywhere, so
"expected goals" keeps meaning xG.

**Match card.** A larger version of the Matches row: home team, then the
score (or "vs"), then away team, with logos. Below the score, as on Matches,
are xG and npxG (npxG only when a penalty carried xG), then the predicted
goals, each line written home value, label, away value (the same lines as
Matches) so the stack stays centered. Extra-time and shootout tags follow. Where Matches would show an
outlook (the Regular Season forecast capability, or for Playoffs the regular
season's Forecast Lab availability), its bar sits at the bottom of the card,
labeled "Before kickoff" on a completed match; playoff cards show each side's
advance chance under its name. The line above the card gives the kickoff,
the playoff round and, for the final, its actual venue ("Neutral venue" or
"At Washington Spirit's stadium"), and on regular-season
pages any team on short rest (its elapsed days since its last match) or
playing a third match in nine days.

**Venue (Championship only).** Between that line and the card, a plain
radio group labeled "Venue" offers Neutral, each team's code with "home", and
marks the actual venue "(actual)". It stays a radio group, with the chosen
radio and its border in ink. It is a page-level what-if, so it sits
above everything it changes: the outlook, advance chances, predicted goals and
the model's venue rows. The page renders all three venues' sections
(`data-venue-variant`) and shows the actual venue's; choosing another shows
its section and records `#venue=neutral|home|away` (oriented like the page),
so a shared link opens on it. The server never reads a venue from the query. A
chosen venue that is not the actual one relabels the outlook ("If KC home",
"If neutral"), so a shared link or screenshot is never mistaken for the real
venue. The bracket and championship odds always use the actual venue.

**Season ranks.** A mirrored table: home value and rank, the stat in the
middle, away rank and value, so the same ranking sits side by side. Each
team spans labeled Per match and Rank columns under its logo. On wider
screens, empty gutter columns at both edges take the spare width, so the
comparison stays compact and centered while the table matches the card's
width. Rows come
in three groups, Scored, Allowed and Differential, each with an emphasized xG
row above a muted goals row, and the better rank on each row is marked. Ranks follow Explore's Rankings rules
(see the [Explore guide](explore-guide.md#rankings)): per match, all-shots
xG, competition ranks among teams with a completed match, lower is better for
allowed stats, and xG ranks withheld for everyone if any team lacks xG for a
played match. A line under the heading names the scope ("Before kickoff" or,
for playoff matches, "Regular season") and the number of ranked teams. The
section is omitted until both teams have played.

**How the model gets there.** Always open, for the default model only, with
no picker. A one-line formula precedes one table per side listing the factors
whose product is that side's predicted goals, taken from the fitted predictor
through `forecast.Explainer`:

```text
predicted goals = league venue rate × attack × opponent defense × rest
```

- The venue row is the league home or away xG rate. For a neutral playoff
  final it is "League neutral rate", the mean of the two, and predicted goals
  is the mean of the side's two clamped rates, matching the neutral-final
  outlook. A final with a home side, actual or chosen, shows home and away
  rates.
- The attack and defense rows show the shrunk multipliers, with the team's
  raw xG (or xG allowed) per match over matches with xG beneath each label.
- The rest row (regular season only) is `exp(±adjustment)` from schedule
  load, shown only when the two teams' load differs. Playoff outlooks have no
  schedule load.
- When the 0.20–4.50 bound applies, a "Rate bound" row shows the rate that
  was used.

A short footnote names the model and notes that team factors start near 1.00.

A "Head to head history" link opens Explore's Head to head with the pair
selected.

## Forecasts are not clinching proofs

Forecast Lab asks, *what does this model expect over many plausible complete
seasons?* The clinching system asks, *is there any feasible completion that can
deny a stated season outcome?* They answer different questions:

| Forecast Lab | Clinching system |
| --- | --- |
| Samples a finite number of model-weighted seasons. | Searches feasible outcomes for a guarantee or a blocking completion. |
| Reports probabilities, averages, and uncertainty intervals. | Reports `clinched`, `not_clinched`, or explicitly `unresolved` proof status. |
| Depends on model inputs and assumptions. | Uses conservative outcome constraints and does not treat a forecast probability as proof. |
| Can show a >99.9% playoff chance without a guarantee. | Can prove a playoff place even if Forecast Lab assigns it a lower chance; Forecast Lab then shows `100%`. |

Use the [clinching guide](clinching-logic-guide.md) for the qualification
proof, its tiebreak boundary, and next-slate clinching conditions. Forecast
probabilities never replace those badges or conditions.

## Where to look in the code

- [`internal/forecast/breakdown.go`](../internal/forecast/breakdown.go) and
  [`internal/app/match_page.go`](../internal/app/match_page.go) build the
  match page's factor breakdown and as-of-kickoff ranks.

- [`internal/forecast/catalog.go`](../internal/forecast/catalog.go) defines the
  six-model catalog and its current default.
- [`internal/forecast/current_pace.go`](../internal/forecast/current_pace.go),
  [`results_poisson.go`](../internal/forecast/results_poisson.go), and
  [`xg_poisson.go`](../internal/forecast/xg_poisson.go) fit the base score
  models. [`xg_poisson_schedule_load.go`](../internal/forecast/xg_poisson_schedule_load.go)
  adds the selected schedule adjustment, and
  [`xg_poisson_npxg_strength.go`](../internal/forecast/xg_poisson_npxg_strength.go)
  rates team strengths on non-penalty xG.
- [`internal/simulation/simulation.go`](../internal/simulation/simulation.go)
  checks a request, fits the model, and turns the season into numbers for the
  engine and its answer back into teams and matches.
  [`internal/simulation/playoffs.go`](../internal/simulation/playoffs.go) does
  the same for the bracket, and has the chance to advance in one match.
- [`engine/src/forecast`](../engine/src/forecast) plays the seasons: it samples
  scores, ranks the table, splits unresolved ties, plays the bracket, and adds
  everything up. Its table rules are a second copy of those in
  [`internal/standings`](../internal/standings/standings.go), which ranks real
  results; a test in `internal/simulation` holds the two together.
- [`internal/simulation/seed.go`](../internal/simulation/seed.go) creates the
  canonical deterministic seed.
- [`internal/forecaststate/state.go`](../internal/forecaststate/state.go)
  validates and canonicalizes the shareable scenario state.
- [`internal/app/forecast_handler.go`](../internal/app/forecast_handler.go)
  binds the latest cache, the path's model, the endpoint's scenario state, and
  the page request.
- [`internal/app/forecast_lab.go`](../internal/app/forecast_lab.go) and
  [`internal/app/playoffs_forecast.go`](../internal/app/playoffs_forecast.go)
  build and serve the regular-season and playoff data files, and have the engine
  draw each page from them.
- [`engine/src/forecast_lab`](../engine/src/forecast_lab),
  [`engine/src/playoffs_forecast`](../engine/src/playoffs_forecast), and
  [`engine/templates`](../engine/templates) read a scenario and draw the
  regular-season and playoff pages' contents.
- [`internal/app/scenario_api.go`](../internal/app/scenario_api.go) serves a
  scenario page's handler as its `/api/` endpoint: same-origin and canonical
  checks, the Turnstile check (which fails open when Siteverify itself
  fails), and the two-calculation gate.
- [`internal/app/forecast_executor.go`](../internal/app/forecast_executor.go)
  runs simulations in `NWSL_FORECAST_CONCURRENCY` process-wide slots. A request
  that finds every slot busy gets `503` with `Retry-After: 1`, which Cloudflare
  replaces with its cached copy, and its span carries
  `nwsl.http.load_shed=forecast`; baseline warming instead waits for a slot, so
  live requests can't leave a model unwarmed. Scenario endpoint requests also
  take one of two scenario slots before simulating, and get the same `503`
  when both are busy.
- [`internal/app/forecast_result_cache.go`](../internal/app/forecast_result_cache.go)
  is the executor's result cache, in two tiers. The baselines (zero fixed
  assumptions, every model) that warming calculates are pinned: warming names
  the current revision's baseline keys before it starts
  (`pinBaselines`), and those results are never evicted, so scenario traffic
  can't push them out and send real visitors to a full simulation or a busy
  response. Every other result sits in a 128-entry least-recently-used list.
  When a sync changes the data, the next warming pins the new keys and the old
  baselines drop into the list and age out. Identical concurrent misses run
  once: the first caller simulates and takes a slot, and the others wait for
  its result without taking one (a request's wait is bounded by the forecast
  timeout). If the first caller gives up, a waiting caller simulates it
  itself; a failure, overload or timeout is shared and not kept.

Behavior-level examples live in the tests under
[`internal/forecast`](../internal/forecast),
[`internal/simulation`](../internal/simulation), and
[`internal/forecaststate`](../internal/forecaststate), with page coverage in
[`internal/app/handler_test.go`](../internal/app/handler_test.go).

### By match

Beside Table, Heatmap and Bracket, the playoff forecast offers a conditional
view. It is omitted while championship odds are withheld.

**By match** answers "who do I want to win?". Each unplayed match whose
participants are already known (seed-derived or recorded) gets a table of every
surviving team's chances now and if each side advances. A column is exactly the
forecast the Scenario form would produce for that winner, so it includes any
assumptions already applied; matches with an assumption are omitted. Each
outcome's heading shows the chance that side advances. A team that would be
eliminated reads `Out`. On the server, the view re-runs the forecast twice per
eligible match through the shared executor, so the first view of a new state
costs those runs and later views reuse the result cache; if one fails, the view
is omitted and the page is degraded, so the edge keeps it only briefly (see
[README "Runtime and deployment"](../README.md#runtime-and-deployment)). In the
browser, the engine calculates those conditional runs itself; if one fails, the
whole browser draw fails and the script falls back to the scenario endpoint.

Every scenario column group repeats the same sub-columns. A winner reaches the
next round for certain, so the sub-columns are the later rounds' reach chances
and then `Champion`: `Final` and `Champion` for a quarterfinal, `Champion` alone
for a semifinal. The Final itself gets no table, because its result only
restates the title. When no match remains that qualifies, the segment is not
offered.

### Round and match probabilities

The simulator counts entry into each bracket round and each team's exclusive
ending (a loss in a round, champion, or did not qualify). Each qualifier's endings sum to 100%;
each round's entries sum to its participant count. It also counts each slot's
two topology positions separately, so each position's candidate list sums to
100%. Recorded results stay exact.

`simulation.PlayoffMatchOutlook` shares distribution selection and draw
resolution with the simulator, using `PostseasonDistribution` when supported.
A neutral final averages both home assignments, including each assignment's
advance chance. A final at a finalist's usual stadium is not neutral:
`PostseasonMatch.Hosted` marks its published Home as the host, and the
simulator then gives that side the venue effect instead of the average. Hypothetical slot winners are separate from recorded results;
only seed-derived or recorded participants permit a scenario, and a recorded
result invalidates it. Both participant IDs and the winner enter the scenario
identity and cache key; like regular-season fixed results, assumed winners do
not change the random seed, so every playoff scenario plays the same random
brackets as the baseline.
