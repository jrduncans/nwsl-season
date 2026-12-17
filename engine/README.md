# Season engine

Rust code for the season's clinching questions and forecasts, compiled to one
WebAssembly file. The Go server runs it through [wazero](https://wazero.io) in
[internal/engine](../internal/engine), and visitors' browsers run the same file
for Forecast Lab scenarios, through
[scenario-worker.js](../internal/app/static/scenario-worker.js).
[How clinching scenarios work](../docs/clinching-logic-guide.md) and
[How Forecast Lab works](../docs/forecast-lab-guide.md) explain the methods. This
page covers the code.

## Commands

| Command | What it does |
| --- | --- |
| `mise run engine-build` | Builds `internal/engine/engine.wasm`, the file the server embeds |
| `mise run engine-check` | Fails if that file isn't what the source builds |
| `mise run test-engine` | The tests below, in seconds |
| `mise run test-engine-full` | The same with many more and larger seasons, in under a minute |
| `mise run engine-audit` | Checks crates for advisories, licenses, and sources |

## Why the built file is committed

Go embeds `engine.wasm`, so everything that compiles the server needs it: `go
test`, Pitchfork, CodeQL, and the deployment build. With the file committed,
none of them need Rust. hk and CI rebuild it and compare the bytes.
[rustc-wrapper.sh](rustc-wrapper.sh) keeps those the same on macOS and Linux.

So a change to the Rust code, its crates, or the Rust version has to include the
rebuilt file. The commit hook rebuilds it. Renovate can't, so its "season
engine" pull requests fail the hk check until you run this on the branch and
push the result:

```bash
mise run engine-build
```

## The interface

The file imports nothing: no clock, files, network, or random numbers. A forecast
request has a seed for the engine's own random numbers, so the same request gets
the same answer from the server and from a browser. The file exports its memory
and seven functions.

| Export | Purpose |
| --- | --- |
| `alloc(length)` | Reserves memory for a request and returns its address |
| `clinching_status(address, length)` | Whether one team has clinched, and how many of its own wins would do it |
| `clinching_matchday(address, length)` | What the next matchday can settle for one team |
| `season_forecast(address, length)` | The chances of every finish, from playing the rest of the season many times |
| `season_forecast_check(address, length)` | Whether `season_forecast` could follow a playoff bracket and its progress |
| `forecast_lab(address, length)` | Forecast Lab's page contents as HTML, from a season's data file, a scenario, and any forecasts already calculated |
| `panic_message()` | What the last panic said |

Requests and responses are JSON. [season.rs](src/clinching/season.rs) defines
the request, [status.rs](src/clinching/status.rs) and
[matchday.rs](src/clinching/matchday.rs) the responses, and
[clinching.go](../internal/engine/clinching.go) the same types in Go. For
forecasts they are in [request.rs](src/forecast/request.rs),
[bracket.rs](src/forecast/bracket.rs), [tally.rs](src/forecast/tally.rs), and
[forecast.go](../internal/engine/forecast.go), and for Forecast Lab in
[forecast_lab.rs](src/forecast_lab.rs), [lab.rs](src/forecast_lab/lab.rs), and
[forecast_lab.go](../internal/engine/forecast_lab.go). A calculation returns a 64-bit
number: the response's address in the high half and its length in the low half.
The response is `{"ok": …}`, or `{"error": "…"}` for a request that isn't valid.

The [templates](templates) are [Askama](https://askama.rs) ones, compiled into the
file. They escape every value.

A host must use a new instance for each call and drop it afterwards. That frees
its memory, and means a panic ends one call rather than the server.

Clinching calculations stop after a fixed number of
[steps](src/clinching/steps.rs), not a length of time, so every machine gives the
same answer. A forecast has a limit on its iterations. Interrupting running
WebAssembly from Go is possible but makes it about nine times slower.

## Tests

- [brute_force.rs](tests/brute_force.rs) plays out every result of every
  remaining match, in small leagues and in late states of real seasons, and
  compares the answers. It shares no code with the engine.
- [go_answers.rs](tests/go_answers.rs) compares the engine with the Go search it
  replaced, on every matchday of the 2026 season to Matchday 26 and on three
  versions with the scores shuffled. Where Go ran out of time, what it had
  proved must be part of the answer. It also checks that no answer takes over a
  fiftieth of the step limit.
- [exact_playoffs.rs](tests/exact_playoffs.rs) works out a bracket's chances
  exactly and compares the simulated ones.
- [go_forecasts.rs](tests/go_forecasts.rs) compares forecasts with the Go
  simulation they replaced: through the 2026 season, with assumed results, during
  the playoffs, and in a small league whose teams often finish level. The two draw
  different random numbers, so it checks that they differ only as much as
  sampling explains.
- [table_test.go](../internal/simulation/table_test.go) compares the engine's
  table with the one Go ranks real results by, over random seasons.
- [forecast_lab_test.go](../internal/app/forecast_lab_test.go) checks that the data
  file alone, which is all a browser has, gives the same HTML as the server's own
  page, and that both refuse the same scenarios. A browser test in
  [pages_test.go](../e2e/pages_test.go) compares the two in Chrome.
- [engine_test.go](../internal/engine/engine_test.go) runs the recorded
  clinching seasons through wazero, and it and
  [forecast_test.go](../internal/engine/forecast_test.go) cover bad requests,
  panics, the memory limit, and concurrent calls.

Keep the exact tests and the recorded ones: a bug in how a question is understood
shows up in one and not the other.

[testdata/clinching-answers.json](../testdata/clinching-answers.json) has the Go
search's answers. They were recorded from commit 314a515, before it was deleted,
with a minute for each team in the real season and 20 seconds in the shuffled
ones. [testdata/forecast-answers.json](../testdata/forecast-answers.json) has the
Go simulation's, from commit ed3b999, with a million seasons for each case.
Neither can be recorded again, so never edit them to make a test pass.
