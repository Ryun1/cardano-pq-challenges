import test from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, mkdirSync, writeFileSync, readFileSync, readdirSync, statSync, existsSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { build, pages } from "../src/site.ts";
import { loadSiteConfig } from "../src/config.ts";
import { EMPTY, el, htmlStr } from "../src/html.ts";

const BUILD = new URL("../build.ts", import.meta.url).pathname;
const SITE_TOML = new URL("../../site.toml", import.meta.url).pathname;

function run(dir: string, toml = SITE_TOML) {
  const r = spawnSync("node", [BUILD, "--data", dir, "--site-toml", toml, "--base-url", "https://improve.blue"], { encoding: "utf8" });
  return { code: r.status, err: r.stderr };
}

/** The least challenge that has the shape `checkShape` wants (a pending one: no baseline or record). */
const SHAPED = {
  slug: "demo-one", title: null, summary: null, state: "pending", family: "resource", direction: "maximise", metric: "m",
  min_improvement_bips: 100, submission_mode: "patch", editable: [], max_bytes: 1, max_patch_bytes: 1, rules_file: false,
  page: "demo-one/index.html", agent: "demo-one/agent.md", feed: null, prompt: null, submit_steps: [], baseline: null,
  record: null, to_beat: null, to_beat_strict: null,
  judging: { statistic: "s", runner: "r", salted_inputs: true }, targets: [], context: null,
  display: { name: "demo-one", title: "demo-one" }, cost: null, budget: [], attempts: [], board: [], patches: [],
};

function fixture(over: Record<string, unknown> = {}, schema = 2): string {
  const dir = mkdtempSync(join(tmpdir(), "web-build-"));
  const c = { ...SHAPED, ...over };
  writeFileSync(join(dir, "challenges.json"), JSON.stringify({ site_schema_version: schema, generated_at: "2026-12-07T00:00:00Z", upcoming: [], challenges: [c] }));
  return dir;
}

function snapshot(dir: string): Record<string, string> {
  const out: Record<string, string> = {};
  const walk = (rel: string): void => {
    for (const n of readdirSync(join(dir, rel)).sort()) {
      const r = rel ? `${rel}/${n}` : n;
      const s = statSync(join(dir, r));
      if (s.isDirectory()) walk(r);
      else out[r] = `${s.mtimeMs}:${readFileSync(join(dir, r), "latin1")}`;
    }
  };
  walk("");
  return out;
}

test("refuses a dir without challenges.json", () => {
  const dir = mkdtempSync(join(tmpdir(), "web-build-"));
  writeFileSync(join(dir, "keep.txt"), "x");
  const before = snapshot(dir);
  const r = run(dir);
  assert.equal(r.code, 1);
  assert.equal(r.err.trim(), `web: ${dir} is not cb feed output (no challenges.json)`);
  assert.deepEqual(snapshot(dir), before);
});

test("refuses schema 3", () => {
  const dir = fixture({}, 3);
  const before = snapshot(dir);
  const r = run(dir);
  assert.equal(r.code, 1);
  assert.match(r.err, /^web: site_schema_version 3/);
  assert.deepEqual(snapshot(dir), before);
});

test("refuses inplace, research and a non-aero theme", () => {
  let r = run(fixture({ submission_mode: "inplace" }));
  assert.equal(r.code, 1);
  assert.equal(r.err.trim(), 'web: demo-one: submission_mode "inplace" is not supported by web/ (cb renders it)');
  r = run(fixture({ family: "research" }));
  assert.equal(r.code, 1);
  assert.equal(r.err.trim(), "web: demo-one: family research is not supported by web/ (cb renders it)");
  const dir = fixture();
  const toml = join(dir, "plain.toml");
  writeFileSync(toml, readFileSync(SITE_TOML, "utf8").replace('theme = "aero"', 'theme = "plain"'));
  r = run(dir, toml);
  assert.equal(r.code, 1);
  assert.equal(r.err.trim(), 'web: site.toml: theme "plain" is not supported by web/ (cb renders it)');
});

test("removes stale owned files only", () => {
  const dir = fixture();
  for (const f of ["how/old.html", "feeds/x.json", "extra.txt", "demo-one/s/old.html", "demo-one/agent.md", "assets/app.js", "state.json"]) {
    mkdirSync(join(dir, f, ".."), { recursive: true });
    writeFileSync(join(dir, f), "old");
  }
  const r = run(dir);
  assert.equal(r.err, "");
  assert.equal(r.code, 0);
  assert.ok(!existsSync(join(dir, "how/old.html")));
  assert.ok(!existsSync(join(dir, "demo-one/s")));
  assert.notEqual(readFileSync(join(dir, "demo-one/agent.md"), "utf8"), "old"); // rewritten with the brief
  assert.ok(!existsSync(join(dir, "assets/app.js")));
  for (const f of ["feeds/x.json", "extra.txt", "state.json", "challenges.json"]) assert.ok(existsSync(join(dir, f)), f);
  assert.deepEqual(readdirSync(join(dir, "assets")).sort(), [
    "accent.css", "aero-wall.svg", "aero.css", "enhance.js", "favicon.svg", "instrument-sans.woff2", "lib.js", "research.js", "style.css",
  ]);
});

