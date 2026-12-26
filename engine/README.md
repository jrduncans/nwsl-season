# Season engine

Rust code for the season's clinching questions and forecasts. The
[publisher](../publisher/README.md) uses it as a library to draw pages. It is also
compiled to one WebAssembly file, which visitors' browsers run for the forecast and
clinching team-page scenarios, through
[scenario-worker.js](../publisher/static/scenario-worker.js).
[How clinching scenarios work](../docs/clinching-logic-guide.md) and
[How the forecast works](../docs/forecast-lab-guide.md) explain the methods. This
page covers the code. "Go" here is the server that the publisher replaced, whose
answers some tests compare with.

## Commands

| Command | What it does |
| --- | --- |
| `mise run build-engine` | Builds `publisher/engine.wasm` (gitignored), the file that the site serves |
| `mise run test-engine-full` | All of the tests below, in about 15 seconds. A push and CI run it |
| `mise run test-engine` | The same with fewer and smaller seasons, for a quicker answer while you work |

## Building the WebAssembly file

The publisher compiles `publisher/engine.wasm` in, so it can't be built before
`mise run build-engine`. It also needs the frontend assets from `mise run build-assets`
([publisher/README.md](../publisher/README.md#commands)). The `mise` tasks that need the
file run `build-engine` first, and it copies the file only when its bytes change, so an
unchanged engine doesn't rebuild the publisher. In CI, `test.yml` builds it once and
passes it to the jobs that need it.

## The interface

The file imports nothing: no clock, files, network, or random numbers. A forecast
request has a seed for the engine's own random numbers, so the same request gets
the same answer from the publisher and from a browser. The file exports its memory
and four functions.

| Export | Purpose |
| --- | --- |
| `alloc(length)` | Reserves memory for the next calculation's request and returns its address |
| `clinching_team()` | Clinching team page's scenario root as HTML, from a season's clinching data file, a team, assumed results, and an optional precomputed forecast |
| `forecast_lab()` | Regular-season forecast's page contents as HTML, from a season's data file, a scenario, and any forecasts already calculated |
| `playoffs_forecast()` | Playoffs forecast's page contents as HTML, from a season's playoff data file, a scenario, and any forecasts already calculated |

The publisher calls the rest as a library. Some of the code is only for it: the [forecast models](src/forecast_models.rs),
[schedule load](src/schedule_load.rs), [schedule difficulty](src/schedule_difficulty.rs),
and [standings](src/standings.rs).

Requests and responses are JSON. Shared league limits and match outcomes live
in [league.rs](src/league.rs), and shared scenario-page data types, query
links, and formatting helpers live in [web.rs](src/web.rs).
[season.rs](src/clinching/season.rs) defines the clinching request, [status.rs](src/clinching/status.rs) and
[matchday.rs](src/clinching/matchday.rs) the responses. For
rest-of-season clinching answers they are in
[clinching_answers.rs](src/clinching_answers.rs); for clinching
team pages and Decision Day rows in [clinching_team.rs](src/clinching_team.rs); for
forecasts in [request.rs](src/forecast/request.rs),
[bracket.rs](src/forecast/bracket.rs), and [tally.rs](src/forecast/tally.rs); for
regular-season forecast in [forecast_lab.rs](src/forecast_lab.rs) and
[lab.rs](src/forecast_lab/lab.rs); and for Playoffs forecast in
[playoffs_forecast.rs](src/playoffs_forecast.rs) and
[lab.rs](src/playoffs_forecast/lab.rs). A calculation returns a 64-bit
number: the response's address in the high half and its length in the low half.
The response is `{"ok": …}`, or `{"error": "…"}` for a request that isn't valid.

The [templates](templates) are [Askama](https://askama.rs) ones, compiled into the
file. They escape every value.

A browser first compiles each function quickly, without optimizing it, and switches to an
optimized version only when the function is next called. So the body of a long loop, such
as one run of a forecast, is a function of its own that is never inlined
([forecast.rs](src/forecast.rs)).

A host must use a new instance for each call and drop it afterwards. That frees
its memory, and means a panic ends one call rather than the page's worker.

Points-only clinching searches (`clinching::status` and `clinching::matchday`)
stop after a fixed number of [steps](src/clinching/steps.rs), not a length of
time, so every machine gives the same answer. `clinching_answers::answer` has no step
limit; it bounds the request instead (at most 800 total matches, 84 remaining
matches, 4 un-assumed matches for the target team, 5 for any rival in reach,
completed-match scores up to 1,000, and score-record values up to 50). Real
late-season tables finish in milliseconds,
though an artificial table with nearly every team level on points grows steeply
and can take seconds. A forecast has a limit on its iterations.

## Tests

- [brute_force.rs](tests/brute_force.rs) plays out every result of every
  remaining match, in small leagues and in late states of real seasons, and
  compares the answers. It shares no code with the engine.
- [go_answers.rs](tests/go_answers.rs) compares the engine with the Go search it
  replaced, on every matchday of the 2026 season to Matchday 26 and on three
  versions with the scores shuffled. Where Go ran out of time, what it had
  proved must be part of the answer. It also checks that no answer takes over a
  fiftieth of the step limit.
- [go_clinching_answers.rs](tests/go_clinching_answers.rs) compares
  `clinching_answers` with the Go calculation it replaced across the 2026 season
  (baseline, assumed results, with and without a score record, and simulated
  finishes) and close small leagues that reach rare tiebreaks.
- [clinching_answers_brute_force.rs](tests/clinching_answers_brute_force.rs) checks
  `clinching_answers` against every combination of results in the last one or two
  matchdays, and against every low scoreline of small leagues. It uses only points and
  [standings.rs](src/standings.rs) to work out what is right. See
  [How the answers are tested](../docs/clinching-logic-guide.md#how-the-answers-are-tested).
- [go_clinching_wording.rs](tests/go_clinching_wording.rs) compares
  `clinching_team` and `clinching_decisions` HTML with the Go wording they
  replaced across the 2026 season (two matchdays left and Decision Day,
  baseline and assumed results, with forecast chances and likely opponents) and
  close small leagues covering rare tiebreak phrases without a forecast.
- [exact_playoffs.rs](tests/exact_playoffs.rs) works out a bracket's chances
  exactly and compares the simulated ones.
- [go_forecasts.rs](tests/go_forecasts.rs) compares forecasts with the Go
  simulation they replaced: through the 2026 season, with assumed results, during
  the playoffs, and in a small league whose teams often finish level. The two draw
  different random numbers, so it checks that they differ only as much as
  sampling explains.
- [forecast/table.rs](src/forecast/table.rs) ranks random seasons, and compares the
  table with the one [standings.rs](src/standings.rs) ranks real results by.
- [go_standings.rs](tests/go_standings.rs) compares the standings with Go's, over 300
  small leagues full of ties.
- Tests beside the code cover requests that aren't valid, the words of a clinching
  answer, and tiebreaks among small groups.

The browser tests run the WebAssembly file in Chrome, and check what happens when it
can't be loaded: [forecast-lab.spec.ts](../e2e/tests/forecast-lab.spec.ts),
[playoffs-forecast.spec.ts](../e2e/tests/playoffs-forecast.spec.ts), and
[clinching-team.spec.ts](../e2e/tests/clinching-team.spec.ts).

Keep the exact tests and the recorded ones: a bug in how a question is understood
shows up in one and not the other.

[tests/testdata/clinching-answers.json](tests/testdata/clinching-answers.json) has the Go
search's answers. They were recorded from commit 314a515, before it was deleted,
with a minute for each team in the real season and 20 seconds in the shuffled
ones. [tests/testdata/clinching-one-line-answers.json](tests/testdata/clinching-one-line-answers.json)
has the Go one-line clinching answers, recorded from commit 300f2b4.
[tests/testdata/clinching-wording.json](tests/testdata/clinching-wording.json) has the Go
clinching team-page and Decision Day HTML, recorded from commit 7d066bf.
[tests/testdata/forecast-answers.json](tests/testdata/forecast-answers.json) has the Go
simulation's, from commit ed3b999, with a million seasons for each case. None of
them can be recorded again, so never edit them to make a test pass.

One change was made to two of them on purpose. In the one-line answers and wording
of small leagues 0 and 2, Go left head-to-head open because it took two rivals to be
able to finish level with the team on goals scored. No scoreline allows that for one
of them, so the recordings now name the team that wins on head-to-head.
