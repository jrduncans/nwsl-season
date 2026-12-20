# Static site

One Rust program that will replace the Go server: it gets match data from
American Soccer Analysis (ASA), builds the site as files, and publishes the ones
that changed to Cloudflare. The
[design](https://github.com/jrduncans/nwsl-season/blob/claude/static-site-architecture/docs/static-site-design.md)
explains why.

It has one page so far: the 2016 regular season's standings. Visitors still use
the Go site.

## How it works

Each part reads only what the part before it left.

| Part | Does |
| --- | --- |
| [`catalog`](src/catalog.rs) | Lists the seasons and stages, and facts that ASA's data lacks, such as how many teams there were |
| [`sync`](src/sync.rs) | Works out what is due, asks ASA for it ([`asa`](src/asa.rs)), and checks each answer ([`accept`](src/sync/accept.rs)) |
| [`records`](src/records.rs) | Keeps what we know as files |
| [`build`](src/build.rs) | Turns records into pages, with no clock and no network |
| [`publish`](src/publish.rs) | Sends Cloudflare a list of every file, and uploads the ones it lacks |

The records are one file per stage, with a match on each line, and three others:

- `teams.json` has the teams. It is loaded when a match names one it lacks.
- `checks.json` says when ASA last gave a good answer about each stage. Delete it
  to check everything again.
- `2016/regular-season.rejected.json` appears if an answer was rejected. It has
  the reason and the answer.

The built site is a folder of files named by their contents, and two lists of
which address has which: `built.json` and `published.json`. What to publish is the
difference between them. Cloudflare's header and redirect rules are on the lists
too, as `/_headers` and `/_redirects`.

Scripts, styles and images come from the Go server's
[`internal/app/static`](../internal/app/static), so there is one copy to edit.
Templates and those files are compiled in, so a change to one needs a rebuild.

## Commands

Development data goes in `data/static-site`, which Git ignores.

```sh
mise run site-run          # load what's due from ASA, and build; publishes nothing
pitchfork start site       # preview at the address `pitchfork status site` prints
mise run site-check        # compare with the Go site, from the local cache
mise run test-site         # no network: stand-ins for ASA and Cloudflare
```

The first `site-run` makes four requests to ASA. After that, a finished season is
checked again every 30 days.

`site-check` fails if any address differs. For now two do: `/` and `/seasons`
lead to 2016, because it is the only season. It counts the pages that only Go has
without listing them.

## Publishing

`site run` publishes only when given all three of `--account`, `--worker` and
`--credentials`, a file with a `CLOUDFLARE_API_TOKEN=` line. It reads none of them
from the environment. Otherwise it says what it would publish.

A publish replaces the whole site at that Worker. `nwsl-static.jrduncans.com` has a
full copy of the Go site, which this would replace with one page.

Nothing protects pages that are already open when a script or style changes. The
design's two-step publish and 24-hour list of old files aren't built yet.
