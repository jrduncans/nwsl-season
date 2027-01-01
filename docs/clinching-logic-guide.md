# How clinching works

This is the guide to the **current** qualification and clinching-scenario
implementation. It is deliberately layered: start with the short version, then
follow the proof flow or the implementation details as needed.

## The short version

For any season outcome with a top-`K` place threshold, a team has **clinched** only when
there is no feasible way for `K` other teams to finish ahead of it. The system
is deliberately conservative:

- `clinched` means the guarantee has been proved.
- `not_clinched` means the solver found a feasible completion that can keep
  the team below the threshold. It does **not** mean the team has been eliminated.
- `unresolved` means the system cannot honestly settle the answer from the
  available data and an outcome-only points proof.

The clinching-scenarios page separately publishes a playoff-elimination scenario
when it has a stronger proof: eight opponents already have strictly more
points than the target can reach even by winning every remaining match. This
is not inferred from `not_clinched`, standings position, or a tiebreak.

The current 2026 regular-season rules are configuration, not solver constants:
16 teams, 30 matches per team, with Shield (top 1), home playoff game (top 4), and
playoffs (top 8). A stronger guarantee implies each weaker one: Shield →
home playoff game → playoffs. A team that secures a home playoff game normally
hosts the opening playoff match, but venue availability means hosting itself is not an unconditional
qualification guarantee.

```mermaid
flowchart TD
    A["A complete season of matches"] --> B["Qualification proof for every team and season outcome"]
    B --> C{"What can the points model prove?"}
    C -->|A blocking finish exists| D["not_clinched"]
    C -->|No K opponents can even tie| E["clinched"]
    C -->|Only a points tie can block| F["unresolved: score or disciplinary tiebreak"]
    E --> G["Show the strongest one as a standings badge"]
    D --> H["Calculate optional no-help winning path"]
    B --> I["Search next selected match slate"]
    I --> J["Publish only score-independent clinching conditions"]
    B --> K["With two or fewer matchdays left, answer for the rest of the season"]
    K --> L["One line per own result, tiebreaks included"]
```

The key idea is that the solver gives the target its **worst** remaining results
(losses) before evaluating its rivals. If the target is still guaranteed a
top-`K` finish from that pessimistic frontier, it is clinched.

## What must be true before a proof runs

The publisher works every answer out from the match records each time it builds the
site ([`clinching.rs`](../publisher/src/build/clinching.rs)), and stores none of them.
It first checks that:

- the match inventory has the expected teams and matches, and every
  participant has the configured number of matches; and
- every match is either completed with both scores or `PreMatch` with neither
  score.

If any check fails, every status is `unresolved` with
`incomplete_schedule`; the site does not quietly substitute a partial-table
answer. An abandoned match also leaves the next slate without answers, and the
clinching page says that there are no answers about the next matchday, and why.

Points that the league took from a team, which the catalog has, come off its total before
any proof. So a team is never said to have clinched with points it no longer has, nor a
rival to be out because of them.

The standings table
shows a teal badge for proved clinches and a red × marker (with a standings
key) only for a separately proved, points-only playoff elimination;
`not_clinched` alone never produces an elimination indicator.

## Status proof: the mental model

Let `F` be the target team's final points after:

1. applying completed scores; and
2. making the target lose every remaining match.

All remaining matches not involving the target are then the solver's
decisions. This is valid because any better target outcome can only make a
clinching proof easier. The solver asks two related questions about the target's
pessimistic frontier `F`:

- Can at least `K` opponents finish with **more than `F`** points?
- If not, can at least `K` opponents finish with **at least `F`** points?

```mermaid
flowchart TD
    A["Prepare pessimistic target frontier F"] --> B{"K opponents already have more than F?"}
    B -->|Yes| C["not_clinched: cheap bound"]
    B -->|No| D{"Fewer than K opponents can individually reach F?"}
    D -->|Yes| E["clinched: cheap bound"]
    D -->|No| H["Exact search: can K opponents reach F plus 1?"]
    H -->|Yes| I["not_clinched: points optimization"]
    H -->|No| J["Exact search: can K opponents reach F?"]
    J -->|No| K["clinched: points optimization"]
    J -->|Yes| L["unresolved: a tie may require score tiebreaks"]
```

