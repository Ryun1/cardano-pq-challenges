# improve.blue's frontend in this repository

Status: approved 2026-12-07.

## Why

improve.blue is rendered entirely by `cb feed` (builder repo,
`crates/cb/src/pages/` and `crates/cb/assets/site/`). Every change to a page,
however small, takes a builder PR, a cb release, `scripts/dev/bump-cb.sh` and
a `cb.pin` PR here. That release friction is the whole reason for this work.

After this change, the pages are built from code in this repository, so a site
change is one ordinary PR here. cb keeps the trusted part: reading
`results.jsonl` and the challenge files, sanitising them, and writing the data.

## Goals

- A static site generator in `web/` (TypeScript, run directly by Node) that
  builds every page improve.blue serves today from the data `cb feed` writes.
- **Port as-is first.** The first deliverable produces the same bytes as cb
  0.6.3 for the same input. Redesign comes later, as ordinary PRs.
- The Site workflow builds with it. Site changes no longer need a cb release.
- The security guarantees the pages have today still hold: every string from
  the data is escaped, links come from an allowlist, every page carries the
  same Content-Security-Policy, and the scripts only enhance pages that are
  complete without them.

## Non-goals

- Redesigning anything, including copy, during the port.
- Changing cb, apart from optional later clean-up (see "Later").
- Rendering modes improve.blue doesn't use: research challenges (`research.js`,
  the map and tree), in-place submission mode, and the default (non-Aero)
  theme. `assets/research.js` is still shipped byte for byte as a dead asset,
  so the live site keeps serving every file it serves today. The generator fails the build with a clear message if a listed
  challenge or `site.toml` needs one of them. *(My call: neither open challenge
  needs them, and porting them adds code nobody runs.)*
- The feeds (`feeds/*.json`), `challenges.json`, `diffs/*.patch` and
  `state.json`. cb and `scripts/ci/site.sh` keep writing these, unchanged.

## Constraints

- **Site work in the builder is frozen until PR 2 (the switch) lands.** The
  port target is cb 0.6.3, and the plan has no re-sync step. A cb bump in that
  window that changes no page bytes, for example a judging fix, is fine, and
  parity confirms it. *(Decided by the user, 2026-12-07.)*
- `site/` is the gitignored build output, so the source lives in `web/`.
- Workflows must pass `scripts/test/workflows.test.sh` (pinned actions, no
  `${{` in `run:`, and so on).

## Anti-goals (a failure even if it works)

- Pages that need JavaScript to show their content. Agents and `curl` must
  see full pages.
- Any npm install, or any third-party code fetched at build time, in the Site
  job. The job holds the Pages deploy token.
- Stranger-written text reaching HTML without escaping, or reaching an
  attribute that cb today keeps it out of (for example the submission summary
  is never put in an attribute).
- A silent fork: a cb bump that changes the data shape must fail the build,
  not produce a quietly broken page.

## How it works today

`cb feed --out site --base-url URL --at TIME` (`pages::write`):

1. Builds `data` (exactly what it writes as `challenges.json`,
   `site_schema_version` 2): site fields, upcoming, activity, and per
   listed challenge everything the pages render (board, attempts, record,
   context, display, cost, budget, threat_model, prompt, submit_steps,
   patches, ...).
2. Loads `site.toml` as `SiteConfig` (`pages/config.rs`, with validation).
   Some fields the pages use are **not** in `challenges.json`: `theme`,
   `wordmark`, `headline`, `join`, `setup`, the full `upcoming` entries,
   `accent`/`accent_dark` before validation.
3. Renders, as pure functions of `(data, cfg, base_url, generated_at, patch
   texts)`:
   - `index.html` (hub), `404.html`, `people/`, `how/`, `join/`
   - `<slug>/index.html` per challenge with a `page`
   - `<slug>/s/<key>.html`: one page per promoted attempt's diff, using the
     patch text that is also written to `diffs/<slug>/<key>.patch`
   - `agent.md` and `<slug>/agent.md` (the agent briefs, `brief.rs`)
   - `assets/`: `style.css`, `aero.css`, `aero-wall.svg`, `lib.js`,
     `enhance.js`, `research.js`, `instrument-sans.woff2`, and the generated
     `accent.css` and `favicon.svg`
4. `scripts/ci/site.sh` then writes `site/state.json` (open PRs), which
   `enhance.js` fetches.

