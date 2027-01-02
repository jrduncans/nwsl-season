# NWSL by the Numbers

<https://nwsl.jrduncans.com> is a website for browsing NWSL seasons: standings, matches,
schedule difficulty, clinching, season forecasts, and charts of every regular season
since 2016.

It is static files. [`nwsl-publisher`](publisher/README.md), a Rust program, gets match data from
[American Soccer Analysis (ASA)](https://www.americansocceranalysis.com/), builds the
site, and publishes what changed to Cloudflare, every five minutes from a Mac. The
[season engine](engine/README.md), also Rust, works out clinching and plays out
forecasts. The publisher uses it as a library, and visitors' browsers run it as
WebAssembly to try scenarios. The site replaced a Go server on December 21, 2026, whose
code is at the tag `go-server-final`.

## What's on the site

| Page | Shows | Guide |
| --- | --- | --- |
| `/` | The newest season as it stands, and ways into the others | [Home page](docs/competitions-guide.md#home-page) |
| `/seasons/{season}/{stage}` | Standings, or a knockout stage's bracket | [Standings](docs/standings-and-schedule-guide.md), [Competitions](docs/competitions-guide.md) |
| `/seasons/{season}/teams/{team}` | One team's season: its place, next match, chances, and results | [Team pages](docs/standings-and-schedule-guide.md#team-pages) |
| `/seasons/{season}/matches`, `…/matches/{id}` | A season's results and matches left, and a page for each match | [Competitions](docs/competitions-guide.md#urls-and-navigation), [Match pages](docs/forecast-lab-guide.md#match-page) |
| `/seasons/{season}/challenge-cup` | The season's Challenge Cup | [Competitions](docs/competitions-guide.md#the-challenge-cup) |
| `…/schedule-difficulty` | How hard each team's remaining matches are | [Schedule difficulty](docs/standings-and-schedule-guide.md) |
| `…/clinching` | What each team has clinched, and what the next matches can settle | [Clinching](docs/clinching-logic-guide.md) |
| `…/race` | Each team's playoff and Shield chances after every matchday, for past seasons too | [The race](docs/forecast-lab-guide.md#the-race) |
| `/forecast` | The rest of the current season played 50,000 times, with results you can assume, and between seasons, an early look at the next one | [The forecast](docs/forecast-lab-guide.md) |
| `/explore` | Charts of goals, xG, points, xPoints, and passing across teams and seasons | [Explore](docs/explore-guide.md) |
| `/model-evaluation` | How the forecast models did on past seasons | [Evaluating the models](publisher/README.md#evaluating-the-models) |
| `/community`, `/privacy` | Links to other sites, and what is recorded about visits. Update Privacy when telemetry, logging, or a provider's retention changes | |

## Quick start

Install [mise](https://mise.jdx.dev/) and [Pitchfork](https://pitchfork.jdx.dev/). Then:

```sh
mise install                               # Rust, Node.js, pnpm, and the linters
mise run dev-load-records --until-loaded   # load every season from ASA: a few minutes, once
pitchfork start preview                    # build the site, serve it, and print its address
```

Pitchfork builds the site again after each edit, and the preview loads what is new from
ASA [every hour](publisher/README.md#the-previews-syncs). `mise run dev-load-records` does
that by hand. Neither publishes anything. [The publisher's
commands](publisher/README.md#commands) has the rest, including linked worktrees,
[snapshots of the season](publisher/README.md#snapshots-of-the-season), and sites with
made-up seasons.

## Build and verify

Project tasks are [mise tasks](https://mise.jdx.dev/tasks/) in
[`mise.toml`](mise.toml); `mise tasks` lists them with descriptions. The `prod-` tasks
act on [the job that publishes the live site](publisher/README.md#the-job), and the
`dev-` tasks on this checkout's copy. What keeps running, such as the preview, is in
[`pitchfork.toml`](pitchfork.toml) instead. The steps that only other tasks, the hooks, and CI
need are hidden: `mise tasks ls --hidden`.

| Command | Does |
| --- | --- |
| `mise run check` | Every [hk](#git-hooks) check on the whole repository: formatting, linting, licenses |
| `mise run test` | All of the engine's and the publisher's tests |
| `mise run test-e2e` | The browser tests |
| `mise run verify` | `check`, `test`, and `test-e2e`, in that order |
| `mise run audit-crates` | Look for known vulnerabilities in dependencies |

The [telemetry guide](docs/telemetry/README.md) covers the telemetry tasks.

### Git hooks

[hk](https://hk.jdx.dev/) runs checks from [`hk.pkl`](hk.pkl); install its hooks once
with `hk install --mise`.

| When | Runs |
| --- | --- |
| Commit (staged files; fixes are applied and staged) | Rust: `cargo fmt`, clippy, and cargo-deny's license and source checks. TypeScript: Prettier, oxlint, and the type checker. Workflows: arbitre. Shell: shellcheck, shellharden, shfmt. Python: ruff and ruff format. Telemetry: the generated catalog matches the registry. Any file: REUSE licensing (`scripts/reuse-lint`, against `REUSE.toml`), typos (settings in `_typos.toml`), Betterleaks on staged changes, whitespace, final newlines, line endings, byte order marks, merge-conflict markers, case conflicts, broken symlinks, shebang/executable agreement, files over 500 KB. Commits to `main` are refused. |
| Push | Betterleaks on every pushed commit, and, when what they cover changed, `mise run test-engine-full` and `mise run test-publisher` |
| CI | `hk` runs `mise run check`. Test runs the engine, publisher, and browser tests. CodeQL analyzes the code, but scans Rust only on `main` and weekly, not on pull requests. Vulnerability check runs `mise run audit-crates`, daily too, and mise audit checks the tools. |

For coding agents, `hk agent hooks --target claude-code` (or `--target codex`)
prints a Stop hook that runs `hk run check --safe` on modified files when the
agent finishes, covering sessions that end without a commit. It passes in
projects without hk, so it can go in user-level agent settings.

`hk fix --all` applies fixes across the whole repository. `HK_SKIP_STEPS=<step>`
skips one step for a single command.

### Test layers

| Layer | Owns | Command |
| --- | --- | --- |
| [Season engine](engine/README.md#tests) | Clinching answers, standings, and forecast chances, against exact calculations and recorded answers | `mise run test-engine-full` |
| [Publisher](publisher/README.md#commands) | What it asks ASA and believes, what each page says, which pages a change draws, and publishing | `mise run test-publisher` |
| Explore's modules | Chart geometry, addresses, totals, and labels in [`publisher/web/explore`](publisher/web/explore), without a browser | `mise run test-e2e geometry selections` |
| Browser tests | What a user sees after JavaScript runs: interactions, URL state, keyboard, accessibility rules, 1280px and 390px, no console errors | `mise run test-e2e` |

Choose the layer by the assertion: what a page says as built is a publisher test; what a
user sees after JavaScript runs is a browser test. Domain logic never moves
into browser tests. Tests never call the real ASA API. The browser tests' seasons are in
[`scenarios.rs`](publisher/examples/preview_tests/scenarios.rs).

### Browser tests

The browser tests use Playwright's own runner, in TypeScript. They are in `e2e/tests`,
and what they share is in `e2e/support`. Import `test` and `expect` from
`support/test.ts`, which adds:

- `page`, and `newPage` for another size or no JavaScript. A test fails if its page logs
  an error, violates the CSP, or has a request to the site that fails.
- `openSite`, which returns the address of a made-up season's site. Each site is built
  once in a run, and every test that asks for it shares it.
- `browserProxy`, the proxy described below. A test that starts its own server must
  `allow` its address.

```sh
mise run test-e2e season-marks                   # the files whose names match
mise run test-e2e season-marks --trace on        # and record what the browser did
```

`accessibility.spec.ts` opens a page of each kind, and each view of Explore, at both
widths, and has [axe](https://github.com/dequelabs/axe-core) look for accessibility
problems, such as a control without a name, a name that leaves out the words on the
control, headings that skip a level, and text with too little contrast. Add new kinds of
page to its list. Axe finds only the kinds of problem that a program can judge, so a pass
doesn't mean that a page is easy to use with a keyboard or a screen reader. It also
accepts a table that scrolls sideways without taking focus if the table has links, which
`expectScrollersTakeFocus` in `support/page.ts` doesn't. `color-themes.spec.ts` checks
contrast in the dark theme.

`pnpm exec playwright show-trace <file>`, in `e2e`, opens a recording. TypeScript,
oxlint, and Prettier check the files in `hk check`; oxlint catches a missing `await`,
which would otherwise let a test pass without checking anything.

CI uses the stable Chrome on the GitHub runner image, which GitHub updates about weekly,
and splits the tests across four runners with `--shard`. One job builds the program that
serves their sites, for all four. They are limited by the CPU, and
runners' CPUs differ by 40%, so each job logs its own; compare runs on the same model.
CI runs a failed test again to record a trace, which it uploads, and the job fails even
if the test then passes. Each job lists its slowest tests in its summary, and with the
`HONEYCOMB_CI_API_KEY` secret set, sends
[a trace](docs/telemetry/README.md#ci-traces) to Honeycomb.

Browser tests use installed **stable Google Chrome**, headless with Chromium's
sandbox explicitly enabled. Install Chrome separately, keep it updated, and run
`mise install` for the pinned Node.js runtime. `mise run test-e2e` has pnpm install the
tests' packages if they're missing or out of date, but nothing downloads a browser.
`NWSL_E2E_CHROMIUM` selects an explicitly managed Chrome/Chromium executable
instead of the stable Chrome channel. It still requires Chromium's sandbox;
there is no fallback to an unsandboxed launch. Neither path uses your personal
Chrome profile: each page has fresh cookies and storage. Browser downloads
and service workers are disabled. Chrome's system color scheme is pinned to
light, so a Mac set to dark mode can't make Explore reload mid-test; tests
that need dark ask for it per browser context.

All test browser HTTP traffic passes through a local proxy that permits only
the tests' own servers. Unrelated
loopback ports, external origins, HTTPS tunnels and WebSocket upgrades are
rejected, including after redirects. Club logos are fulfilled from the local
stub. This proxy is a
browser traffic guard, not an OS network boundary: arbitrary test code,
Playwright and a compromised browser process still need an outer
sandbox or disposable VM to constrain their access. Do not use this test
browser setup to browse untrusted websites.

### Dependencies

Renovate's weekly updates cover crates, the browser tests' and frontend
bundler's npm packages (including Chart.js and its datalabels plugin),
GitHub Actions, and the versions in `mise.toml`. Nothing scans Chrome.
Keep production credentials out of test environments. For untrusted code,
use a disposable VM or container without home-directory mounts, SSH-agent or
Docker sockets, and enforce network access outside the agent too. A Git
worktree alone does not provide that isolation.

## Runtime and deployment

A launchd job on the owner's Mac publishes the site to a Cloudflare Worker that has only
static files ([the job](publisher/README.md#the-job)). Installing the job is the release.
Cloudflare's own settings are in the private `cloudflare-infrastructure` repository.

- **Page weight:** Cloudflare compresses responses, so judge a page by its compressed
  size. Repeated text such as JSON compresses well, so raw size overstates its cost.
- **Caching:** browsers check a page each time. A script, style, or data file has a hash
  of its content in its name, and is kept for a year
  ([`rules.rs`](publisher/src/build/rules.rs)). Nothing in a page may depend on the time
  it is built or read. `/last-fetched.json` has the time of the last check, and
  `last-fetched.js` shows it in the footer.
- **Links** within the site start at its root (`/explore`), except between Forecast
  Lab's models, which the season engine draws without knowing the lab's address. No page reads a query string: choices go after `#`, so there is
  no address for a crawler to make up.
- **Security:** `rules.rs` also has the Content Security Policy. Pages load scripts,
  styles, and data only from the site, and images only from the site and ASA's club-logo
  host, for a team that the site has no copy for yet. They may compile WebAssembly (`'wasm-unsafe-eval'`, which doesn't allow `eval`).
  A new origin has to be added there.
- **Search engines:** each page has its own title, description, and canonical link
  ([`layout.rs`](publisher/src/build/layout.rs)). The title ends with " · NWSL by the
  Numbers" only when the whole fits in 60 characters, and a description should stay under 155.
  [The sitemap](publisher/README.md#the-sitemap) lists the pages worth finding.

### Images and icons

The preview image that links to most pages show, `publisher/static/share.png`, is rendered
from `assets/share-image.svg`, which draws the header's wordmark five times larger. Match
and team pages have [their own](publisher/README.md#link-previews), which the publisher
draws. Preview images are the only files that other sites may show
(`Cross-Origin-Resource-Policy: cross-origin`).
Pages link the site icon, `publisher/static/favicon.svg`. `favicon.ico` (16, 32 and 48 px)
is rendered from it, and the 180 px `apple-touch-icon.png` from
`assets/apple-touch-icon.svg`, the same design as a full square tile because iOS rounds
the corners itself and would fill transparent ones with black. Browsers also request both
from the site root, so they are there too, cached for a day.

The letters in the header mark, the icons' N, and the share image are outlines
of Saira (SIL Open Font License; `REUSE.toml` records it), so the site
loads no web font. `uv run scripts/brand_mark.py` fetches the variable fonts
from google/fonts at a pinned commit into `work/fonts/`, checks their SHA-256
sums, shapes the text with HarfBuzz for kerning, and rewrites the mark in
`publisher/templates/brand.html`, both icon SVGs, and
`assets/share-image.svg`. It also writes the outlines in `publisher/fonts`, which the
publisher draws the text of match and team previews with. Its constants set the
wordmark's layout: NWSL in Saira Italic
weight 800, width 125, scaled so its ink spans the mark's 115 units; the
outlook bar 3 units below; and BY THE NUMBERS 3 units below the bar in Saira
weight 600, width 125, with a 7-unit cap height, tracked evenly to the same
width. After running it or editing an SVG, render the images again:

```sh
rsvg-convert -w 1200 -h 630 assets/share-image.svg -o publisher/static/share.png
rsvg-convert -w 180 -h 180 assets/apple-touch-icon.svg -o publisher/static/apple-touch-icon.png
rsvg-convert -w 256 -h 256 publisher/static/favicon.svg |
  magick - -define icon:auto-resize=48,32,16 publisher/static/favicon.ico
```

Club logos are copies of ASA's, in `publisher/static/logos` by team ID. A browser can't make
an image of anything that holds another site's pictures, so **Copy image** needs them here.
To add a team, save its logo from
`https://american-soccer-analysis-headshots.s3.amazonaws.com/club_logos/<id>.png` and list its
ID in `LOGOS` ([`statics.rs`](publisher/src/build/statics.rs)). Until then its pages use
ASA's, and a copied image leaves the logo out.

### Copied images

**Copy image** puts a picture of a table or chart on the clipboard, or downloads it where a
browser can't ([`publisher/web/share`](publisher/web/share)). `sheet.js` and a module for
each kind of button lay out a copy of the page's own elements off the screen, closer
together and always in the light theme ("Share images" in `site.css`), and `paint.js` draws
that onto a canvas. It reads places and computed styles from the browser, so the image looks
like the page, but it draws only the CSS that its header lists.

- **Size:** Discord shows an image at about 550 by 350 at most, and shrinks a larger one to
  fit. Lay a sheet out near that size, and check its text there. The image is three times
  larger, to stay sharp.
- **It should look like the page.** Leave out controls and detail, and close up the space,
  but don't draw the numbers in another way.
- **It travels alone,** so it says what it shows, through when, any assumed results, the
  site's address, and ASA's credit and license.
- **Where:** every table, chart, and bracket that says something without the rest of its
  page. That is each section of the home page, the standings and schedule difficulty, a
  matchday or a round of the matches, the brackets, each view of the forecast and of the
  playoffs' (by match, one for each), a model comparison, a team's season, a match's card,
  timeline, passing, and ranks, the race and each team's chart in it, clinching for a matchday or a
  team, the model evaluation, and every Explore view (`explore.js`). Where a page has a
  choice of views, the image is of the one on show.
- **The button is an icon,** small and gray, at the right end of the heading or the controls
  above what it copies (beside the heading on the home page, which has a link on the right).
  It says "Copied" once clicked. `share.js` hides every icon while a visitor presses the keys
  that start their own screenshot (⌘⇧ or Win+Shift), until the pointer next moves. A
  screenshot started another way, as on a phone, still has them.
- **Not where** there is nothing to say yet, as in the standings before the first match, or
  only how a number was worked out, as in a match's "How the model gets there".
- **A phone's image is the same as a desktop's,** so the sheet has to undo what the page's
  styles for narrow screens change. The tests compare both.
- **Brackets** are laid out by the page's own `layOutBracket` in `standings.js`, since each
  match's place depends on how tall the cards are.
- **Explore's charts** are canvases, so `chart.js` resizes the page's own chart, changes its
  colors to the light theme's while it draws, copies it, and puts it back, all before the
  browser shows a frame. The page must look the same afterward, and the image
  must be the same from either theme; the tests compare both. Two chart colors that differ
  in the light theme must differ in the dark one too, since that is how they are told apart.
- Safari lets a page copy only during the click, so `share.js` gives the clipboard a promise.

## Design rules

- Light and dark themes that follow the device setting. Every color is a named
  custom property on `:root` in `publisher/static/site.css`; the dark theme
  redefines them under `prefers-color-scheme: dark`, and charts read them when
  they draw (a theme change reloads chart pages, whose state is in the URL).
  The palette is a cousin of jrduncans.com: a deep teal header and footer,
  cool neutrals, teal for data, and a watermelon accent that marks where you
  are (the current page in the nav and the stripe under the title band). The
  token comments in `site.css` give each color's role.
- Selected states follow one rule. Watermelon marks where you are: the
  current nav page, the selected tab in a tab row (a 3px underline in
  `--accent-mark`: `#c93a55` on the light page, `#ff6b81` on dark; 4px in
  the bright shade for Explore's section tabs in the title band), and the
  chosen option of a segmented control that picks what a chart, table, or
  list is **about** (the stat or question, or which matches or scenarios;
  where the tab fixes the stat, whether it is plotted as actual, expected, or
  both), filled watermelon. A card shows at most one such **subject picker**,
  first among its controls; tab rows sit a level above it. A **setting**
  changes *how the same subject is drawn or counted* (chart form, an added
  line beside the ones always shown, units, smoothing, filters); its chosen option is a solid ink fill (page text
  color behind, page color as text). Switches that are on are teal, radio groups that stay
  radio buttons mark the chosen one in ink, and a selected segment is always a
  full fill, never a colored bottom edge on a rounded segment (a tab row's
  underline sits on square tabs with no fill). The `segmented` macro in
  [`controls.html`](publisher/templates/explore/controls.html) marks a subject picker
  with `segmented-subject`. The guide that
  owns each page records how its controls are classified.
  [`color-themes.spec.ts`](e2e/tests/color-themes.spec.ts) checks each palette applies and that text meets WCAG AA
  contrast in both themes on the pages most at risk.
- Every page opens with a full-width title band under the header: the page
  title, a description where there is one, and on season pages the Season and
  Competition dropdowns. The header's wordmark is an inline SVG drawn as
  shapes, so it looks the same on every device and loads nothing extra. Its
  letters are outlines of the Saira typeface (italic for NWSL, upright for
  BY THE NUMBERS), generated by `scripts/brand_mark.py`; see
  [Images and icons](#images-and-icons).
- Team dropdowns (`.team-picker`, with `choice` and `shown` in
  [`team.html`](publisher/templates/team.html)) show each team's logo. They are
  ordinary `<select>`s with `appearance: base-select`, which Chrome 135 and
  Safari 27 support. Firefox ignores it and lists the names alone. They have a
  set width, because such a select is otherwise only as wide as its choice. A
  script that changes the options must keep the select's `<button>`, which shows
  the choice.
- One type scale, four font weights, and four corner shapes, also named
  custom properties on `:root` in `site.css` (`--text-*`, `--weight-*`,
  `--radius-*`; Head to head's record tiles on phones 360px or narrower are
  the one exception); chart text reads the sizes and weights when charts
  draw. Final scores and standings points sit one step above the text around
  them. Tables, result lists, and Explore's chart cards sit on the page with
  no box: each starts under a 3px rule in the text color (a table's caption
  sits above it), except a list or chart that opens a page right under its
  header (Community, Model evaluation), which needs no rule; column heads are small uppercase muted text above a 1px
  text-color rule, and rows are split by hairlines. Only bracket slots, the
  match card, grid tiles, and form fields keep a border; a group of controls
  that needs grouping gets a soft full fill instead. Nothing framed sits
  inside another frame. No rounded box carries a colored border on one edge
  (a side stripe, or a colored bottom edge on a pill): emphasis is a full
  fill, weight, or an icon, and warnings are full tinted callouts. A tab
  row's underline under plain text and a full-width rule are fine.
- Displayed negative numbers use a true minus sign (U+2212 `−`), as wide as
  the `+` on positive signed values, so signed columns line up. A value that
  rounds to zero shows no sign (`0.00`). The publisher builds this text with the helpers
  in [`numbers.rs`](publisher/src/build/numbers.rs); Explore's script has matching helpers in
  [`numbers.js`](publisher/web/explore/numbers.js) and also gives Chart.js's default numeric ticks the minus sign. JSON numbers, data
  attributes that scripts parse, and URL state stay ASCII.

## License

The code and documentation are under the [MIT License](LICENSE). Data from
American Soccer Analysis is licensed
[CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/). Anything this
project calculates from it and shares, on the website or in this repository,
is under the same license. The site footer gives that credit on every page.
[`REUSE.toml`](REUSE.toml) lists which committed files hold ASA data, and
[`LICENSES/`](LICENSES) has both license texts. The commit hook runs
`scripts/reuse-lint`, which fails when a committed file has no license.

## Documentation

- [Publisher](publisher/README.md) covers `nwsl-publisher`: what it asks ASA and
  believes, how it builds the site, its job, publishing, and why it's built this way.
- [Season engine](engine/README.md) covers the Rust code that answers the
  clinching questions and plays forecast seasons: how to build, test, and use it.
- [ASA source data](docs/asa-source-data.md) lists the ASA fields the site keeps and
  what uses each one.
- [Competitions](docs/competitions-guide.md) explains the catalog of seasons and
  stages, competition status, and knockout brackets.
- [Standings and schedule difficulty](docs/standings-and-schedule-guide.md)
  explains table ordering, tiebreaks, and the remaining-schedule measures.
- [How clinching works](docs/clinching-logic-guide.md) explains clinching
  proofs, conservative tiebreak handling, no-help scenarios, and slate scenarios;
  its "Scenario presentation" section is the contract for summaries and
  alternatives.
- [How the forecast works](docs/forecast-lab-guide.md) explains models,
  simulation behavior, fixed outcomes, and shareable scenarios. The evidence for the
  models is in [model-evaluation-v2](docs/model-evaluation-v2.md).
- [How Explore works](docs/explore-guide.md) explains each Explore view's
  calculations, eligibility, and parameters.
- The [telemetry guide](docs/telemetry/README.md) covers the telemetry
  registry and generated catalog.