### Why two thresholds matter

The strict query, `F + 1`, identifies a points-only way to deny the target.
One feasible assignment is enough to prove `not_clinched`.

If no `K` opponents can finish strictly above `F`, the target cannot be
denied on points alone. The level query, `F`, distinguishes the remaining
cases:

| Result of the level query | Meaning |
| --- | --- |
| Fewer than `K` opponents can reach `F` | Even a tiebreak cannot put `K` teams ahead; the team is `clinched`. |
| `K` opponents can reach `F` | A score-based or unavailable tiebreak might matter, so the status is `unresolved`, not a premature clinch. |

This is why a team may look safe in the table but not receive a clinched badge:
the system refuses to turn an unproved goal-difference, head-to-head, or
disciplinary tiebreak outcome into a mathematical claim.

## How the season engine answers

The proofs run in the [season engine](../engine/README.md): Rust code compiled
to WebAssembly for browsers and used as a library by the publisher. The publisher
checks the season, asks the engine, and words the pages. For status and next-slate
proofs the engine sees teams and matches by number, and points only.

### The group question

Individual maximum points are a useful screen, but they are not a proof: two
rivals playing each other cannot both receive three points from that match.
Every question above becomes one that keeps this coupling: *can `K` of these
rivals all stay within their budgets?*

- For a rival to **reach** a total, its budget is the points it can still drop.
- For a rival to **stay below** one, its budget is the points it can still gain.

A match against a team outside the group costs nothing, since its result can
simply favor the group. Only matches between two chosen teams cost something.
The search ([`group.rs`](../engine/src/clinching/group.rs)) leaves teams out of
the group until it fits. It stops early when

- a team has no matches against the others, or a budget that covers all of
  them, so it always fits;
- the group could not pay even if its teams pooled their budgets; or
- the same teams with the same budgets came up before.

For a group whose teams all look affordable alone,
[`share.rs`](../engine/src/clinching/share.rs) decides whether they are together.
It treats each match as two halves to share out: a loss costs a team both, a
draw one. Without budgets that is a flow problem, quick to solve. It then passes
halves along chains of teams until every team is within its budget, and tries
each result of one disputed match if that isn't enough.

### The step limit

The engine counts its steps and gives up on a season outcome after 50 million.
There is no time limit, so every machine gives the same answer. The
hardest question in the 2026 season takes under half a million
steps. The limit can matter for a slate of more than about 14 matches; a
matchday has eight. A status that reaches it fails the build, so the site stays as it
was. A slate search that does keeps what was already settled, and the page says
"Scenario search was incomplete."

## Tiebreaks and the completed-season exception

While matches remain, the live proof uses points only. A level-points blocking
completion is reported as `unproved_score_tiebreak`; it is not simulated using
an arbitrary score cap.

When there are no pending matches, the system calculates the official
total-points table from actual scores. Its available ordering is points, goal
difference, wins, goals scored, head-to-head points, and head-to-head goals
scored. If a final tie still reaches least disciplinary points, which is not in
our data, the system compares the tied group's best and worst possible ranks
with each season outcome's place threshold. A tie wholly above or below the
threshold is decisive; only a tie that crosses the threshold is `unresolved` with
`missing_disciplinary_rule`. The deterministic display order used as a final
fallback is never used as an official clinching proof.

## Reading a qualification result

Every result carries the team, season outcome, top-`K` value, status, method,
reason, point-count evidence, and no-help scenario.

| Method | Interpretation |
| --- | --- |
| `cheap_bound` | A linear points bound decided the answer without exact search. |
| `points_optimization` | The exact search found enough rivals that can finish ahead, or proved that too few can even finish level. |
| `accessible_tiebreak` | A completed season was settled from actual scores using the available official table rules. |
| `unproved_score_tiebreak` | A level-points completion exists, but future score tiebreaks were not proved. |
| `missing_disciplinary_rule` | A completed-table tie needs disciplinary points that are unavailable. |
| `incomplete_schedule` | The season's matches were incomplete, or one was abandoned. |

`ahead` and `level` record either exact counts or safe
lower/upper bounds, depending on the proof path.

## No-help scenarios

