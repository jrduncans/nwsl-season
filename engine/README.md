# Season engine

Rust code for the season's clinching questions, compiled to one WebAssembly
file. The Go server runs it through [wazero](https://wazero.io) in
[internal/engine](../internal/engine), and a browser can run the same file.
[How clinching scenarios work](../docs/clinching-logic-guide.md) explains the
method. This page covers the code.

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

The file imports nothing: no clock, files, network, or random numbers. It
exports its memory and four functions.

| Export | Purpose |
| --- | --- |
| `alloc(length)` | Reserves memory for a request and returns its address |
| `clinching_status(address, length)` | Whether one team has clinched, and how many of its own wins would do it |
| `clinching_matchday(address, length)` | What the next matchday can settle for one team |
| `panic_message()` | What the last panic said |

Requests and responses are JSON. [season.rs](src/clinching/season.rs) defines
the request, [status.rs](src/clinching/status.rs) and
[matchday.rs](src/clinching/matchday.rs) the responses, and
[clinching.go](../internal/engine/clinching.go) the same types in Go. A
calculation returns a 64-bit number: the response's address in the high half and
its length in the low half. The response is `{"ok": …}`, or `{"error": "…"}`
for a request that isn't valid.

A host must use a new instance for each call and drop it afterwards. That frees
its memory, and means a panic ends one call rather than the server.

Calculations stop after a fixed number of [steps](src/clinching/steps.rs), not a
length of time, so every machine gives the same answer. Interrupting running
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
- [engine_test.go](../internal/engine/engine_test.go) runs the same seasons
  through wazero, and covers bad requests, panics, the memory limit, and
  concurrent calls.

Keep both: a bug in how a question is understood shows up in one and not the
other.

[testdata/clinching-answers.json](../testdata/clinching-answers.json) has the Go
answers. They were recorded from commit 314a515, before the Go search was
deleted, with a minute for each team in the real season and 20 seconds in the
shuffled ones. They can't be recorded again, so never edit them to make a test
pass.
