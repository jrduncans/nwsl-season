# Season engine

Rust code for the season's clinching questions and forecasts, compiled to one
WebAssembly file. The Go server runs it through [wazero](https://wazero.io) in
[internal/engine](../internal/engine), and visitors' browsers run the same file
for Forecast Lab and clinching team-page scenarios, through
[scenario-worker.js](../publisher/static/scenario-worker.js).
[How clinching scenarios work](../docs/clinching-logic-guide.md) and
[How Forecast Lab works](../docs/forecast-lab-guide.md) explain the methods. This
page covers the code.

## Commands

| Command | What it does |
| --- | --- |
| `mise run engine-build` | Builds `publisher/engine.wasm` (gitignored), the file that the site serves |
| `mise run test-engine` | The tests below, in seconds |
| `mise run test-engine-full` | The same with many more and larger seasons, in under a minute |
| `mise run engine-audit` | Checks crates for advisories, licenses, and sources |

## Building the WebAssembly file

The site serves `publisher/engine.wasm`, which is gitignored and built from
`engine/` by `mise run engine-build`. The Go `mise` tasks (`check`, `test`,
`race`, `test-e2e`, `build`, `build-linux`, `vuln`, `telemetry-live-check`) and
Pitchfork's dev servers run `engine-build` automatically, copying the file only
when its bytes change so unchanged builds keep Go's build cache warm. On a fresh
checkout, run `mise run engine-build` once before invoking bare `go test` or
`go run`.

In CI, `test.yml` compiles `engine.wasm` once in a dedicated job and passes it
to `test`, `race`, and `e2e` as a workflow artifact, so `race` and `e2e` do not
install Rust. Other workflows that compile Go (`hk`, `vulncheck`, `codeql`,
`telemetry`) run `mise run engine-build` directly, sharing the `mr-boxington`
build cache.

## The interface

The file imports nothing: no clock, files, network, or random numbers. A forecast
request has a seed for the engine's own random numbers, so the same request gets
the same answer from the server and from a browser. The file exports its memory
and eleven functions.

| Export | Purpose |
| --- | --- |
| `alloc(length)` | Reserves memory for a request and returns its address |
| `clinching_status(address, length)` | Whether one team has clinched, and how many of its own wins would do it |
| `clinching_matchday(address, length)` | What the next matchday can settle for one team |
| `clinching_answers(address, length)` | One-line clinching answers and exact finishes for one team, tiebreaks included (kept alongside `scenarios.AnswerRequest` for the exhaustive Go tests) |
| `clinching_team(address, length)` | Clinching team page's scenario root as HTML, from a season's clinching data file, a team, assumed results, and an optional precomputed forecast |
| `clinching_decisions(address, length)` | Decision Day clinching and elimination rows as HTML for each contender, from the same clinching data file |
| `season_forecast(address, length)` | The chances of every finish, from playing the rest of the season many times |
| `season_forecast_check(address, length)` | Whether `season_forecast` could follow a playoff bracket and its progress |
| `forecast_lab(address, length)` | Regular-season Forecast Lab's page contents as HTML, from a season's data file, a scenario, and any forecasts already calculated |
| `playoffs_forecast(address, length)` | Playoffs Forecast Lab's page contents as HTML, from a season's playoff data file, a scenario, and any forecasts already calculated |
| `panic_message()` | What the last panic said |

The [publisher](../publisher/README.md) uses this code as a Rust library, and some of it
is only for that: the [forecast models](src/forecast_models.rs),
[schedule load](src/schedule_load.rs), [schedule difficulty](src/schedule_difficulty.rs),
and [standings](src/standings.rs).

Requests and responses are JSON. Shared league limits and match outcomes live
in [league.rs](src/league.rs), and shared scenario-page data types, query
links, and formatting helpers live in [web.rs](src/web.rs).
[season.rs](src/clinching/season.rs) defines the clinching request, [status.rs](src/clinching/status.rs) and
[matchday.rs](src/clinching/matchday.rs) the responses, and
[clinching.go](../internal/engine/clinching.go) the same types in Go. For
rest-of-season clinching answers they are in
[clinching_answers.rs](src/clinching_answers.rs) and
[clinching_answers.go](../internal/engine/clinching_answers.go); for clinching
team pages and Decision Day rows in [clinching_team.rs](src/clinching_team.rs)
and [clinching_team.go](../internal/engine/clinching_team.go); for
forecasts they are in [request.rs](src/forecast/request.rs),
[bracket.rs](src/forecast/bracket.rs), [tally.rs](src/forecast/tally.rs), and
[forecast.go](../internal/engine/forecast.go); for regular-season Forecast Lab
in [forecast_lab.rs](src/forecast_lab.rs), [lab.rs](src/forecast_lab/lab.rs),
and [forecast_lab.go](../internal/engine/forecast_lab.go); and for Playoffs
Forecast Lab in [playoffs_forecast.rs](src/playoffs_forecast.rs),
[lab.rs](src/playoffs_forecast/lab.rs), and
[playoffs_forecast.go](../internal/engine/playoffs_forecast.go). A calculation returns a 64-bit
number: the response's address in the high half and its length in the low half.
The response is `{"ok": …}`, or `{"error": "…"}` for a request that isn't valid.

The [templates](templates) are [Askama](https://askama.rs) ones, compiled into the
file. They escape every value.

A host must use a new instance for each call and drop it afterwards. That frees
its memory, and means a panic ends one call rather than the server.

Points-only clinching searches (`clinching_status` and `clinching_matchday`)
stop after a fixed number of [steps](src/clinching/steps.rs), not a length of
time, so every machine gives the same answer. `clinching_answers` has no step
limit; it bounds the request instead (at most 800 total matches, 84 remaining
matches, 4 un-assumed matches for the target team, 5 for any rival in reach,
completed-match scores up to 1,000, and score-record values up to 50). Real
late-season tables finish in milliseconds,
though an artificial table with nearly every team level on points grows steeply
and can take seconds. A forecast has a limit on its iterations. Interrupting
running WebAssembly from Go is possible but makes it about nine times slower.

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
- [table_test.go](../internal/simulation/table_test.go) compares the engine's
  table with the one Go ranks real results by, over random seasons.
- [forecast_lab_test.go](../internal/app/forecast_lab_test.go),
  [playoffs_forecast_lab_test.go](../internal/app/playoffs_forecast_lab_test.go),
  and [clinching_team_lab_test.go](../internal/app/clinching_team_lab_test.go)
  check that the data files alone, which are all a browser has, give the same
  HTML as the server's baseline pages, and that the engine refuses invalid and
  stale scenarios. Browser tests in [pages_test.go](../e2e/pages_test.go),
  [postseason_forecast_test.go](../e2e/postseason_forecast_test.go), and
  [clinching_team_test.go](../e2e/clinching_team_test.go) verify browser
  scenario execution and failure recovery in Chrome.
- [engine_test.go](../internal/engine/engine_test.go) runs the recorded
  clinching seasons through wazero, and it,
  [clinching_answers_test.go](../internal/engine/clinching_answers_test.go), and
  [forecast_test.go](../internal/engine/forecast_test.go) cover bad requests,
  panics, the memory limit, and concurrent calls.
- [answers_exhaustive_test.go](../internal/scenarios/answers_exhaustive_test.go)
  and [answers_test.go](../internal/scenarios/answers_test.go) check
  `clinching_answers` through wazero against every combination of remaining
  results, small-league scorelines, and simulated 2026 seasons.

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