For a `not_clinched` result, the build also asks: *Can this team guarantee the
season outcome by winning its own next matches, regardless of every other result?*

The engine takes the target's remaining matches in kickoff order and finds the
fewest it must win, losing the rest. It does **not** claim that any arbitrary number of
wins is enough: the named matches, including their opponents, are part of the
proof.

| No-help state | Meaning |
| --- | --- |
| `guaranteed` | Winning the listed chronological prefix clinches the season outcome without outside help. |
| `impossible` | Even winning every remaining target match cannot guarantee it. |
| `unresolved` | Winning every remaining match would leave it to a tiebreak. |
| `not_applicable` | The team had already clinched, or its status is unresolved. |

## Next-slate clinching scenarios

The scenario feature answers a different question: *Which upcoming results are
sufficient for a clinch by this slate's cutoff?* It never replaces the normal
season-long status proof.

The slate is explicit. The system uses the next matchday when its data is
reliable; otherwise, such as when a match has been moved into another matchday, it is
the pending matches in the 120-hour window starting with the next kickoff. A
[postponed match](standings-and-schedule-guide.md) without a new date is left out, unless
only such matches are left. Every usable slate is searched, except on
[decision day](#decision-day).

The engine ([`matchday.rs`](../engine/src/clinching/matchday.rs)) decides the
slate's matches one at a time. After each result it asks the group question with
everything else going for the team, then against it. If the answer is the same
either way, the matches still undecided don't matter, and it goes no deeper.
Equal situations are worked out once.

The answers form a decision diagram
([`results.rs`](../engine/src/clinching/results.rs)): a node for each match, with
a branch for each result, and equal parts stored once. The engine reads every
**widest** scenario from it: one that would stop being true if it allowed any
other result.

```mermaid
flowchart TD
    A["The team's status now"] --> B{"Settled?"}
    B -->|Clinched| C["already_clinched: do not search"]
    B -->|Data or compute unresolved| D["unresolved scenario with limitation"]
    B -->|Score-tiebreak unresolved| E["Define and validate next slate"]
    B -->|Not clinched| E["Define and validate next slate"]
    E --> F{"Slate usable?"}
    F -->|No| D
    F -->|Decision day| S["Prove only who is already eliminated"]
    F -->|Yes| G["Decide one match"]
    G --> H{"Every completion clinches, or every one eliminates?"}
    H -->|Yes| I["Settled: go no deeper"]
    H -->|No| J{"Can any completion still settle something?"}
    J -->|No| I
    J -->|Yes, and matches remain| G
    J -->|Only with a tiebreak| P["Count as tiebreak-dependent"]
    I --> Q["Read every widest scenario from the diagram"]
    P --> Q
    Q --> R["Give scenarios, or tiebreak-dependent / cannot-clinch state"]
```

A scenario holds for **every** combination of slate results it allows, whatever
follows the slate and however ties would break. That permits honest phrases such as “does not win” while withholding
conditions that depend on goal margin or unavailable disciplinary data.

| Scenario state | Meaning |
| --- | --- |
| `already_clinched` | The baseline already proved the season outcome. |
| `can_clinch` | At least one score-independent, sufficient outcome-only scenario was certified. |
| `cannot_clinch` | All complete slate outcomes were definitively non-clinching. |
| `tiebreak_dependent` | A possible clinch may depend on scores or unavailable tiebreak data; no outcome-only scenario is published. |
| `unresolved` | The baseline, slate data, or step limit prevented a conclusive search, or [decision day](#decision-day) needs none. |

When some combinations of a `can_clinch` result depend on tiebreaks, the
scenarios remain valid but may not cover every way to clinch. The result
says so in its `limitation`.

### Decision day

When the slate is the whole rest of the season (`Matchday::decision_day`), the page
[works out its own answers](#one-line-per-own-result), tiebreaks included. The engine
is then asked only which teams are already eliminated, with both proofs, including the
one from [matches still to play](#playoff-elimination-scenarios). The standings,
the forecast and the clinching page's teams use that. Every other open outcome is
`unresolved`.

### Scenario presentation

What the page holds depends on how far along the season is:

| Stage | Clinching page | Team's page |
| --- | --- | --- |
| No team has clinched or been eliminated, or can be this matchday | "Clinch without help": what each team clinches by winning matches of its own | None, and no control |
| From then on | This matchday's scenarios only | The chance of each season outcome, and the wins that clinch it |
| Two or fewer matchdays left | The same | [Full scenarios and possible finishes](#one-line-per-own-result) |

Clinching and elimination are permanent, so the second stage normally lasts. It
gives way to the first only when a team's chance passes, no team has clinched
or been eliminated, and none can on the next matchday. The control, **This
matchday | Team finishes**, opens the team first in the table. The team page
before full scenarios ([`clinching_outlook.rs`](../publisher/src/build/clinching_outlook.rs))
takes its chances from the forecast's own baseline, so the two agree.

The matchday list ([`clinching_page.rs`](../publisher/src/build/clinching_page.rs))
is in table order under the slate's local dates ("Oct 23–25"). Each entry holds
everything about its team: a badge for its highest clinched outcome, which
implies the lower ones, then what the matchday can settle, clinching before
elimination. Teams are listed when they have clinched something or the matchday
can settle something for them; the teams already eliminated follow in one line.
Only when the matchday settles nothing for any team does a sentence say so, and
not if a scenario search stopped early. The matches themselves are on the
Matches page.

Clinching and elimination rows
([`clinching_words.rs`](../publisher/src/build/clinching_words.rs)) list
everything an own result needs. One matchday has few enough combinations for
that, so unlike a [team's page](#one-line-per-own-result) there is no limit on
rivals and no forecast chance:

| What else it needs | Row |
| --- | --- |
| Nothing | "✓ Clinches" or "× Eliminated" |
| One list of other results | "Clinches if", with "all of", "any of" or "at least 2 of" |
| Lists within a list | "Eliminated if any of: SEA wins vs BOS, and at least 2 of: …" |
| More than twelve combinations that make no one list | "Depends on 7 other matches", then those matches: "LA vs SEA, SD vs KC, …" |

The last row is rare: six results over the last six matchdays of 2024 through
2026, each with 108 to 1,836 combinations. A list is checked against every combination of results, so it
is exact, and it joins overlapping conditions: "SEA wins, or SEA doesn't and KC
wins" is "any of: SEA wins, KC wins".

Each entry starts under a heavy rule, headed by the team's crest and name. Each
outcome is a small uppercase label, teal for clinching and red for elimination.
Under it, each of the team's own results is a row: the result on the left, what
it settles on the right, stacked at 700px or less. The stylesheet draws the ✓
and × with empty alternative text, so the words carry the meaning.

Before a row is worded, the scenarios are grouped and shortened. Every
step keeps exactly the same set of match results:

- **Own results** are split so that no two rows overlap ("win" and "win or
  draw" become a win row and a draw row), then joined when what they need is the
  same: "Draw or lose", "One win and one loss", or "Earn 1+ points". With more
  than four relevant own matches, the original groups stay, to bound the work.
- **Other results** that differ only in one match merge: "ORL wins at SEA" or
  "SEA draws vs ORL" becomes "ORL wins or draws at SEA". Two matches of one team
  become a points total only when all nine combinations of them agree.
- **Covered conditions** go: a scenario that a weaker one includes is dropped,
  and a result another scenario already covers is removed from a longer one.
- **Shared conditions** are stated once, above what differs.

These steps stop at 256 scenarios, so the work is bounded.
Matches appear in kickoff order, ties broken by match ID, and team names and
crests come from IDs, never from parsed text. A match that isn't listed
can end any way.

If a search stopped early, the page says so. A no-help line opens to the matches the
team must win. One that needs matches beyond this matchday is only on the
first-stage page and the team's page ("Clinches by winning its next 3 matches
(vs CHI, vs LA, at WAS)"), and a one-match line is left out when a row already
says that win is enough.

`mise run test-engine-full` checks the proofs, and `mise run test-publisher` the words. Look
at desktop and 390px layouts, opening details, and keyboard access when changing the
presentation.

## One line per own result

The season engine's `clinching_team::draw` and `clinching_team::decisions` calculations
([`engine/src/clinching_team`](../engine/src/clinching_team), built on
[`engine/src/clinching_answers`](../engine/src/clinching_answers)) work out and
word the short answers once two or fewer matchdays are left
(`is_rest_of_season`): the distinct matchdays of the pending matches, or,
if one lacks a matchday, the most matches any team has left. They read a
season data file (`/seasons/{season}/{stage}/clinching/data/team.json`),
optional assumed results, the record scorelines, and a forecast of the same
matches for the chances. One team takes milliseconds. Two pages show them:

- **A team's page**, `/clinching/{team}`
  ([`clinching_team_page.rs`](../publisher/src/build/clinching_team_page.rs)), once two or fewer
  matchdays are left: every season outcome, then every exact finish still
  possible with its chance and three likeliest opponents. **Assume match
  results** recalculates all of it. A **Team** picker changes team and keeps
  assumed results.
- **Next matchday on decision day.** The matchday is then the rest of the season,
  so what can clinch on the day and what a team needs are the same question. Each
  contender's ways to clinch an open outcome, and to be eliminated, replace the
  matchday's scenarios. Both come from one `Complete` request, which has no
  limit on rivals and also answers what rules an outcome out (`Misses`), so
  every result and tiebreak is in one section or the other. The matchday's
  elimination scenarios count only points: a team that loses a tiebreak is
  missing from them. Earlier matchdays keep
  [next-slate scenarios](#next-slate-clinching-scenarios), which ask what is
  settled whatever happens in later matches.

When one match is left, results with the same answer share a row: "Win or draw".

For each season outcome (Shield, home playoff game, playoffs) there is one
answer for each of the team's own remaining results. Own results that earn the
same points share a line when their answers are the same: "Win one, draw one".
With three or more matches left, a shared line names each way to earn the points.

| Answer | Sentence |
| --- | --- |
| `yes` | "Clinches" |
| `no` | "Misses out", or "Only with a scoreline no match in our data has had" with an exception |
| `needs` | "Clinches if", with "all of", "any of" or "at least 2 of" one flat list of rivals |
| `many` | "3% chance; depends on results for 5 teams" |

### What a line needs

With the team's own results fixed, each rival either finishes behind it or
ahead of it, depending on the points the rival takes from its other matches. A
top-`K` outcome holds when at most `K − 1` teams finish ahead.

The calculation plays every combination of the remaining results and keeps each
distinct set of rivals that can finish behind the team together. It goes match
by match and forgets a rival's points once its matches are done, so rivals who
play each other stay coupled without listing millions of combinations. It then
looks for the smallest list of rivals, and one rule over them, that gives the
right answer in every one of those sets. Any rival left out therefore cannot
change the answer. For example, with two matchdays left in 2026 Kansas City
clinched a playoff spot with any one point: five rivals could each reach it, but
Portland and North Carolina played each other, so too few could do so together.

Each listed rival has one limit: the most points it may take. "And" and "or"
never mix in a line. With two matchdays left, if more than `MAX_ANSWER_RIVALS`
(three) rivals are needed, the line gives the chance and the number of teams that can change the answer.

### Tiebreaks in a line

When a rival could finish level on points, the calculation compares the two
teams with the full tiebreak order, over every possible score:

- **The order can't change:** the line says nothing.
- **One order takes a scoreline no past match has had:** the line assumes the
  other order and names the exception: "Exception: UTA wins by 12 or more". The
  exception appears only when that order would change the answer.
- **Either order could happen:** it becomes part of that rival's limit, as the
  margin it takes: "If POR wins at HOU, its margin and KC's add up to 6 or less".

The page does the arithmetic. `Tiebreak::gain` is the most the rival can gain in
goal difference with the team still ahead, so it already allows for who wins a
tie on goal difference. With the results fixed, so are the wins, the next
tiebreaker; only when those are level does goals scored decide. The words depend
on how many matches each team has left
([`tiebreaks.rs`](../engine/src/clinching_team/tiebreaks.rs)):

- **One each:** the margins of those matches ("UTA wins by at least as much as
  POR", "both matches are decided by one goal").
- **More:** the change in goal difference over them ("POR doesn't win both, or
  does but gains 6 or less on KC in goal difference").

If goals scored would decide when the two finish level on goal difference, that
exact margin is an exception too, named by the goals it would take when no team
has scored that many. Opening a row's exceptions shows the goal difference now
and what happens if the two finish level. A row with margins but no exception
has the same details under "Tiebreak details".

The record (`ScoreRecord`) is the biggest margin and the most goals by one team
in verified complete prior regular seasons and the current season so far: 6 and
7 before the last matchday of 2026. It limits each match on its own, so two
matches can add up to a 12-goal swing. Limiting two matches together was tried
and dropped: it listed only 2 more of 109 rows with two matchdays left. Without
verified seasons nothing is assumed.
With two or more exceptions over several matches, the summary names only the
teams and the opened details give each exception.
Exceptions only ever cover scores. Results are never assumed: an answer that is
merely very likely is a `needs` or `many`, not a `yes`.

If two or more rivals could finish level with the team through goals scored,
head-to-head could be among three teams, and no pair settles it.
Only goals that the results allow count: a team that has to win by 2 scores at
least twice, so it can't finish level with a rival that has no matches left and the
same goals now.
`Tiebreak::head_to_head` is then 0, as it is for a tie that only disciplinary
points could break, and the details say so.

The record counts seasons with complete verified inventories, valid scores, and
recorded kickoffs, listed in the
[competition guide](competitions-guide.md#verified-regular-season-inventories).
Awarded results count, without counting one twice that ASA supplies itself.

### Exact finishes

An exact finish needs exactly that many teams ahead, so a limit can also be the
fewest points a rival must take: "SD wins at BAY". It may list at most
`MAX_FINISH_RIVALS` (three) rivals. How to reach the finish is given only when every
own result that can reach it has such an answer; otherwise the finish has only
its chance and likely opponents. A partial list of ways is never published. With
two matchdays left most finishes have no conditions: 11 of 46 possible ones did
in 2026, and 22 of 34 on decision day. Own results that
reach a finish only through an exception are listed apart.

### Choosing the limits

The two limits are constants at the top of
[`clinching_answers.rs`](../engine/src/clinching_answers.rs). Both are three,
chosen by answering every team's page for the last two matchdays of 2024 through
2026:

| | Finishes that show how, limit of two | Limit of three |
| --- | --- | --- |
| Two matchdays left | 16 of 117 | 28 of 117 |
| Partway through that matchday | 26 of 107 | 36 of 107 |
| Decision day | 40 of 90 | 53 of 90 |

On decision day a higher limit adds nothing in those seasons: the other finishes
have no single list. For season outcomes with two matchdays left, 58 of the 121
lines that need help fit in three rivals and about 90 would fit in four. Most of
the added lines are four long conditions with a goal-difference clause each, so
they keep their chance instead.

### Assumed results

**Assume match results** is the forecast's [scenario builder](forecast-lab-guide.md#fixed-outcomes-are-conditional-scorelines)
([`forecast_builder.html`](../engine/templates/forecast_builder.html)), with the
same `p={game-id}:{h|d|a}` encoding after `#` and the same twelve-result limit.
The results fix those matches, leave their scores open, and run the same rules
again, with a forecast that assumes them too. The page lists them in kickoff
order, from the team's side when it plays ("KC wins vs WAS").

Each full clinching team page links the season's data file, `engine.wasm`, and
`scenario-worker.js`, and calculates assumed-result scenarios in the visitor's
browser. The page itself was drawn from the same data file with the same engine, so
both produce the same HTML. If browser execution fails, the page keeps its baseline
and says why.

### Likely opponents

Each possible finish lists its three likeliest first-round opponents. Each
simulated season records every team's seed, opponent, and own results, using the
catalog bracket's seed pairs. An
opponent's chance is its share of the runs with that finish. A chance under 0.5%
reads "<1%". In the browser, if the forecast fails, the page keeps its answers and
says the chances are missing.

### How the answers are tested

[`go_clinching_answers.rs`](../engine/tests/go_clinching_answers.rs) and
[`go_clinching_wording.rs`](../engine/tests/go_clinching_wording.rs) hold the answers
and their words to ones recorded from the Go code before it, across the 2026 season and
in small leagues that reach rare tiebreaks. They catch a change that nobody meant.

[`clinching_answers_brute_force.rs`](../engine/tests/clinching_answers_brute_force.rs)
shows whether the answers are right, so it covers a change that somebody did mean. It
works out what to expect from points and from the table that
[`standings.rs`](../engine/src/standings.rs) ranks, never from the code it checks:

- **Every combination of results:** all 3⁸ with one matchday left and all 3¹⁶ with
  two, for every team, in the 2026 season and with its scores dealt to different
  matches. Small leagues get the same check. Where teams finish level on points, an
  answer must hold for every order that some scoreline gives, except one it names as
  an exception. No score within the record may give an exception.
- **Every low scoreline:** small leagues finished with every score of up to two goals
  a team. This checks the margins and goals that a tiebreak names too.

`mise run test-engine-full` runs all of it, as a push and CI do, and
`mise run test-engine` a small version. Neither checks the chances, or the number of
teams that a `many` answer says matter.

Answers must be exact: what they say can happen has to happen in some combination.
"Can happen" is judged one rival at a time, by the test as by the calculation. When
each of two rivals could finish level with the team through goals scored, both take
it that head-to-head could be among three teams, even if no one scoreline leaves all
three level.

[`engine/src/clinching_team`](../engine/src/clinching_team) words the answers
and draws the team-page and Decision Day HTML, keeping team tokens separate
from text as the other views do. Two limits that leave one result of one match
become that result: "NC draws vs DEN".

## Playoff-elimination scenarios

Alongside positive clinching opportunities, the page can show that a team
**can be eliminated from the playoffs** during the same slate. The search uses
the target's best possible points ceiling: every still-unfixed target match is
treated as a win. It first counts opponents already strictly above that
ceiling. When that alone does not prove elimination, it asks whether any legal
completion of the other remaining matches can keep at least eight opponents
at or below the ceiling. If no such completion exists, future head-to-head
matches force an eighth opponent above it and the slate condition is certified.
This is the same [group question](#the-group-question), with budgets for staying
below a total.

This makes the claim independent of every score tiebreak. The feature still
withholds close cases in which a team could be eliminated only through goal
difference or unavailable tiebreak data; on decision day,
[the answers](#one-line-per-own-result) include those. A team satisfying either points-only
proof before the slate is displayed as already eliminated.

## Where to look in the code

- [`engine/src/clinching`](../engine/src/clinching) has the points-only proofs,
  [`engine/src/clinching_answers`](../engine/src/clinching_answers) has the
  rest-of-season one-line answers and tiebreak comparisons
  ([`solver.rs`](../engine/src/clinching_answers/solver.rs),
  [`tiebreak.rs`](../engine/src/clinching_answers/tiebreak.rs),
  [`season.rs`](../engine/src/clinching_answers/season.rs), and
  [`season_tiebreak.rs`](../engine/src/clinching_answers/season_tiebreak.rs)), and
  [`engine/src/clinching_team`](../engine/src/clinching_team) words the answers
  and renders clinching team pages and Decision Day rows with Askama templates.
- [`publisher/src/build/clinching.rs`](../publisher/src/build/clinching.rs) checks the
  season, turns it into the engine's requests, chooses the next slate, and reads the
  answers. It settles a completed season from the standings.
- [`clinching_page.rs`](../publisher/src/build/clinching_page.rs) draws the clinching
  page. [`clinching_scenarios.rs`](../publisher/src/build/clinching_scenarios.rs)
  shortens a team's scenarios and groups them by its own results, and
  [`clinching_words.rs`](../publisher/src/build/clinching_words.rs) words them.
- [`clinching_outlook.rs`](../publisher/src/build/clinching_outlook.rs) and
  [`clinching_team_page.rs`](../publisher/src/build/clinching_team_page.rs) draw a
  team's page before and during the last two matchdays.
  [`clinching_data.rs`](../publisher/src/build/clinching_data.rs) writes the data file
  that the engine draws the second from.
- [`publisher/static/scenario-worker.js`](../publisher/static/scenario-worker.js)
  runs `clinching_team` in the browser.

For behavior-level examples and guardrails, see the
[engine's tests](../engine/README.md#tests) and
[`publisher/tests/rebuild/clinching.rs`](../publisher/tests/rebuild/clinching.rs).