test("bad site.toml writes nothing", () => {
  const dir = fixture();
  mkdirSync(join(dir, "how"));
  writeFileSync(join(dir, "how/old.html"), "old");
  const before = snapshot(dir);
  const toml = join(dir, "bad.toml");
  writeFileSync(toml, "[site]\ntitle = \n");
  const after = snapshot(dir);
  const r = run(dir, toml);
  assert.equal(r.code, 1);
  assert.match(r.err, /^web: site\.toml: /);
  assert.deepEqual(snapshot(dir), after);
  assert.deepEqual(Object.keys(after).filter((k) => k !== "bad.toml"), Object.keys(before));
  rmSync(join(dir, "bad.toml"));
});

test("a reserved or unsafe slug is never swept", () => {
  for (const slug of ["feeds", "diffs", "assets", "../x", "Bad_Slug"]) {
    const dir = fixture({ slug, page: `${slug}/index.html`, agent: `${slug}/agent.md` });
    for (const f of ["feeds/x.json", "feeds/index.html", "diffs/x.patch", "diffs/index.html", "x/keep.txt"]) {
      mkdirSync(join(dir, f, ".."), { recursive: true });
      writeFileSync(join(dir, f), "keep");
    }
    mkdirSync(join(dir, "Bad_Slug"));
    writeFileSync(join(dir, "Bad_Slug/index.html"), "keep");
    assert.equal(run(dir).code, 0, slug);
    for (const f of ["feeds/x.json", "feeds/index.html", "diffs/x.patch", "diffs/index.html", "x/keep.txt", "Bad_Slug/index.html"]) assert.ok(existsSync(join(dir, f)), `${slug}: ${f}`);
  }
});

test("a parseable but invalid site.toml writes nothing", () => {
  const dir = fixture();
  mkdirSync(join(dir, "how"));
  writeFileSync(join(dir, "how/old.html"), "old");
  const toml = mkdtempSync(join(tmpdir(), "web-toml-")) + "/site.toml";
  writeFileSync(toml, readFileSync(SITE_TOML, "utf8").replace('accent = "#1d5fd6"', 'accent = "red"'));
  const before = snapshot(dir);
  const r = run(dir, toml);
  assert.equal(r.code, 1);
  assert.match(r.err, /^web: site\.toml: /);
  assert.deepEqual(snapshot(dir), before);
});

test("challenges without an array, and a bad --base-url, fail with the web: prefix", () => {
  const dir = mkdtempSync(join(tmpdir(), "web-build-"));
  writeFileSync(join(dir, "challenges.json"), JSON.stringify({ site_schema_version: 2, challenges: {} }));
  let r = run(dir);
  assert.equal(r.code, 1);
  assert.equal(r.err.trim(), "web: challenges.json has no challenges array");
  const s = spawnSync("node", [BUILD, "--data", fixture(), "--site-toml", SITE_TOML, "--base-url", "ftp://x"], { encoding: "utf8" });
  assert.equal(s.status, 1);
  assert.match(s.stderr, /^web: --base-url "ftp:\/\/x"/);
});

test("a failure or an escaping path after rendering starts writes and deletes nothing", () => {
  const cfg = loadSiteConfig(SITE_TOML);
  const stale = (): string => {
    const dir = fixture();
    mkdirSync(join(dir, "how"));
    writeFileSync(join(dir, "how/old.html"), "old");
    return dir;
  };
  const saved = pages.slice();
  try {
    const d1 = stale();
    const b1 = snapshot(d1);
    pages.unshift(() => {
      throw new Error("boom");
    });
    assert.throws(() => build(d1, cfg, "https://improve.blue"), /boom/);
    assert.deepEqual(snapshot(d1), b1);
    pages.shift();

    const d2 = stale();
    const b2 = snapshot(d2);
    const esc = `../escape-${process.pid}-${Date.now()}.html`;
    pages.push(() => [{ path: "ok.html", body: "x" }, { path: esc, body: "x" }]);
    assert.throws(() => build(d2, cfg, "https://improve.blue"), /not a path under the output/);
    assert.deepEqual(snapshot(d2), b2);
    assert.ok(!existsSync(join(d2, esc)));
  } finally {
    pages.splice(0, pages.length, ...saved);
  }
});

test("a render that leaves out an attribute warns on stderr; a clean one does not", (t) => {
  const cfg = loadSiteConfig(SITE_TOML);
  const said: string[] = [];
  t.mock.method(process.stderr, "write", (s: string | Uint8Array) => {
    said.push(String(s));
    return true;
  });
  const saved = pages.slice();
  try {
    build(fixture(), cfg, "https://improve.blue");
    assert.deepEqual(said, []);
    pages.push(() => [{ path: "dropped.html", body: htmlStr(el("p", [["id", "a b!"], ["class", "a<b"]], EMPTY)) }]);
    build(fixture(), cfg, "https://improve.blue");
    assert.deepEqual(said, ["web: warning: 2 attribute(s) left out because their value failed its rule\n"]);
  } finally {
    pages.splice(0, pages.length, ...saved);
    t.mock.restoreAll();
  }
});