The render code is about 8 to 9k lines of non-test Rust: `html.rs`
(escaping, `Href`, attribute rules, CSP), `layout`, `hub`, `aero`, `art`,
`challenge`, `chart`, `num`, `people`, `how`, `join`, `judging`, `prompt`,
`submission`, `brief`, `config`, and the page-side helpers in `data.rs` and
`pages.rs`. `script_check.rs` (tests only) scans the shipped scripts for
unsafe sinks.

## Approaches considered

- **A. A small TypeScript generator, no framework (chosen).** Plain TS
  functions, one module per Rust module, built on a port of cb's `html`
  builder, which escapes every value. Node runs it directly. Assets are copied verbatim. A
  parity test compares its output with cb's byte for byte, so "as-is" is
  something we can check.
- **B. Astro or a similar framework.** Nicer components for a later redesign,
  but byte parity is impractical and it pulls a large npm tree into the
  deploy job. Rejected.
- Rejected early: rendering in the browser (agents see empty pages) and
  vendoring the Rust renderer (still Rust page code to maintain, drifting
  from the builder).

## Design

### Layout

```
web/
  build.ts            entry: node web/build.ts --data <dir> --out <dir> --site-toml site.toml --base-url URL
  src/                one module per cb module: html.ts, layout.ts, hub.ts, aero.ts, art.ts,
                      challenge.ts, chart.ts, num.ts, people.ts, how.ts, join.ts, judging.ts,
                      prompt.ts, submission.ts, brief.ts, config.ts, data.ts
  assets/             copied from cb 0.6.3's crates/cb/assets/site/, research.js included,
                      byte-identical at the port
  test/               node --test suites; lib.test.js moves here
  tsconfig.json       strict, for type-checking only (noEmit)
  package.json        devDependencies: typescript only (CI lint job; never the Site job)
```

The name is `web/`, because `site/` is already the gitignored build output.

### Runtime

- Node 24, which strips TypeScript types natively. Source files only use
  erasable syntax (no enums, namespaces or parameter properties), so
  `node web/build.ts` runs with no build step and no dependencies.
- The Site job and the rehearsal job get Node 24 from `actions/setup-node`
  pinned by SHA. The workflow rules allow exactly five pinned actions (W1 in
  `scripts/test/workflows.test.sh`), so that list and the good fixtures are
  updated to add it. *(My call: the runner's preinstalled Node 20 can't run
  TS, and setup-node is first-party.)*
- `tsc --noEmit` and the `web/` tests run in the CI lint job, which is the
  only place `npm ci` runs.
- `site.toml`: the generator parses it itself and applies the same validation
  as `config.rs`. Use either a vendored, zero-dependency TOML parser
  (committed with its licence) or a strict parser for the subset `site.toml`
  uses that rejects anything else. Builder's choice.
- A `site.toml` that is missing, does not parse or fails validation **fails
  the build**, so the last good site stays live. This deliberately differs
  from cb, which prints the problems and renders a default site. Parity has no
  broken-`site.toml` case. *(My call: the generator cannot render the default
  theme anyway, and failing is the safer choice.)*

### Data contract

- Input: a directory `cb feed` wrote. The generator reads `challenges.json`,
  `diffs/**` (patch text for the submission pages) and `site.toml`, and
  nothing else in the repository. It never reads `results.jsonl`, candidates
  or submissions: cb's sanitising stays the only path for stranger text.
- It refuses `site_schema_version` other than 2, and a listed challenge whose
  `submission_mode` is not `patch`, with a clear message.
- The schema version alone does not catch drift. cb 0.4.0 to 0.6.3 all
  changed the page data without bumping it. So two more checks:
  1. **Shape check (`web/src/shape.ts`).** Before rendering, the generator
     checks `challenges.json` against the keys and JSON types the pages read,
     at the site level and per challenge, board entry, attempt and patch. Any
     key that is missing or has the wrong type fails the build and names the
     path. Values are still read leniently once the shape passes: a string
     field may be empty, and a number may be null where cb allows it. A new
     key cb adds is allowed and ignored.
  2. **Fixture inputs regenerated, never committed.** The golden tests (see
     Cutover) run the pinned cb in CI to make their `challenges.json`, so a
     `cb.pin` bump that changes the data shows up as a golden diff or a
     shape failure in the bump PR itself.
  *(My call: both, because either alone leaves a gap.)*
