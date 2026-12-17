# PROTOTYPE: clinching search in Rust

Throwaway code for one question: can a better method, in Rust, answer the
next-matchday clinching search quickly at every point in the 2026 season, and
give the same answers as today's Go search?

It is not wired into the site. Keep it off `main`.

## Run it

From the repository root. `data/` holds generated files and is not committed.

```bash
go run ./prototypes/clinching-rust/export -limit 20s -out prototypes/clinching-rust/data/season.json
```

```bash
cargo run --release --manifest-path prototypes/clinching-rust/Cargo.toml -- prototypes/clinching-rust/data/season.json
```

Add `-workers 1` to the first command for a fair Go timing. Add `-shuffles 3`
for seasons with the real scores dealt to different matches.

This check doesn't use Go's answers. It plays out every remaining result:

```bash
cargo run --release --manifest-path prototypes/clinching-rust/Cargo.toml -- --brute prototypes/clinching-rust/data/season.json
```

## How it works

| File | Job |
| --- | --- |
| `src/group.rs` | Decides whether enough rivals can all catch the team, or all stay behind it |
| `src/search.rs` | Walks the matchday's results, settling whole branches at once |
| `src/cubes.rs` | Turns the results that work into the widest scenarios |
| `src/brute.rs` | The check that plays everything out |
| `export/main.go` | Records Go's inputs and answers |

Two ideas do most of the work:

1. **Set aside rivals who are free.** A rival who could lose every match against
   the others being considered, and still get there, costs them nothing, so it
   can always be counted. Removing it often frees another. This usually settles
   the question with no search.
2. **Ask about a whole branch first.** Before splitting on a match's three
   results, ask the question with the open matches as bad as possible for the
   team, then as good as possible. If the answer is the same, the branch is done.

## Answer (December 16, 2026)

Yes. Every matchday of the 2026 season takes 0.2 to 21 ms for all 16 teams and
all three season outcomes, on one core of the development Mac. The slowest of
30 shuffled-season cutoffs takes 57 ms.

| Check | Result |
| --- | --- |
| Same state, counts and scenarios as Go, where Go finished | 2,593 answers, 0 wrong |
| Includes everything Go had proved, where Go ran out of time | 95 answers, 0 wrong |
| Playing out every remaining result, without Go | 15,696 answers, 0 wrong |

The method made the difference. How much Rust itself adds wasn't measured: that
needs the same method in Go.

Not covered: the "clinch without help" wins, the team page's answers with
tiebreaks, and the proof methods and example seasons Go records.
