# How Forecast Lab works

This guide describes the current **Forecast Lab** implementation at
`/seasons/{season}/regular-season/forecast`. It follows a forecast from the match
records through a complete simulated season, explains what a fixed outcome
does, and draws a clear line between an outlook and a mathematical clinching
proof.

## The short version

Forecast Lab completes the season 50,000 times using one selected, versioned
forecast model. In every simulated season it preserves played results, samples a
score for every remaining match, calculates the regular-season table,
then plays the configured fixed-seed playoff bracket to a champion. It
aggregates both regular-season and Championship outcomes.

- Official standings contain only real completed results. A forecast is a
  model-based outlook, not an updated table.
- A fixed outcome is a visitor assumption that a particular home win, draw, or
  away win occurs. It is not a model prediction and it does not fix an exact
  scoreline.
- Every model runs against the same matches, fixed outcomes, playoff
  place threshold, and number of simulations. A comparison shows how model assumptions
  change the outlook.
- The page is reproducible for unchanged input: its random seed is derived
  from the selected model and the match records. Every scenario plays the same
  random seasons, so a change from the baseline comes from the results it
  assumes.

```mermaid
flowchart TD
    A["The season's match records"] --> B["Select active model and optional comparison"]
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

The publisher draws a page for each model whenever it builds the site, and the
visitor's browser calculates scenarios. Neither calls ASA. The engine validates the data it uses:

- teams and match IDs must be unique, and each match must reference known
  teams;
- completed (`FullTime`) matches must have non-negative scores;
- remaining (`PreMatch`) matches must not already have scores; and
- each fixed assumption must name a still-remaining match and use a
  valid home-win, draw, or away-win outcome.

Matches with other statuses are not invented into a season result.

The xG model reads only validated, available ASA **team-model** xG for
completed matches. Missing xG is deliberately not substituted with actual goals.
Coverage and a separate xG-refresh timestamp are not displayed in Forecast Lab.

The venue-based models also use the two regular seasons before. The build adds up
their home and away goals and xG from the records each time
(`before` in [`forecasts.rs`](../publisher/src/build/forecasts.rs)).

Explore's Match by match benchmarks reuse the default model's baseline forecast
with no fixed outcomes. Projected final points select its playoff and top-4
comparison groups; highest Shield probability selects its Shield favorite,
including all tied favorites. The comparison lines show those teams' recorded
match averages. The build runs that forecast once
([`baseline.rs`](../publisher/src/build/baseline.rs)). Without one, comparisons are
unavailable; there is no current-standings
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
the most recently completed match in the season:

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
[-0.0060, +0.0024] crossed zero, and Shield Brier and position RPS were
slightly worse. `xg-poisson-schedule-load-v1` remains the default. See
[the model evaluation](model-evaluation-v1.md).

Live forecasts take the league npxG venue rate from the two seasons before, only when
every xG match in them has a penalty split.
Otherwise the npxG league rate comes from the current season alone. Backtests
pool the rate from cutoff-safe historical matches. Penalty splits are part of the
random seed.

### Not selected: last season carried over

`xg-poisson-carry-over-v1` isn't in Forecast Lab, because it didn't pass its
[final test](../publisher/README.md#evaluating-the-models). It is the schedule-load model with three changes to how teams are
rated:

- **Each team starts from last season.** The other models start every team as average. Here
  a team starts from the square root of last season's rating, which keeps about half of its
  edge. A team that didn't play last season starts as average.
- **That start counts for 6 matches,** where the other models count 8 matches as an average
  team. Last season's own rating has 4.
- **Goals count for 20% of a rating,** and non-penalty xG for 80%. Penalties are left out
  of both.

```text
form   = 0.8 * npxG / league npxG + 0.2 * npG / league npG    (each match, each side)
last   = (sum of last season's form + 4) / (matches + 4)
rating = (sum of this season's form + 6 * sqrt(last)) / (matches + 6)
```

**Final test,** run once, on December 25, 2026. It needed better points CRPS in at least
five of the six seasons, and was better in four: 2016, 2018, 2025, and 2026, but not 2021
or 2023. So the default stays, though it met the rest of the rule.

| Score | Default | Carried over |
| --- | ---: | ---: |
| Points CRPS | 3.115 | 3.044 |
| Playoff Brier | 0.1196 | 0.1146 |
| Shield Brier | 0.0421 | 0.0436 |
| Position RPS | 0.0950 | 0.0937 |
| Match log loss | 1.0286 | 1.0250 |

A changed version would need seasons that nobody has looked at, and 2027 is the first.

**Development,** against the default in 2017, 2019, 2022, and 2024:

| Score | Default | Carried over | Change |
| --- | ---: | ---: | ---: |
| Points CRPS | 3.400 | 3.161 | −7% |
| Playoff Brier | 0.1095 | 0.1050 | −4% |
| Shield Brier | 0.0505 | 0.0444 | −12% |
| Position RPS | 0.0902 | 0.0852 | −6% |
| Match log loss | 1.0119 | 1.0047 | −0.7% |

Points CRPS was better in each of the four seasons, by about four times as much as in the
final test. That is what choosing among about 100 variants on four seasons does.

What was tried on the same seasons and left out:

- **Shots, quality chances (0.15 xG or more), and xG per shot.** With xG and goals already
  counted, none made both matches and tables better. Neither did shots on target or how
  well shots were placed.
- **Adjusting ratings for the opponents faced,** which made matches worse and tables
  only partly better.
- **Weighting xG by the score at the time,** discounting older matches, more or fewer draws,
  and starting a new team below average. None clearly helped.
- **Making favorites stronger still.** It helped a little, mostly late in the season, but it
  is one more constant to fit to four seasons.
- **Treating ratings as uncertain when playing out seasons.** Points got better by 2%, and
  places, Playoffs, and Shield got worse.

### Not selected: week-to-week rating

`xg-poisson-week-to-week-v1` isn't in Forecast Lab, because it didn't pass its
[final test](../publisher/README.md#evaluating-the-models). It gives each team one rating,
in goals a match, instead of an attack and a defense:

- **Each match moves both teams' ratings** by how much the margin differed from what the
  ratings said. A margin is 80% npxG and 20% goals without penalties, so whom a team played counts.
- **Ratings grow less certain between matches,** so recent matches move them more. This is
  a Kalman filter: a rating may start 0.5 goals from the truth, drifts by 0.12 a week, and a
  match's margin is off by 1.15.
- **A team keeps half of its rating** from one season to the next. A new team starts at 0.

```text
lambda_home = league_home * exp(0.9 * (rating_home - rating_away) / 2)
lambda_away = league_away * exp(0.9 * (rating_away - rating_home) / 2)
```

The schedule-load adjustment and the bounds are the default's.

**Final test,** run once, on December 25, 2026. It needed better points CRPS in at least
five of the six seasons, and was better in three: 2016, 2018, and 2026. It was level in 2025
(worse by 0.004) and worse in 2021 and 2023, as the carried-over model was. It was also worse
at the Shield by 0.0023, over the limit of 0.002. So the default stays.

| Score | Default | Carried over | Week to week |
| --- | ---: | ---: | ---: |
| Points CRPS | 3.115 | 3.044 | 3.044 |
| Playoff Brier | 0.1196 | 0.1146 | 0.1173 |
| Shield Brier | 0.0421 | 0.0436 | 0.0444 |
| Position RPS | 0.0950 | 0.0937 | 0.0953 |
| Match log loss | 1.0286 | 1.0250 | 1.0222 |

**Development,** in 2017, 2019, 2022, and 2024:

| Score | Default | Carried over | Week to week |
| --- | ---: | ---: | ---: |
| Points CRPS | 3.400 | 3.161 | 3.080 |
| Playoff Brier | 0.1095 | 0.1050 | 0.0998 |
| Shield Brier | 0.0505 | 0.0444 | 0.0453 |
| Position RPS | 0.0902 | 0.0852 | 0.0843 |
| Match log loss | 1.0119 | 1.0047 | 0.9959 |

Points CRPS was better than the default's in each season, by 0.15, 0.53, 0.20, and 0.40.
Most of the gain in match log loss is from 2024. The gain in points was more than
four times what the final test found: this was the pick of about 160 variants on four
seasons. Every rating of this kind that was tried beat the default on them, by 0.16 to 0.37,
even with constants learned only from the seasons before. So four seasons that agree
aren't enough to go by.

What else was tried in this round, on the same seasons, as the change in points CRPS from
the default (3.31 in the quicker program that compared them, so compare them only with each
other). There, the carried-over model got −0.25 and this one −0.32.

| Idea | Points CRPS | What happened |
| --- | ---: | --- |
| Elo, from xG margins | −0.29 | Nearly as good, and the best at Playoff places |
| Elo, from results alone | +0.12 | Worse than the default |
| Two or three past seasons | −0.21 | Worse than one |
| Forecasting final points directly | −0.22 at best | Worse than playing out matches |
| Logistic regression, on 25 facts | −0.11 at best | Too little history to learn from |
| Random forest, extra trees | −0.12, −0.05 | The same, and worse at matches |
| Boosted trees, neural net, Gaussian process | −0.14, −0.04, −0.09 | The same; the first two were much worse at matches |
| Blending the carried-over model, this kind of rating, and Elo | −0.31 | No better than the rating alone |
| Adding shots to the margin (30%) | −0.35 | Slightly better, but needs shots for every season |
| Playing out seasons with uncertain ratings | −0.39 | Better points, no better places, and a bigger change to the engine |
| ASA's expected points | −0.33 | No change |
| xG only while the match is close | −0.24 | Worse |
| Each team's own home advantage | −0.31 | No gain |
| Counting last season's playoffs (carried over) | −0.25 | No change |

Travel, time zones, altitude, kickoff hour, winning streaks, finishing, and goalkeeping were checked
against what the carried-over model got wrong in each match, and none clearly explained
it. Teams back from two weeks off did a little worse than expected, but only 35 matches
had just one such team.

### Not selected: models from player data

On December 25, 2026, about 50 models used minutes, xG, expected assists, and goals added (G+)
from ASA for each player and match. None clearly beat the week-to-week rating, so none
was added or given a final test. A player's worth was G+ above average for the position, a
match, shrunk toward 0. A team's was that of the players it had used lately.

Changes from the default on the development seasons, from the quicker program:

| Idea | Match log loss | Points CRPS |
| --- | ---: | ---: |
| Week-to-week rating, without players | −0.016 | −0.32 |
| The same, plus the worth of recent lineups | −0.017 | −0.32 |
| The same, keeping less of a rating when fewer players returned | −0.016 | −0.32 |
| The same, with G+ as 30% to 100% of a match's margin | −0.014 to +0.005 | −0.28 to 0.00 |
| Player ratings alone | +0.013 at best | +0.03 at best |
| Each player's effect on xG margins (plus-minus) | −0.012 at best | −0.32 at best |
| Carried-over model | −0.007 | −0.25 |
| The same, plus whether recent lineups were better than the season's | −0.014 | −0.26 |

- **Recent lineups do say something:** a team that has lately played better players than its
  season's average does better than the default and the carried-over model expect. The
  week-to-week rating already picks that up from results.
- **The lineup on the day says much more.** Knowing who played took match log loss from
  0.996 to 0.986 (−0.010 ± 0.004), and it was better in all four seasons. ASA has lineups only
  after a match, so this would need another source, and could only help on the day.
- **Knowing each team's average lineup from the first day** hardly helped tables: −0.34.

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

The publisher fits the selected model once, which reduces every remaining match to the
goals each side is expected to score, and every possible playoff pairing to the
home side's chance to advance. It gives those numbers, the results so far and
the bracket to the [season engine](../engine/README.md), which plays the season. The engine lists the chance of every score
in each remaining match once. Each iteration then:

1. retains all completed results;
2. samples one scoreline for every remaining match, honoring any fixed
   outcome;
3. calculates a full table using the 2026 official total-points ordering;
4. adds each team's points and finishing position to its aggregate; and
5. uses that table's seeds to play the configured playoff bracket and credits
   the winner with one Championship.

The official ordering uses points, goal difference, wins, goals scored,
head-to-head points, and head-to-head goals scored. If those accessible rules
cannot separate a tied group because ASA lacks disciplinary points, the
simulator gives each tied team an equal share of every position occupied by the
group. It therefore does not let a deterministic display fallback create a
spurious probability advantage.

The production default is 50,000 simulated seasons, which take about 0.15
seconds on the development Mac with half the season left. After the regular season, it
reuses the known final table and retains recorded playoff advancement, sampling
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
published, `host` in
[`bracket.rs`](../publisher/src/build/bracket.rs) compares its stadium ID with each finalist's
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
    A["Completed results"] --> D["One simulated season"]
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

Once the regular season's table is final, Forecast Lab moves to
`/seasons/{season}/playoffs/forecast`. The Playoffs menu includes Forecast lab;
the Regular Season menu drops it. Each model's Regular Season page redirects
temporarily (`307`) to the same model's page there. A scenario link's fragment goes
along, and the page refuses assumptions that don't fit the Playoffs.

Once the Playoffs are decided, a forecast would only show the settled result,
so both Forecast Labs retire: the Playoffs menu drops Forecast lab, and each
forecast URL redirects to its own stage page (see
[Decided stages](competitions-guide.md#decided-stages)). Past seasons redirect the
same way, and Forecast Lab's season picker leads there.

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
match, for example Quarterfinal 3: Washington Spirit advances, or Final: Washington
Spirit wins. Applying or
removing assumptions or resetting a scenario keeps the selected Table, Heatmap
or Bracket view, which is a local choice and never part of the link. A page
load starts on Table. When Back restores a chosen match, Winner offers that match's
teams. Without JavaScript the baseline tables stay readable, and
scenarios need the script.

Scenarios choose a winner only for an upcoming slot with known participants,
from seeds or recorded advancement. Scenario values are
`p={slot-id}:{winner-id}:{participant-id}:{participant-id}`, with sorted
participant IDs, in the same `#` fragment as regular-season
scenarios. Including both participants detects a
changed opponent even if the selected winner remains. A recorded result also
makes the assumption stale. Assumptions cannot establish eligibility for a
later assumption. They affect Forecast Lab only, never public match outlooks.

Until the regular season's table is final, playoff matches that ASA has already listed
leave the regular-season forecast in place. The bracket and final
seeds supply the first pairings even before ASA publishes fixtures.
Until it does, the page explains that pairings follow
those seeds and that unpublished schedule details remain unknown. The page always links
to the bracket for published dates and venues. Partially published
fixtures are matched by participants, so source
publication order cannot move a match into another round.

Only completed (`FullTime`) playoff results with valid scores establish winners.
Unequal final scores include extra time; a tied score needs an explicit shootout
flag and paired, non-negative, unequal penalty tallies. Recorded winners advance
without resampling that match. Eliminated teams show exactly `0%`, and a
confirmed champion shows `100%`. A zero count from finite simulation alone is
still displayed as `<0.1%`.

If ASA's last answer about the Playoffs couldn't be used, odds are withheld too, because
published advancement may be newer than ours. Unknown or in-progress statuses,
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
A partial inventory of otherwise valid upcoming or completed playoff matches
can still be used; unpublished slots are simulated only when there is no source
conflict or unresolved result.

The random seed includes the seeds, and recorded slot participants and
winners (not visitor-assumed scenario winners)
([`playoffs_lab.rs`](../publisher/src/build/playoffs_lab.rs)). Every slot consumes one random draw
even when its winner is assumed, so assuming one match's winner leaves unrelated
matches on the same random stream.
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
assumptions. After Back, both selectors name the models that the page shows, not the
last ones chosen.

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
[clinching](clinching-logic-guide.md), a proved playoff elimination, or a points-only
elimination where enough teams already have more points than the team can
still reach. Playoff elimination also settles the top-four, Shield, and
Championship columns at `0%`. These proofs come from the real season, so they
still hold after fixing remaining results in a scenario.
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
`…/forecast/{model-id}` any other current model. The default model's ID
redirects there; an unknown one is "Page not found". A page can't read
its query, so no link a crawler can follow starts a calculation: guesses
get the baseline page.

**The scenario goes after `#`**:

```text
…/forecast/{model-id}#c={comparison-model-id}&p={game-id}:{h|d|a}&p=...
```

- `c` is optional, must be a different supported model, and selects a
  comparison.
- Each `p` fixes one remaining match, at most 12.

**Forecast Lab scenarios are calculated in the visitor's browser.** Regular-season
and playoff Forecast Lab pages link three files: the season engine, the stage's
data file, and [`scenario-worker.js`](../publisher/static/scenario-worker.js),
which feeds one to the other off the page's main thread. The data file,
`…/forecast/data/lab.json`, has what the engine needs for that stage:
for the regular season, the teams, matches, and what each model expects of every
remaining match; for the playoffs, the bracket, certified seeds, recorded
playoff matches, and each model's pairing advance chances. The browser fetches
all three the first time a visitor uses the scenario controls or opens a
scenario link. The engine returns the HTML of the page's scenario root
(`data-scenario-root`), and the script swaps it in. The publisher draws the
page from the same data file with the same engine, so the baseline and scenarios
use the same rendering code. An open page keeps the data file it linked, whose name has
a hash, so its scenarios match its baseline even after a new result.

The fragment uses one canonical spelling — keys sorted, `p` values sorted by
match or slot ID, and one way of escaping — so each scenario has one link. The
page shows its baseline until the worker answers. Apply scenario, Remove, Reset
and the comparison select are buttons that change the fragment and add a
history entry. Back and Forward replay it, and the model select opens the other
model's page with the fragment.

The engine refuses invalid or stale scenarios before simulating:

- malformed, duplicate, unknown or over-limit scenarios;
- stale scenarios where an assumption names a match that has since completed,
  been removed or changed. The page keeps its baseline, shows the reason and
  offers **Clear assumptions**, which keeps the comparison, or **Clear scenario**
  when the scenario is only a comparison.

If the browser can't run the engine or fetch a file, the page keeps its
baseline, says it couldn't calculate the scenario, and offers **Try again** and
**Clear scenario**, which returns to the plain page without another
calculation.

Version-1 and `?v=2&m=…` links are no longer read. The team selector is only a
presentation filter and is never part of the scenario.

The random seed is the first eight bytes of a SHA-256 hash of what the simulation
is given: the model ID, each match's ID and teams with its score or the goals the
model expects, and each team's chance to advance against each other one. New xG or
a moved kickoff changes the seed only of the models that count it, through the goals
they expect. Display names and refresh times do not affect the seed. Fixed results don't either: every scenario plays the same random seasons
as the baseline, so a difference between them comes from the fixed results and
not from chance.

A link preserves model choices and assumptions, **not** a historical source
snapshot. It always uses the page's current data. When a match later
completes or disappears, an assumption that names it becomes stale, and the
page says so rather than silently reinterpreting it.

## Match page

`/seasons/{season}/{stage}/matches/{id}` exists for every published
Regular Season and Playoffs match, and for no other competition. On the Matches page, a row's score (or "vs") links to it, and a
stretched link makes the whole row clickable. Its accessible name starts with
the visible text, for example "2–1: Portland Thorns FC vs NC Courage, match
details". A bracket slot links the same way from its round label, but only
once ASA has published its fixture; expected pairings stay unlinked.

**As of kickoff.** Everything on the page comes from matches completed before
kickoff. For a completed target, the target and every completed match
kicking off at or after it are treated as unplayed before the model is fitted
and ranks are counted. An upcoming target keeps every
completed result, so its odds equal the Matches page's outlook. Playoff matches use
the whole regular season, as the playoff outlooks do. A rebuilt prediction for
a past match can differ from what the Matches page showed before kickoff if ASA has
since revised xG or the default model has changed.

The page of a match to come has three sections, in the order a reader asks: who's favored,
how the teams rank, and how the model gets its number. A finished match's page has what
happened first: the result, then how the match went. What was predicted is all in one section
below them, "Before kickoff", with the ranks and the model's factors. The
model's per-side scoring rate is called **predicted goals** everywhere, so
"expected goals" keeps meaning xG.

**Match card.** A larger version of the Matches row: home team, then the
score (or "vs"), then away team, with logos. Below the score, as on Matches,
are xG and npxG (npxG only when a penalty carried xG), then shots, xG per shot and
quality chances, each line written home value, label, away value (the same lines as
Matches, which leaves out the three about shots) so the stack stays centered. On
phones the lines go below the teams and score, where they have the card's width. Extra-time and shootout tags are right under the score.

A finished match's card has a sentence about what its score alone doesn't tell, if there is
anything ([`timeline.rs`](../publisher/src/build/timeline.rs)): that a side came back to win
or draw, or came from two or more down to level and then lost; that the goal that decided it
came in stoppage time or extra time; that the winner had the lower xG, by 0.25 or more; and who
won a shootout.

The card of a match to come has the predicted goals under "vs", and the default model's
outlook bar at the bottom; playoff cards show each side's
advance chance under its name. The bar has the timeline's colors for the two sides, and not
those of the Matches page. The line above the card gives the kickoff,
the playoff round and, for the final, its actual venue ("Neutral venue" or
"At Washington Spirit's stadium"), and on regular-season
pages any team on short rest (its elapsed days since its last match) or
playing a third match in nine days.

**Shots.** xG per shot is the match xG on the line above divided by the team's shots,
not the shots' own xG added up ([why they differ](asa-source-data.md#shots-nwslgamesshots)).
A quality chance is a shot worth 0.15 xG or more, which a note in the card says. From
2016 to 2026 those were 19% of regular-season shots and 60% of the goals scored from
shots: 30% went in, against 5% of the rest. Penalties count, and own goals don't. A match
without shots, or whose shots no longer give its score, shows none of the three lines.

**Timeline (finished matches).** One chart and a table of the goals
([`timeline.rs`](../publisher/src/build/timeline.rs)), from the match's shots, so a match
without the three lines about shots has no timeline either. The table names who scored each
goal, and who set it up. A radio group chooses the chart and the table's columns, with CSS
alone, so it works without JavaScript:

- **Goals** (first): the lead, with the home side's above zero and the away side's below.
- **xG** (first if there were no goals): a dot for each shot, larger and with the score for a
  goal, on a line of each side's shots' xG added up, which can be more than the match xG in the card
  ([why](asa-source-data.md#shots-nwslgamesshots)).
- **Win chance**: each result's chance, from the default model's predicted goals before
  kickoff, the score, and the share of a match's goals that usually come after that
  minute. More are scored late, so it isn't the share of minutes left. It doesn't use shots,
  red cards, or substitutions, so it is in whole percents. In the Playoffs it is each
  side's **chance to advance**, or to win the title in the final, which starts at the outlook's. Extra time counts as a third
  of a match, and a shootout is only the last jump, to its result. In the final, it uses the
  actual venue, and says so.

  Over the 1,320 regular-season matches that had shots on December 24, 2026, it was close
  to what happened: results given 70–80% at the 60th minute came true 75% of the time, and
  those given 90% or more, 96%.

Times are as matches are reported: the first minute is 1′, and 90+4′ is in stoppage time.
Stoppage time has its own width on the chart. ASA doesn't give an own goal's time, only the
shots before and after it, so the table gives both, and the charts slope between them with
a hollow mark halfway. The table lists it by the side that it counted for, as "Own goal", with
the team that scored it below. ASA doesn't say which player did.

**Before kickoff (finished matches).** The predicted goals, the chances to advance in the
Playoffs (in the final, to win the title), the outlook bar, the season ranks, and how the model gets there. The section is
left out if there is neither an outlook nor ranks.

**Venue (Championship only).** Above the card, or at the top of "Before kickoff" once the
match is finished, a plain
radio group labeled "Venue" offers Neutral, each team's code with "home", and
marks the actual venue "(actual)". It stays a radio group, with the chosen
radio and its border in ink. It is a page-level what-if, so it sits
above everything it changes: the outlook, advance chances, predicted goals and
the model's venue rows. The page renders all three venues' sections
(`data-venue-variant`) and shows the actual venue's; choosing another shows
its section and records `#venue=neutral|home|away` (oriented like the page),
so a shared link opens on it. A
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

**How the model gets there.** Open for a match to come, and folded up for a finished one.
It is for the default model only, with no picker. A one-line formula precedes one table per side listing the factors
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

**Links.** Each team has links to its previous and next match in the same stage, and to
its season in Explore's Match by match. A "Head to head history" link opens Explore's Head
to head with the pair selected.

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

- [`engine/src/forecast_models.rs`](../engine/src/forecast_models.rs) has the six models
  and the default, fits them, and breaks a match's expected goals into factors.
  [`schedule_load.rs`](../engine/src/schedule_load.rs) works out recovery and load.
- [`publisher/src/build/forecasts.rs`](../publisher/src/build/forecasts.rs) gives a
  model its season from the records, and creates the deterministic seed.
- [`engine/src/forecast`](../engine/src/forecast) plays the seasons: it samples
  scores, ranks the table, splits unresolved ties, plays the bracket, and adds
  everything up. Its table rules are a second copy of those in
  [`standings.rs`](../engine/src/standings.rs), which ranks real
  results; a test holds the two together.
- [`forecast_lab.rs`](../publisher/src/build/forecast_lab.rs) and
  [`playoffs_lab.rs`](../publisher/src/build/playoffs_lab.rs) in the publisher
  write the regular-season and playoff data files, and have the engine
  draw each page from them.
  [`baseline.rs`](../publisher/src/build/baseline.rs) runs the default model's forecast
  for clinching outlooks and Explore.
- [`engine/src/forecast_lab`](../engine/src/forecast_lab),
  [`engine/src/playoffs_forecast`](../engine/src/playoffs_forecast), and
  [`engine/templates`](../engine/templates) read a scenario and draw the
  regular-season and playoff pages' contents.
- [`match_page.rs`](../publisher/src/build/match_page.rs) builds the
  match page's factor breakdown and as-of-kickoff ranks.

Behavior-level examples live in the tests beside that code, the
[engine's tests](../engine/README.md#tests), and
[`publisher/tests/forecasts.rs`](../publisher/tests/forecasts.rs).

### By match

Beside Table, Heatmap and Bracket, the playoff forecast offers a conditional
view. It is omitted while championship odds are withheld.

**By match** answers "who do I want to win?". Each unplayed match whose
participants are already known (seed-derived or recorded) gets a table of every
surviving team's chances now and if each side advances. A column is exactly the
forecast the Scenario form would produce for that winner, so it includes any
assumptions already applied; matches with an assumption are omitted. Each
outcome's heading shows the chance that side advances. A team that would be
eliminated reads `Out`. The engine runs the forecast twice more per eligible match, for
the page and for each scenario.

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

Match outlooks share the models' chances and draw rule with the simulator.
A neutral final averages both home assignments, including each assignment's
advance chance. A final at a finalist's usual stadium is not neutral: the
simulator then gives that side the venue effect instead of the average. Hypothetical slot winners are separate from recorded results;
only seed-derived or recorded participants permit a scenario, and a recorded
result invalidates it. Like regular-season fixed results, assumed winners do
not change the random seed, so every playoff scenario plays the same random
brackets as the baseline.
