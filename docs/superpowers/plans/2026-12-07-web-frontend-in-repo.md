# improve.blue Frontend in This Repository: Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Port improve.blue's pages from cb 0.6.3's Rust renderer to a TypeScript generator in `web/`. Prove the port is byte-identical with a parity test, then switch the Site workflow to it.

**Architecture:** `cb feed` keeps writing the data (`challenges.json`, `feeds/`, `diffs/`). `node web/build.ts` reads that output plus `site.toml` and rewrites every page, brief and asset cb rendered. `web/src/` mirrors cb's `crates/cb/src/pages/` one module per Rust module, keeping the same function names (in camelCase), so each port can be read side by side with its Rust source. Parity: run the pinned cb, then the generator, and compare bytes.

**Tech Stack:** Node 24.16.0 running TypeScript directly (type stripping, erasable syntax only), `node:test`, `tsc --noEmit` (the only npm dependency, used in CI lint only), bash, jq, GitHub Actions.

**Spec:** `docs/superpowers/specs/2026-12-07-web-frontend-in-repo-design.md`

**Rust source of truth:** the builder repo at tag `cb-v0.6.3` (commit `26c4b33`; run `git -C ../auto-research-challenge-builder fetch --tags` first). Read it with `git -C ../auto-research-challenge-builder show cb-v0.6.3:crates/cb/src/pages/<mod>.rs`. Every task ports named functions from there. "Port" means the same behaviour and the same output bytes. Each Rust module's own `#[cfg(test)] mod tests` is the test list to carry over, where a task says so.

## Global Constraints

- Target is cb 0.6.3. Site work in the builder is frozen until the switch lands. There is no re-sync step.
- `web/` only. `site/` is the gitignored build output and is never source.
- The Site job and the rehearsal job never run `npm`. They only run `node web/build.ts`, with no imports outside `web/` and `node:` built-ins.
- TS uses erasable syntax only: no `enum`, `namespace`, parameter properties or decorators. Imports carry the `.ts` extension. `tsconfig.json`: `strict`, `noEmit`, `allowImportingTsExtensions`, `verbatimModuleSyntax`, `erasableSyntaxOnly`.
- Render only what improve.blue uses: patch submission mode and the `aero` theme. A listed challenge with `submission_mode` ≠ `"patch"`, a `family` of `research`, or `theme` ≠ `"aero"` fails the build: `web: <slug>: <what> is not supported by web/ (cb renders it)`.
- `assets/research.js` is shipped byte for byte as a dead asset.
- A `site.toml` that is missing, does not parse or fails validation fails the build. It never falls back to defaults.
- The generator reads `challenges.json`, `diffs/**` and `site.toml`, and nothing else. It never reads `results.jsonl`, `candidates/` or `submissions/`.
- It refuses `site_schema_version` ≠ 2.
- Strings: anything that counts or cuts "characters" counts Unicode code points (`[...s]`), never `s.length`.
- Commit messages: never quote CI skip markers (`[skip ci]`, `[skip actions]` and similar), not even inside backticks.
- `setup-node` pin: `actions/setup-node@8fccf151e3ba8038c300f83b40c8fd1e94f9c5ce # v7.2.0`. Re-check that this is the `v7.2.0` tag's commit with `gh api repos/actions/setup-node/git/ref/tags/v7.2.0` before using it. Inputs used: `node-version: 24.16.0` and `package-manager-cache: false` only.

## Review Focus

1. **Float formatting.** Rust `{}` on an `f64` never uses an exponent (`1e21` → `1000000000000000000000`, `1e-7` → `0.0000001`), and `{:.N}` rounds ties to even on the exact binary value (`format!("{:.1}", 0.25)` → `0.2`). JS `String()` and `toFixed` do neither. Owned by Task 4 (`rustDisplay` and `rustFixed` tests).
2. **Characters beyond the BMP in stranger text** (emoji, tag characters U+E0000–E007F). `clip`, `clip_words`, `visible` and `stripInvisible` must count code points and strip astral ranges. Owned by Task 1 (`text.test.ts` astral cases) and Task 13 (the hostile fixture).
3. **String ordering.** Rust compares `str` by UTF-8 bytes, and JS `<` compares UTF-16 code units. These disagree when U+E000–U+FFFF meets an astral character. Wherever Rust sorts or compares strings, the port uses `cmpRust`. Owned by Task 1 (`cmpRust` test).
4. **Whitespace semantics.** Rust `trim`/`split_whitespace` use Unicode `White_Space`, which excludes U+FEFF and includes U+0085. JS `trim()` and `\s` include U+FEFF and exclude U+0085. Owned by Task 1 (`rustTrim` and `splitWhitespace` tests).
5. **A stale or wrong `--out`.** Running the generator on a directory cb did not just write must not leave old cb pages beside new ones, or delete unrelated files. Owned by Task 5 (`build.test.ts` out-dir cases).

