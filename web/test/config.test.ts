import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { parseToml } from "../src/toml.ts";
import {
  parseSiteToml,
  loadSiteConfig,
  accents,
  contrast,
  isRepo,
  isLink,
  isExternal,
  PAPER_LIGHT,
  SURFACE_LIGHT,
  PAPER_DARK,
  SURFACE_DARK,
  AERO_PAPER_LIGHT,
  AERO_PAPER_DARK,
  AERO_SURFACE_DARK,
  DEFAULT_ACCENT,
  MIN_CONTRAST,
} from "../src/config.ts";
import { Href } from "../src/html.ts";
import { parseRgb } from "../src/config-rules.ts";

const problems = (src: string): string[] => {
  try {
    parseSiteToml(src);
  } catch (e) {
    return (e as Error).message.split("\n");
  }
  assert.fail(`parsed: ${src}`);
};
const T = '[site]\ntitle = "t"\n';

test("toml: the subset", () => {
  assert.throws(() => parseToml("a = 1.5"), /unsupported syntax/);
  assert.deepEqual(parseToml('a = """\nx\ny"""'), { a: "x\ny" });
  assert.deepEqual(
    parseToml(
      "# c\n[t]\na = 'lit\\n' # c\nb = [\"x\", 'y',\n  # c\n  \"z\",\n]\nc = true\nd = -12\n[[u]]\nk = \"\\u00e9\\t\"\n[[u]]\nk = \"2\"\n",
    ),
    { t: { a: "lit\\n", b: ["x", "y", "z"], c: true, d: -12 }, u: [{ k: "é\t" }, { k: "2" }] },
  );
  for (const bad of ["a = 1.5", "a.b = 1", "[a.b]", "a = {}", "a = '''x'''", "a = 2024-01-01", "a = [[1]]", "a = 0x1", "a = nan", "a = 1 2", "a"]) {
    assert.throws(() => parseToml(bad), /^Error: toml: line 1: /, bad);
  }
  assert.throws(() => parseToml("a = 1\na = 2"), /line 2: duplicate key/);
  assert.throws(() => parseToml("[a]\n[a]"), /line 2: duplicate table/);
  assert.throws(() => parseToml('a = "x\ny"'), /line 1/);
  assert.throws(() => parseToml('a = "\\q"'), /line 1/);
  assert.throws(() => parseToml('a = "\\ud800"'), /line 1/);
  assert.throws(() => parseToml('a = "unterminated'), /line 1/);
  assert.throws(() => parseToml('a = "x\u0001"'), /line 1/);
  assert.equal(Object.getPrototypeOf(parseToml('__proto__ = "x"')), Object.prototype);
  assert.deepEqual(Object.keys(parseToml('__proto__ = "x"')), ["__proto__"]);
});

test("site.toml parses and defaults", () => {
  const c = parseSiteToml(
    '[site]\ntitle = "PQ"\nrepo = "Ryun1/cardano-pq-challenges"\naccent = "#5B3FD1"\naccent_dark = "#b4a6ff"\nsetup = ["scripts/get-cb.sh"]\n\n[[upcoming]]\nslug = "plutus-slh-dsa"\ntitle = "SLH-DSA"\none_line = "x"\n',
  );
  assert.equal(c.title, "PQ");
  assert.equal(c.accent, "#5b3fd1");
  assert.equal(c.publicRepo, true);
  assert.equal(c.upcoming[0]!.slug, "plutus-slh-dsa");
  assert.equal(c.upcoming[0]!.link, null);
  assert.equal(c.upcoming[0]!.when, "");
  const d = parseSiteToml(T);
  assert.deepEqual([d.intro, d.repo, d.accent, d.accentDark, d.setup, d.theme], ["", null, "#0f6b7a", "#5cc3d1", [], "plain"]);
});

test("site.toml refusals", () => {
  const up = (extra: string) => `${T}[[upcoming]]\n${extra}`;
  for (const [src, needle] of [
    ['[site]\ntitle = ""\n', "title"],
    [`${T}repo = "a/b/c"\n`, "repo"],
    [`${T}accent = "#ffff00"\n`, "accent"],
    [`${T}accent = "red"\n`, "accent"],
    [`${T}setup = ["a\\nb"]\n`, "setup"],
    [`${T}setup = ["get-cb   # fetch cb"]\n`, "setup[0]: no #"],
    [`${T}setup = ["get-cb > log"]\n`, "setup[0]: no #"],
    [`${T}logo = "x"\n`, "logo"],
    [up('slug = "x"\ntitle = "t"\none_line = "o"\n'), "slug"],
    [up('slug = "abc"\ntitle = "t"\none_line = "o"\nlink = "javascript:alert(1)"\n'), "link"],
    ["[site]\ntitle = 3\n", "title"],
    ["", "site"],
    [`${T}[x]\n`, "x"],
    [`${T}public_repo = "yes"\n`, "public_repo"],
    [`${T}setup = "x"\n`, "setup"],
    [up('slug = "abc"\ntitle = "t"\n'), "one_line"],
  ] as const) {
    const e = problems(src).join("; ");
    assert.ok(e.includes(needle), `${src}: ${e}`);
  }
  assert.deepEqual(problems(`${T}setup = ["a","b","c","d","e"]\n`), ["setup: at most 4 items"]);
  assert.deepEqual(problems(`${T}logo = 1\n`).length, 1);
});