- Treat every field as untrusted JSON of any type, as cb's renderer does
  (`str_of`, `as_f64` and similar fall back to empty or null, never throw).
  Port those helpers exactly.

### What the generator writes

It deletes and rewrites everything cb's renderer owned: every `*.html`,
`agent.md`, `<slug>/agent.md`, `<slug>/s/`, `join/`, `how/`, `people/`,
`404.html` and `assets/`. It leaves `challenges.json`, `feeds/`, `diffs/` and
`state.json` alone. So no stale cb page survives the swap, and an `--out`
outside a cb output dir is refused.

### Security, as cb does it, ported one-to-one

- `html.ts`: the escaping function, the `Href` allowlist type and the
  attribute rules (including counting attributes left out for failing their
  rule, and the build warning), the CSP string, and `accent_css` and
  `favicon_svg` from validated colours. The builder API mirrors cb's (`el`,
  `lit`, `text`, `untrusted`, `a`, ...) rather than a tagged template, so the
  port reads side by side with the Rust source. `Html` is a branded type that
  only `html.ts` can create, so a plain string can never reach the page
  unescaped. `json_script` is not ported, because only research pages use it.
- `script_check`: the tests port the same checks on the shipped scripts (no
  `innerHTML`, `eval`, `document.write`, string-built handlers, ...).
- `scripts/dev/rehearse.sh` R10 already checks the built site for raw markup
  from the hostile cases. It runs `site.sh`, so it covers the new pages
  without changes beyond Node 24 being present.

### Parity: how "as-is" is proven

`scripts/test/web-parity.sh`:

1. Runs the pinned `cb feed` into A, copies A to B, and runs `web/build.ts`
   on B.
2. Requires every file cb's renderer writes (the list above) to be
   byte-identical between A and B, and requires A and B to hold the same set
   of files.
3. Runs over three inputs:
   - this repository at HEAD;
   - a hostile fixture repo built from `scripts/dev/hostile-cases.tsv` text
     placed in `results.jsonl` fields, `context.toml`, `PROMPT.md`, titles
     and patch files;
   - a fixture with edge cases: no record yet, a closed challenge, an
     upcoming entry, an empty board, a long patch past `MAX_PATCH`.
   Fixed `--at`, so the output is deterministic.

The port is done when parity passes on all three. Expected trouble spots:
number formatting (`num.rs`: Rust's float `Display` vs JS `toString`, and
rounding), SVG coordinates in `chart.rs`, UTF-8 character counting in `clip`
(Rust `chars()` counts code points; JS must too, never UTF-16 length), and
`serde_json` pretty-print, wherever JSON is embedded in a page.

### Cutover

1. **PR 1, the port.** `web/`, the parity test, and CI. The lint job gets
   Node 24 and runs `tsc` and the `web/` tests. The parity test runs in a job
   with `get-cb.sh` and `fetch-depth: 0`. setup-node's package-manager cache
   is off everywhere. The W1 change adds setup-node to the pinned list and its
   keys to the `INPUTS` table. The
   Site workflow is unchanged, so production still serves cb's pages.
2. **PR 2, the switch.** `scripts/ci/site.sh` runs `node web/build.ts` after
   `cb feed`, before `state.json`. `site.yml` and the rehearsal job get
   setup-node. The workflow fixtures and the W1 list are updated. Docs:
   `MAINTAINING.md` (site changes are PRs here; cb bumps re-run parity
   while it lives) and the `site.sh` header.
3. **After the switch,** the parity test is retired as a gate, because the
   site is meant to diverge from cb from then on. It is replaced by committed
   golden outputs for the two fixtures (`web/test/golden/`, updated on
   purpose with a `--update` flag), so every visual change shows up as a
   diff in review. Their inputs come from running the pinned cb on the
   fixture repos in CI (see Data contract), never from committed cb output.
   The hostile-fixture "no raw markup" check stays for good.

### Later (not in this work)

- A `cb feed --data-only` flag in the builder, so cb stops rendering pages
  here. Until then cb renders and the generator overwrites, which is harmless.
- Redesign work, as normal PRs against `web/`.

## Left to the builder

- Module boundaries inside `web/src/` beyond "one per cb module", and naming.
- The `site.toml` parser choice (see Runtime).
- How the hostile and edge-case fixtures are generated (a script under
  `scripts/dev/` that writes a throwaway repo is expected).
- The order of porting pages, as long as parity covers each before PR 1
  merges.