---

### Task 1: Scaffold `web/`, text and JSON helpers

**Files:**
- Create: `web/package.json`, `web/package-lock.json`, `web/tsconfig.json`, `web/.gitignore` (`node_modules/`)
- Create: `web/assets/*`, copied from `cb-v0.6.3:crates/cb/assets/site/` (`style.css`, `aero.css`, `aero-wall.svg`, `lib.js`, `enhance.js`, `research.js`, `instrument-sans.woff2`)
- Create: `web/test/lib.test.js`, from `cb-v0.6.3:crates/cb/assets/site/test/lib.test.js`, with its require path fixed to `../assets/lib.js`
- Create: `web/src/text.ts`, `web/src/json.ts`
- Test: `web/test/text.test.ts`, `web/test/json.test.ts`, `web/test/assets.test.ts`

**Interfaces:**
- Produces (`text.ts`): `isInvisible(c: number): boolean` (from `patch.rs is_invisible`), `stripInvisible(s: string): string`, `clip(s: string, max: number): string`, `clipWords(s: string, max: number): string`, `plain(md: string): string`, `redactEmails(s: string): string`, `rustTrim(s: string): string`, `rustTrimStart`/`rustTrimEnd`, `splitWhitespace(s: string): string[]`, `charCount(s: string): number`, `cmpRust(a: string, b: string): -1 | 0 | 1`.
- Produces (`json.ts`): `type Json = null | boolean | number | string | Json[] | { [k: string]: Json }`; `get(v: Json, ...path: (string | number)[]): Json` (missing → `null`, like serde's index); `strOf(v: Json): string`; `asF64(v: Json): number | null`; `asU64(v: Json): number | null` (non-negative integers only); `arr(v: Json): Json[]`; `set(v: Json): string | null` (non-empty after `rustTrim`); `finite(v: Json): number | null`.

- [ ] **Step 1: Branch.** Use superpowers:using-git-worktrees to make branch `web-frontend` from `main`.
- [ ] **Step 2: Copy the assets and the lib test.** Write `web/test/assets.test.ts` with test `assets match cb 0.6.3`, which asserts the sha256 of each `web/assets/*` file against a table in the test. Make the table from `git -C ../auto-research-challenge-builder show cb-v0.6.3:<path> | shasum -a 256`. This test is deleted at the switch (Task 17), when assets may start to change.
- [ ] **Step 3: Write the failing text and JSON tests.** Port `patch.rs`'s `is_invisible` tests and the `clip`, `plain` and `redact_emails` tests from `pages.rs`. Add:
  - `clip("a😀b😀c", 3) === "a😀b…"`
  - `stripInvisible("x\u{E0041}y​y") === "xyy"`
  - `rustTrim("﻿a\u0085") === "﻿a"`
  - `splitWhitespace("a\u0085b﻿c")` deep-equals `["a", "b﻿c"]`
  - `cmpRust("￿", "😀") === -1`, while JS `"￿" < "😀"` is `false`
  - `get({a: [1]}, "a", 0) === 1`, `get(null, "x") === null`, `strOf(5) === ""`, `asU64(1.5) === null`, `asU64(-1) === null`, `set("  ") === null`
- [ ] **Step 4: Run and see them fail.** Run `cd web && node --test test/`. Expected: FAIL, modules not found.
- [ ] **Step 5: Implement `text.ts` and `json.ts`.** `isInvisible` is a port of `cb-v0.6.3:crates/cb/src/patch.rs` `is_invisible` (the same set as `scripts/ci/site.sh`'s jq `visible`). `cmpRust` compares code point by code point.
- [ ] **Step 6: Run the tests and see them pass.** `node --test test/` passes, and so does `npx tsc -p web` (after `npm ci` in `web/`, with `typescript` pinned exactly in `package.json`).
- [ ] **Step 7: Commit.** `git commit -m "web: scaffold, cb 0.6.3 assets, text and JSON helpers"`

### Task 2: `html.ts`, the one way markup is made

**Files:**
- Create: `web/src/html.ts`
- Test: `web/test/html.test.ts`

**Interfaces:**
- Consumes: `text.ts`.
- Produces: a branded `type Html = { readonly __html: string }`. Only `html.ts` can create one; `htmlStr(h: Html): string` reads it. Also `concat(parts: Iterable<Html>): Html`, `EMPTY: Html`, `lit(s: string): Html` (runs the `scan` port and throws on failure), `text(s)`, `untrusted(s)`, `untrustedPlain(s)`, `visible(s)`, `el(tag: string, attrs: [string, string][], body: Html): Html`, `a(href: Href | null, body)`, `aAttrs(href, attrs, body)`, `script(src: Href)`, `link(rel: LinkRel, href: Href)` where `type LinkRel = "stylesheet" | "icon" | "preload-font" | "alternate-json" | ...` mirrors Rust's `LinkRel`/`Mime` variants as string literals, `avatar(src, cls, px)`, `svgAvatar(src, cls, x, y, size)`, `blankIcon()`, `CSP: string`, `cspMeta()`, `accentCss(light: Rgb, dark: Rgb): string`, `faviconSvg(accent: Rgb): string`, `caption`, `wrappedTable`, `tableWrap`, `stackTable`, `stackCol`, `stackRow`, `stackRowHead`, `stackCell`, `ident(s): string | null`, `droppedSoFar(): number`.
- `class Href` with a private constructor and static builders mirroring Rust's: `asset(path, depth)`, `absoluteAsset(baseUrl, path)`, `internal(path, depth)`, `pr(repo, n)`, and every other builder in `cb-v0.6.3:crates/cb/src/pages/html.rs` `impl Href`, with the same names in camelCase. Each builder returns `Href | null` exactly where Rust returns `Option`. `class Repo { static parse(s): Repo | null }`. `type Rgb = readonly [number, number, number]`.
- `json_script` is **not** ported: no page that `web/` renders uses it (cb only uses it for research pages).

- [ ] **Step 1: Write the failing tests.** Port every test in `html.rs`'s `mod tests` except `json_script`'s. A Rust `panics(...)` becomes `assert.throws(...)`.
- [ ] **Step 2: Run them and see them fail.** `node --test test/html.test.ts`
- [ ] **Step 3: Implement `html.ts`.** Port `TAGS`, `SVG`, `VOID`, `ATTRS`, `ARIA_IDREFS`, `Val` and `On` as frozen literal tables, word for word. A Rust `assert!` becomes `throw new Error(...)`, a programming error. The attribute-drop counter is a module-level `let`.
- [ ] **Step 4: Run them and see them pass.** All html tests pass, and so does `tsc`.
- [ ] **Step 5: Commit.** `git commit -m "web: html.ts, escaping, allowlists and Href from cb 0.6.3"`

### Task 3: `config.ts`, `site.toml`

**Files:**
- Create: `web/src/config.ts`, `web/src/toml.ts`
- Test: `web/test/config.test.ts`

**Interfaces:**
- Produces: `type Theme = "plain" | "aero"`; `type Upcoming = { slug, title, oneLine, when, link: string | null }` (fields as in Rust's `Upcoming`); `type SiteConfig` with every field of Rust's `SiteConfig` in camelCase; `parseSiteToml(src: string): SiteConfig`, which throws `Error` with the problems joined by `\n`, each worded as Rust's `parse` words them; `loadSiteConfig(path: string): SiteConfig`, which throws on missing or invalid, prefixing `site.toml: `; `accents(cfg): [Rgb, Rgb]`; `isRepo(s)`, `isLink(s)`, `isExternal(s)`, `contrast(a, b): number | null`; and the colour constants.
- `toml.ts`: `parseToml(src: string): Record<string, unknown>`. A strict parser for exactly what `site.toml` uses: `[table]`, `[[array-of-tables]]`, bare keys, basic `"..."` and literal `'...'` strings, `"""` multi-line strings (with a newline right after the opening quotes trimmed), arrays of strings, booleans and integers, `#` comments. Anything else throws `toml: line N: unsupported syntax`. *(Builder's choice made: a subset parser, with no vendored code to audit.)*

- [ ] **Step 1: Write the failing tests.** Port `config.rs`'s tests. Where Rust asserts that `load` falls back to the default, assert that `loadSiteConfig` throws instead. Add these:
  - this repo's `site.toml` parses to `theme: "aero"`, `repo: "Ryun1/cardano-pq-challenges"`, a two-line `wordmark` and one upcoming entry with slug `zkposp-guest-cycles`;
  - `parseToml("a = 1.5")` throws `unsupported syntax`;
  - `parseToml('a = """\nx\ny"""')` gives `{a: "x\ny"}`.
- [ ] **Step 2: Run them and see them fail.**
- [ ] **Step 3: Implement `toml.ts` and `config.ts`.**
- [ ] **Step 4: Run them and see them pass.**
- [ ] **Step 5: Commit.** `git commit -m "web: site.toml parser and validation (fails the build, no defaults)"`

### Task 4: Numbers, data helpers, judging and prompt text

**Files:**
- Create: `web/src/num.ts`, `web/src/data.ts`, `web/src/judging.ts`, `web/src/prompt.ts`
- Test: `web/test/num.test.ts`, `web/test/data.test.ts`, `web/test/judging.test.ts`, `web/test/prompt.test.ts`

**Interfaces:**
- Produces (`num.ts`): `rustDisplay(v: number): string` (Rust's `{}` for an `f64`: the shortest round-trip digits, never an exponent, and `-0` → `"-0"`, `NaN` → `"NaN"`, `Infinity` → `"inf"`); `rustFixed(v: number, d: number): string` (Rust's `{:.d}`: exact decimal expansion of the binary value, ties to even); and every `pub(crate)` function of `num.rs` in camelCase with the same signatures (`Option` becomes `| null`, a tuple becomes a tuple type). Within `num.ts`, all use of Rust `format!` goes through `rustDisplay`/`rustFixed`, never `String(n)` or `toFixed`.
- Produces (`data.ts`): the page-side helpers only: `displayName(c: Json): string`, `ada(lovelace: number): string`, `costOf(c): [number, number] | null`, `adaCost(c): [number, number] | null`, `submissionId(v): string | null`, `isCommit(s): boolean`.
- Produces (`judging.ts`, `prompt.ts`): every `pub(crate)` item of `judging.rs` and `prompt.rs`, with the constants copied verbatim and `Audience` as `"human" | "agent"` (matching Rust's variants).

- [ ] **Step 1: Write the failing tests.** Port the tests of `num.rs`, `judging.rs` and `prompt.rs`, and `data.rs`'s tests for the helpers above. Add:
  - `rustDisplay(1e21) === "1000000000000000000000"`, `rustDisplay(1e-7) === "0.0000001"`, `rustDisplay(0.1 + 0.2) === "0.30000000000000004"`, `rustDisplay(1) === "1"`
  - `rustFixed(0.25, 1) === "0.2"`, `rustFixed(0.35, 1) === "0.3"` (0.35 is below the tie in binary), `rustFixed(2.5, 0) === "2"`, `rustFixed(1e21, 2) === "1000000000000000000000.00"`
- [ ] **Step 2: Run them and see them fail.**
- [ ] **Step 3: Implement.** For `rustFixed`, derive the exact decimal digits from the float's bits with `BigInt` (mantissa × 2^exponent), then round half to even at `d` places.
- [ ] **Step 4: Run them and see them pass.**
- [ ] **Step 5: Commit.** `git commit -m "web: number formatting as Rust prints it, data/judging/prompt helpers"`

### Task 5: `build.ts` and the parity harness

**Files:**
- Create: `web/build.ts`, `web/src/site.ts`
- Create: `scripts/test/web-parity.sh`
- Test: `web/test/build.test.ts`

**Interfaces:**
- CLI: `node web/build.ts --data <dir> --site-toml <path> --base-url <url>`. It writes into `<dir>` in place. Exit 0 on success. On failure it prints `web: <message>` to stderr and exits 1, and writes nothing if the failure comes before rendering.
- Produces (`site.ts`): `const OWNED: readonly string[]`, the cb-rendered paths the generator deletes and rewrites: `index.html`, `404.html`, `agent.md`, `assets/`, `join/`, `how/`, `people/`, and per listed slug `<slug>/index.html`, `<slug>/agent.md`, `<slug>/s/`. Also `build(dataDir: string, cfg: SiteConfig, baseUrl: string): void`, and `type Page = { path: string; body: string }`. A `render(data, cfg, base, patches): Page[]` registry that later tasks add page functions to.
- `scripts/test/web-parity.sh [--repo DIR] [--only GLOB]`. It needs `cb` on `PATH` (the pinned one, from `scripts/get-cb.sh`). It runs `cb feed --root DIR/challenges --out A --base-url https://improve.blue --at 2026-12-07T00:00:00Z`, then copies A to B, runs `node web/build.ts --data B --site-toml DIR/site.toml --base-url https://improve.blue`, and runs `diff -r` restricted to `OWNED` (or `--only`). It also checks that A and B hold the same file list. `--repo` defaults to this repo. It exits 0 only on full equality, and otherwise prints each differing path and the first 40 lines of `diff -u`.

- [ ] **Step 1: Write the failing build tests.**
  - `refuses a dir without challenges.json`: the generator exits 1 with `web: <dir> is not cb feed output (no challenges.json)`, and the dir is untouched.
  - `refuses schema 3`: exits 1 with `site_schema_version 3`.
  - `refuses inplace`: a challenge with `submission_mode: "inplace"` makes it exit 1 with the Global Constraints message.
  - `removes stale owned files only`: a fake output with `how/old.html`, `feeds/x.json` and `extra.txt` keeps `feeds/x.json` and `extra.txt`, and drops `how/old.html`.
  - `bad site.toml writes nothing`: an invalid `site.toml` makes it exit 1 with every pre-existing file unchanged (compare mtimes and contents).
- [ ] **Step 2: Run them and see them fail.**
- [ ] **Step 3: Implement `build.ts` and `site.ts`.** Writing assets covers the seven copied files, plus `assets/accent.css` from `accentCss` and `assets/favicon.svg` from `faviconSvg`.
- [ ] **Step 4: Run the build tests and parity on assets.** `node --test web/test/build.test.ts` passes. `scripts/get-cb.sh && PATH="$PWD/.cb/bin:$PATH" scripts/test/web-parity.sh --only 'assets/*'` exits 0.
- [ ] **Step 5: Commit.** `git commit -m "web: build entry, owned-file sweep, parity harness (assets identical)"`

### Task 6: Layout and the 404 page

**Files:**
- Create: `web/src/layout.ts`
- Modify: `web/src/site.ts` (register `404.html`)
- Test: `web/test/layout.test.ts`

**Interfaces:**
- Produces: `type Shell = { cfg, menu: MenuItem[], depth, title, description: string | null, scripts: Href[], alternates: Href[], home: boolean, generatedAt: string }`. There is no `data` field, because no ported page uses `json_script`. Also `type MenuItem` (Rust's fields), `menuItems(data: Json, cfg, depth): MenuItem[]`, `page(shell: Shell, main: Html): string`, `notFound(cfg, baseUrl, generatedAt): string`, and the path constants `ACCENT`, `AERO`, `AERO_WALL`, `FAVICON`.

- [ ] **Step 1: Write the failing tests.** Port `layout.rs`'s render tests for `page`, `menu_items` and `not_found`, but not its test-only `check_links`/`structure_problems` helpers (Task 18 ports those).
- [ ] **Step 2: Run them and see them fail.**
- [ ] **Step 3: Implement `layout.ts`.** Register `404.html`.
- [ ] **Step 4: Run the tests and parity.** Tests pass. `web-parity.sh --only 404.html` exits 0.
- [ ] **Step 5: Commit.** `git commit -m "web: page shell and 404 (parity)"`

### Task 7: Shared visuals: `aero`, `art`, `chart`

**Files:**
- Create: `web/src/aero.ts`, `web/src/art.ts`, `web/src/chart.ts`
- Test: `web/test/aero.test.ts`, `web/test/art.test.ts`, `web/test/chart.test.ts`

**Interfaces:**
- Produces: `type WinIcon` (string literals for Rust's variants), `window(id, title, icon, body): Html`, `cards(challenges: Json[], upcoming: Json[], propose: Href | null): Html`; `type Mode` and `seed(s: string): bigint`, `mesh(...)` with Rust's parameters; `type ChartSize` and the chart's public render function(s), with the same names and parameters as in `chart.rs`.
- `art.ts`: Rust's `Rng(u64)` uses wrapping `u64` arithmetic. Port it with `BigInt` and `& 0xFFFF_FFFF_FFFF_FFFFn`, never with `number`. `round1` and every coordinate string go through `num.ts`'s `rustDisplay`.

- [ ] **Step 1: Write the failing tests.** Port the tests of these three modules, plus `seed("aiken-lms")` equal to the value Rust gives. Get that value by running `cargo test -p cb seed -- --nocapture`, or from a one-off `println!` in a scratch builder checkout. Record it in the test.
- [ ] **Step 2: Run them and see them fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run them and see them pass.**
- [ ] **Step 5: Commit.** `git commit -m "web: aero windows and cards, art mesh, record chart"`

### Task 8: The hub

**Files:**
- Create: `web/src/hub.ts`
- Modify: `web/src/site.ts` (register `index.html`, the `hub_page` wrapper from `pages.rs`)
- Test: `web/test/hub.test.ts`

**Interfaces:**
- Produces: `hub(data: Json, cfg): Html`, plus `badge`, `timeHtml`, `times`, `people`, `hasRecord`, `holder`, `standing`, `mini`, `pill`, `section` and `NO_ONE_YET`, as in `hub.rs` (other modules use them).
- Port only the `hub_aero` path. `hub` throws the Global Constraints error if `cfg.theme !== "aero"`.

- [ ] **Step 1: Write the failing tests.** Port `hub.rs`'s tests that use an aero config. Skip the plain-theme ones, and list each skipped test's name in a comment.
- [ ] **Step 2: Run them and see them fail.**
- [ ] **Step 3: Implement `hub.ts`.** Register `index.html`.
- [ ] **Step 4: Run the tests and parity.** `web-parity.sh --only index.html` exits 0.
- [ ] **Step 5: Commit.** `git commit -m "web: hub (parity)"`

### Task 9: The challenge page

**Files:**
- Create: `web/src/challenge.ts`
- Modify: `web/src/site.ts` (register `<slug>/index.html` for each challenge with a `page`, the `challenge_page` wrapper in `pages.rs`)
- Test: `web/test/challenge.test.ts`

**Interfaces:**
- Produces: `challengePage(c: Json, data: Json, cfg, generatedAt: string, baseUrl: string): Html`, `metricLabel`, `betterWords`, `person(login, crowned)`, `codeText`, `publicRepo`, `copyButton`.
- Do not port the `research_*` functions, `research_page` or `research_data`.

- [ ] **Step 1: Write the failing tests.** Port the patch-mode tests from `challenge.rs`.
- [ ] **Step 2: Run them and see them fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run the tests and parity.** `web-parity.sh --only '*/index.html'` exits 0 for `aiken-lms` and `plutus-slh-dsa`.
- [ ] **Step 5: Commit.** `git commit -m "web: challenge page, patch mode (parity)"`

### Task 10: Submission pages

**Files:**
- Create: `web/src/submission.ts`
- Modify: `web/src/site.ts` (the loop in `pages::write` over promoted attempts with a `diff`, first one per diff, reading the patch text from `<data>/diffs/<slug>/<key>.patch` as UTF-8)
- Test: `web/test/submission.test.ts`

**Interfaces:**
- Produces: `DEPTH = 2`, `pagePath(slug: string, diff: string): string | null`, `submissionPage(c: Json, a: Json, patch: string, cfg): Html`.

- [ ] **Step 1: Write the failing tests.** Port `submission.rs`'s tests.
- [ ] **Step 2: Run them and see them fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run the tests and parity.** `web-parity.sh --only '*/s/*'` exits 0, which covers all 10 pages.
- [ ] **Step 5: Commit.** `git commit -m "web: submission pages (parity)"`

### Task 11: People, How it works, Bring your agent

**Files:**
- Create: `web/src/people.ts`, `web/src/how.ts`, `web/src/join.ts`
- Modify: `web/src/site.ts` (register `people/`, `how/` and `join/`, the `*_doc` wrappers in `pages.rs`)
- Test: `web/test/people.test.ts`, `web/test/how.test.ts`, `web/test/join.test.ts`

**Interfaces:**
- Produces: `peoplePage(challenges: Json[], cfg): Html`, `howPage(data: Json, cfg): Html`, `joinPage(challenges: Json[], cfg): Html`, and each module's `TITLE` and `DESCRIPTION`, copied verbatim.

- [ ] **Step 1: Write the failing tests.** Port the three modules' tests. People ordering uses `cmpRust` wherever Rust compares strings.
- [ ] **Step 2: Run them and see them fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run the tests and parity.** `web-parity.sh --only 'people/*' --only 'how/*' --only 'join/*'` exits 0 (`--only` repeats).
- [ ] **Step 5: Commit.** `git commit -m "web: people, how it works, bring your agent (parity)"`

### Task 12: Agent briefs

**Files:**
- Create: `web/src/brief.ts`
- Modify: `web/src/site.ts` (register `agent.md` and `<slug>/agent.md`)
- Test: `web/test/brief.test.ts`

**Interfaces:**
- Produces: `challengeBrief(c: Json, cfg, baseUrl: string): string`, `siteBrief(data: Json, cfg, baseUrl: string): string`, `login(v: Json): string | null`, `limitRows(c): [string, string][]`.

- [ ] **Step 1: Write the failing tests.** Port `brief.rs`'s tests.
- [ ] **Step 2: Run them and see them fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run full parity on this repo.** `web-parity.sh`, with no `--only`, exits 0: every owned file is identical and the file lists match.
- [ ] **Step 5: Commit.** `git commit -m "web: agent briefs; full parity on this repository"`

### Task 13: Hostile and edge-case fixtures

**Files:**
- Create: `scripts/dev/web-fixture.sh`
- Modify: `scripts/test/web-parity.sh` (add `--all`, which runs this repo and both fixtures)
- Test: parity over the fixtures

**Interfaces:**
- `scripts/dev/web-fixture.sh <hostile|edge> <dir>` writes a throwaway git repo to `<dir>`. It starts from `git archive HEAD` of this repo (with `challenges/`, `site.toml` and `candidates/` if present), then mutates the copy and commits, so `cb feed`'s `git hash-object` checks work.
  - **hostile:** every non-comment needle from `scripts/dev/hostile-cases.tsv`, plus `</script><img src=x onerror=alert(1)>`, `"><svg onload=x>`, a U+202E bidi override, a U+E0041 tag character, `😀`×300 and a 10 000-character line. They go into aiken-lms's last promoted `results.jsonl` entry's `by`, `model`, `harness` and `summary`, into `context.toml` display strings, `PROMPT.md`, the README title, and that entry's patch file body. After editing a patch, it rewrites the entry's `patch_sha` to the new `git hash-object`.
  - **edge:** `plutus-slh-dsa` set to `status = "closed"`; aiken-lms's `results.jsonl` cut to the baseline line only (no record, empty board); a patch padded past 512 KiB (cb's `MAX_PATCH`); a second `[[upcoming]]` entry.

- [ ] **Step 1: Write the fixture script.** Run `scripts/test/web-parity.sh --all`. Expected: FAIL, or PASS. Any failure is a port bug in an earlier module: fix it there, with a unit test in that module's test file that pins the case.
- [ ] **Step 2: Iterate until all three pass.** `web-parity.sh --all` exits 0.
- [ ] **Step 3: Check that the hostile fixture actually reached the pages.** `grep -c 'onerror' B/aiken-lms/index.html` is 0 raw, and `&lt;/script&gt;` appears at least once, so the needles really landed.
- [ ] **Step 4: Commit.** `git commit -m "web: hostile and edge fixtures; parity on all three"`

### Task 14: Shape check on `challenges.json`

**Files:**
- Create: `web/src/shape.ts`
- Modify: `web/src/site.ts` (call `checkShape` before rendering)
- Test: `web/test/shape.test.ts`

**Interfaces:**
- Produces: `checkShape(data: Json): string[]`, which returns problems as `<json path>: expected <type>, got <type|missing>`, where `type` is one of `string`, `number`, `integer`, `boolean`, `array`, `object` and `|null`. `build` fails on a non-empty list, printing every line.
- The schema is a literal object in `shape.ts`. It lists every key any `web/src` module reads, at the site level and per challenge, `board[]`, `attempts[]`, `patches[]`, `record`, `baseline`, `context`, `display`, `cost`, `budget`, `judging` and `upcoming[]`, each with the type cb 0.6.3 writes (as observed in `challenges.json` for this repo and both fixtures, where `null` is allowed only if it is observed or Rust writes `Option`). Unknown keys are allowed.

- [ ] **Step 1: Write the failing tests.**
  - `this repo's challenges.json has no problems` (from a fresh `cb feed`; skipped when `cb` is not on `PATH`).
  - `a renamed key fails`: delete `challenges[0].board` and expect `challenges[0].board: expected array, got missing`.
  - `a retyped key fails`: set `challenges[0].record.value = "1"` and expect `challenges[0].record.value: expected number|null, got string`.
  - `extra keys pass`.
- [ ] **Step 2: Run them and see them fail.**
- [ ] **Step 3: Implement.** Build the key list by grepping `web/src` for `get(`/`strOf(`/`asF64(` paths. Add a test `every key read is in the schema`, which runs that grep and compares.
- [ ] **Step 4: Run the tests and see them pass.** `web-parity.sh --all` still exits 0.
- [ ] **Step 5: Commit.** `git commit -m "web: fail the build when challenges.json changes shape"`

### Task 15: Script scan

**Files:**
- Create: `web/test/script-check.test.ts`, `web/test/script-check/scan.ts`
- Test: itself

**Interfaces:**
- Port `cb-v0.6.3:crates/cb/src/pages/script_check.rs` (the tokenizer, the `Expect` rows for `lib.js`, `enhance.js` and `research.js`, `BASE`, `WINDOW_NAMES`, `ALLOWED_TAGS`, `ALLOWED_ATTRS` and `PIN_WORDS`) to `scan(source: string, row: Expect): string[]`. Port its tests, including the negative cases. Add test `the shipped scripts are exactly lib.js, enhance.js, research.js` against `web/assets/*.js`.

- [ ] **Step 1: Write the ported tests.** Run them. Expected: FAIL (no `scan`).
- [ ] **Step 2: Implement `scan.ts`.**
- [ ] **Step 3: Run them.** They pass for all three shipped scripts, and every negative case is refused.
- [ ] **Step 4: Commit.** `git commit -m "web: scan the shipped scripts as cb's tests do"`

### Task 16: CI for the port (end of PR 1)

**Files:**
- Modify: `scripts/test/workflows.test.sh` (`PINNED` gains the setup-node line; `INPUTS` gains `'actions/setup-node' => %w[node-version package-manager-cache]`; W14 requires `package-manager-cache` to be `false` on setup-node)
- Modify: `.github/workflows/ci.yml`, plus its byte copy `scripts/test/fixtures/workflows/good/ci.yml`
- Create: a fixture case `scripts/test/fixtures/workflows/w14-setup-node-cache-on/` (expects `W14`)
- Modify: `scripts/test/lint.sh` (adds step 6, the `web/` checks, run when `node` ≥ 24 is present: `npm ci --prefix web --ignore-scripts`, `npx --prefix web tsc -p web`, `node --test web/test/`)

**Interfaces:**
- `ci.yml` lint job: setup-node is added before `scripts/test/lint.sh`.
- `ci.yml` gets a new job `web-parity`: `runs-on: ubuntu-24.04`, `timeout-minutes: 15`, checkout with `fetch-depth: 0` and `persist-credentials: false`, setup-node, `scripts/get-cb.sh --github-path`, then `scripts/test/web-parity.sh --all`.

- [ ] **Step 1: Add the failing fixture case.** Add the W14 fixture case. Run `scripts/test/workflows.test.sh --self-test`. Expected: FAIL (rule not implemented).
- [ ] **Step 2: Implement the rule.** Implement the `PINNED`/`INPUTS`/W14 changes. Edit `ci.yml` and copy it into `good/`.
- [ ] **Step 3: Run the lint.** `scripts/test/lint.sh` exits 0, with the workflow tests, actionlint, shellcheck on the two new scripts and the `web/` checks all passing.
- [ ] **Step 4: Commit, push and open PR 1.** Commit with `git commit -m "ci: type-check, test and parity-check web/"`. Push and open PR 1, "web: improve.blue's pages, ported from cb 0.6.3 (not yet live)". Wait for green CI. The user merges.

### Task 17: The switch (PR 2)

**Files:**
- Modify: `scripts/ci/site.sh` (after the `cb feed` line and its `index.html` check: `node web/build.ts --data site --site-toml site.toml --base-url "$SITE_URL"`, under `set -e`; the header gains step 1b describing it)
- Modify: `.github/workflows/site.yml`, plus its byte copy `scripts/test/fixtures/workflows/good/site.yml` (setup-node in `build`, before `scripts/ci/site.sh`)
- Modify: `.github/workflows/ci.yml`, plus `good/ci.yml` (setup-node in `rehearsal`)
- Modify: `MAINTAINING.md` (a "The site" section: pages live in `web/`, a change is a PR here, `web-parity.sh` must stay green until Task 18 retires it, and a cb bump runs `web-parity.sh --all` and the shape check)
- Modify: `scripts/dev/bump-cb.sh` (afterwards it prints `now run scripts/test/web-parity.sh --all`)

- [ ] **Step 1: Run the rehearsal locally.** `scripts/dev/rehearse.sh` passes, including R10's raw-markup check on the site that `site.sh` now builds with `web/`.
- [ ] **Step 2: Run the lint.** `scripts/test/lint.sh` passes.
- [ ] **Step 3: Commit, push and open PR 2.** Commit with `git commit -m "site: build the pages with web/ (identical output)"`. Push and open PR 2. After the user merges, check the Site run: it is green, and `curl -s https://improve.blue/ | grep -c 'improve.blue'` and `curl -s https://improve.blue/aiken-lms/ | grep -c 'Cost per check'` are both non-zero. A whole-page hash cannot be compared, because each build stamps its own time. Byte identity is what CI's parity job already proved for the same commit.

### Task 18: After the switch: goldens, link check, parity retired (PR 3)

**Files:**
- Create: `web/test/golden.test.ts`, `web/test/golden/{repo,hostile,edge}/` (the owned files only), `web/test/links.ts`
- Modify: `.github/workflows/ci.yml` and `good/ci.yml` (`web-parity` becomes `web-golden`: `get-cb.sh`, then `node --test web/test/golden.test.ts`)
- Delete: `web/test/assets.test.ts`, `scripts/test/web-parity.sh`'s use in CI (keep the script for local comparisons)

**Interfaces:**
- `golden.test.ts`: for each fixture, it runs `cb feed` (the pinned one, on `PATH`) and the generator into a temp dir and compares owned files with `web/test/golden/<name>/`. With `WEB_GOLDEN_UPDATE=1` it rewrites the goldens instead. The inputs always come from cb at test time, never from committed cb output.
- `links.ts`: port `layout.rs`'s `check_links(out, base_url)` and `structure_problems(html)`. The golden test asserts both return `[]` for every built page, and that the hostile build contains no raw `<script` other than the `src=` ones and no `onerror=`.

- [ ] **Step 1: Write `golden.test.ts`.** Run it. Expected: FAIL, because there are no goldens yet.
- [ ] **Step 2: Generate the goldens.** Run `WEB_GOLDEN_UPDATE=1 node --test web/test/golden.test.ts`. Check that `git diff --stat` shows only `web/test/golden/`, then commit with `git commit -m "web: golden pages for the repo and both fixtures"`.
- [ ] **Step 3: Port the link and structure checks.** Run them. Expected: PASS on all goldens.
- [ ] **Step 4: Change CI and delete the asset hash test.** `scripts/test/lint.sh` passes.
- [ ] **Step 5: Commit, push and open PR 3.** `git commit -m "web: goldens and link checks replace the cb parity gate"`. Push and open PR 3.