test("loadSiteConfig throws on missing or broken, prefixed site.toml: ", () => {
  const dir = mkdtempSync(join(tmpdir(), "site-toml-"));
  assert.throws(() => loadSiteConfig(join(dir, "site.toml")), /^Error: site\.toml: /);
  writeFileSync(join(dir, "site.toml"), "[site]\ntitle = 3\n");
  assert.throws(() => loadSiteConfig(join(dir, "site.toml")), /^Error: site\.toml: site: title/);
  writeFileSync(join(dir, "site.toml"), `${T}accent = "red"\nsetup = ["a#"]\n`);
  assert.throws(() => loadSiteConfig(join(dir, "site.toml")), /^Error: site\.toml: accent: #rrggbb\nsite\.toml: setup\[0\]/);
  writeFileSync(join(dir, "site.toml"), T);
  assert.equal(loadSiteConfig(join(dir, "site.toml")).title, "t");
});

test("headline, wordmark, join", () => {
  const c = parseSiteToml('[site]\ntitle = "T"\nheadline = "Make it cheap."\nwordmark = """\n█▀█ █▀█\n█▀▀ ▀▀█\n"""\njoin = "scripts/join.sh"\n');
  assert.equal(c.headline, "Make it cheap.");
  assert.equal(c.wordmark, "█▀█ █▀█\n█▀▀ ▀▀█\n");
  assert.equal(c.join, "scripts/join.sh");
  const d = parseSiteToml('[site]\ntitle = "T"\n');
  assert.deepEqual([d.headline, d.wordmark, d.join], [null, null, null]);
  const five = "ab\n".repeat(5);
  for (const [extra, needle] of [
    [`headline = "${"x".repeat(121)}"`, "headline"],
    ['headline = "a\\u202Eb"', "headline"],
    [`wordmark = """\n${five}"""`, "wordmark"],
    [`wordmark = "${"x".repeat(61)}"`, "wordmark"],
    ['wordmark = "a\\tb"', "wordmark"],
    ['wordmark = "a…b"', "wordmark"],
    ['wordmark = ""', "wordmark"],
    ['wordmark = " \\n "', "wordmark"],
    ['headline = " "', "headline"],
  ] as const) {
    const e = problems(`[site]\ntitle = "T"\n${extra}\n`).join("; ");
    assert.ok(e.startsWith(needle), `${extra}: ${e}`);
  }
  assert.equal(problems('[site]\ntitle = "T"\nheadline = "a\\u202Eb"\n')[0], "headline: U+202E is a control or bidi character");
});

test("a join path outside scripts is refused", () => {
  for (const bad of ["../x.sh", "scripts/x", "scripts/.sh", "/scripts/x.sh", "scripts/a/b.sh", "scripts/X.sh", "scripts/x.sh "]) {
    const e = problems(`[site]\ntitle = "T"\njoin = "${bad}"\n`).join("; ");
    assert.ok(e.startsWith("join:"), `${bad}: ${e}`);
  }
  assert.doesNotThrow(() => parseSiteToml('[site]\ntitle = "T"\njoin = "scripts/join_pq-2.sh"\n'));
});

// A fixed copy of the shape of this repo's site.toml, so renaming the repository or editing
// upcoming[] does not touch these assertions.
const LIKE_THIS_REPO = `[site]
title = "Example"
intro = "Example runs open research challenges."
repo = "example/example"
accent = "#1d5fd6"
accent_dark = "#7fb0ff"
theme = "aero"
setup = ["scripts/get-cb.sh", 'export PATH="$PWD/.cb/bin:$PATH"']
headline = "A headline."
join = "scripts/join.sh"
wordmark = """
█▀▀ ▀▄▀
██▄ █ █"""

[[upcoming]]
slug = "later-one"
title = "A later one"
one_line = "One line."
when = "Later"
link = "https://github.com/example/example/issues/1"
`;

test("a site.toml shaped like this repo's parses", () => {
  const c = parseSiteToml(LIKE_THIS_REPO);
  assert.equal(c.theme, "aero");
  assert.equal(c.repo, "example/example");
  assert.equal(c.wordmark!.split("\n").length, 2);
  assert.equal(c.upcoming.length, 1);
  assert.equal(c.upcoming[0]!.slug, "later-one");
  assert.equal(c.upcoming[0]!.when, "Later");
});

test("this repo's site.toml loads", () => {
  // Nothing name-specific: the live file changes with the repository.
  const c = loadSiteConfig(new URL("../../site.toml", import.meta.url).pathname);
  assert.equal(c.theme, "aero");
});

test("theme", () => {
  assert.equal(parseSiteToml(T).theme, "plain");
  assert.equal(parseSiteToml(`${T}theme = "aero"\n`).theme, "aero");
  assert.equal(parseSiteToml(`${T}theme = "plain"\n`).theme, "plain");
  const e = problems(`${T}theme = "vista"\n`);
  assert.equal(e.length, 1);
  assert.ok(e[0]!.includes("theme") && e[0]!.includes("plain") && e[0]!.includes("aero"));
});

test("aero accent meets contrast on aero backgrounds", () => {
  const near = "#127c8c";
  for (const bg of [PAPER_LIGHT, SURFACE_LIGHT]) assert.ok(contrast(near, bg)! >= MIN_CONTRAST, bg);
  assert.ok(contrast(near, AERO_PAPER_LIGHT)! < MIN_CONTRAST);
  const src = (theme: string) => `${T}theme = "${theme}"\naccent = "${near}"\n`;
  assert.doesNotThrow(() => parseSiteToml(src("plain")));
  const e = problems(src("aero"));
  assert.equal(e.length, 1);
  assert.ok(e[0]!.startsWith("accent: contrast") && e[0]!.includes("#EEF4FA"), e[0]);
  assert.doesNotThrow(() => parseSiteToml(`${T}theme = "aero"\naccent = "#1d5fd6"\n`));
  assert.doesNotThrow(() => parseSiteToml(`${T}theme = "aero"\naccent_dark = "#5cc3d1"\n`));
  for (const bg of [AERO_PAPER_DARK, AERO_SURFACE_DARK]) assert.ok(contrast("#5cc3d1", bg)! >= MIN_CONTRAST, bg);
});

test("contrast matches WCAG", () => {
  assert.equal(Math.round(contrast("#000000", "#ffffff")! * 100), 2100);
  assert.ok(contrast(DEFAULT_ACCENT[0], PAPER_LIGHT)! >= 4.5);
  assert.ok(contrast(DEFAULT_ACCENT[1], PAPER_DARK)! >= 4.5);
  assert.ok(contrast("#5b3fd1", PAPER_LIGHT)! >= 4.5 && contrast("#b4a6ff", PAPER_DARK)! >= 4.5);
  assert.equal(contrast("#fff", "#000000"), null);
  const toml = (dark: string) => `[site]\ntitle = "T"\naccent = "#0f6b7a"\naccent_dark = "${dark}"\n`;
  assert.doesNotThrow(() => parseSiteToml(toml("#5cc3d1")));
  assert.deepEqual(problems(toml("#7e7e7e")), ["accent_dark: contrast 4.32:1 on #161922, at least 4.5:1"]);
  assert.ok(contrast("#7e7e7e", SURFACE_DARK)! < 4.5);
});

test("accents: default and given", () => {
  const rgb = (x: string) => parseRgb(x)!;
  assert.deepEqual(accents(parseSiteToml(T)), [rgb("#0F6B7A"), rgb("#5CC3D1")]);
  assert.deepEqual(accents(parseSiteToml(`${T}accent = "#5B3FD1"\naccent_dark = "#B4A6FF"\n`)), [rgb("#5b3fd1"), rgb("#b4a6ff")]);
});

test("site.toml links and pages share one rule", () => {
  for (const link of ["https://github.com/x\u200B", "https://github.com/x\u202E"]) {
    assert.equal(Href.github(link), null);
    assert.equal(isLink(link), false);
    const e = problems(`${T}\n[[upcoming]]\nslug = "abc"\ntitle = "x"\none_line = "x"\nlink = "${link}"\n`);
    assert.ok(e.some((p) => p.includes("link")), e.join());
  }
  assert.ok(isLink("https://github.com/Ryun1/x") && isRepo("a/b") && isExternal("https://example.com/x"));
  assert.ok(!isRepo("a/b/c"));
});
