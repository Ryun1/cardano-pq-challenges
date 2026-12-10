// The audit behind `SHAPE`: every key the web/src modules read from challenges.json, by module
// (`get(...)`, `strOf`, `asF64`, `asU64`, `finite`, `set`, `arr` calls, read systematically), with
// the type cb 0.6.3 writes. `?` is a key cb writes only sometimes, `|null` an `Option`.
//
//   site       site_schema_version int, generated_at str, challenges[], upcoming[] {slug, title, one_line, when, link str|null}
//   challenge  slug, state, family, direction, metric, submission_mode, type? (str); title, summary, page, agent, feed, prompt (str|null)
//              min_improvement_bips, max_bytes, max_patch_bytes (int); rules_file (bool); editable[], submit_steps[] (str)
//              to_beat num|null, to_beat_strict bool|null, baseline {value, at}|null, record {value num|null, by, at, status, submission?}|null
//              judging {statistic, runner, salted_inputs}; targets[] {label, comparable, value num|null}
//   attempts[] at, stage, status, by, model, commit (str); value num|null; diff str|null; submission?, harness?, summary? (str); pr? (num); runs[].paired_ratio num|null
//   context    {one_line, agent_prompt, judge_note, cautions[], metrics[] {key, label}, checks[] {group, cases, catches}, scoring {formula, explain[]}|null}|null
//   display    name, title (str); headline?, params?, diagram?, diagram_title?, diagram_caption? (str); plain?[], rules?[] (str); links?[] {label, url, note}
//   cost       {unit, per, was, now num|null}|null;  budget[] {key, label, limit|started|now num|null}
//   board[] and patches[] are read by no module, so SHAPE leaves them out (and everything else unlisted).
//   `get(c, k)` in judging.ts reads max_bytes and max_patch_bytes; hub.ts's `submissions` is the research fallback (refused by the build).
import test, { after } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { checkShape, SHAPE, typeOf } from "../src/shape.ts";
import type { Shape } from "../src/shape.ts";
import type { Json } from "../src/json.ts";

const REPO = new URL("../../", import.meta.url).pathname;
const HAS_CB = spawnSync("cb", ["--version"], { encoding: "utf8" }).status === 0;
const skip = HAS_CB ? false : "cb is not on PATH";
// CI sets WEB_REQUIRE_CB=1: a missing cb is then a failure, not a green skip.
if (!HAS_CB && process.env["WEB_REQUIRE_CB"] === "1") test("cb is on PATH (WEB_REQUIRE_CB=1)", () => assert.fail(skip as string));

const temps: string[] = [];
/** A fresh directory under the system temp dir, removed when the file's tests end. */
function tmp(prefix: string): string {
  const d = mkdtempSync(join(tmpdir(), prefix));
  temps.push(d);
  return d;
}
after(() => {
  for (const d of temps) rmSync(d, { recursive: true, force: true });
});

/** `cb feed` of `root` (run from `cwd`) into a fresh directory; its challenges.json. */
function feed(cwd: string, root: string): Json {
  const out = tmp("shape-out-");
  const r = spawnSync("cb", ["feed", "--root", root, "--out", out, "--base-url", "https://improve.blue", "--at", "2026-12-07T00:00:00Z"], { cwd, encoding: "utf8" });
  assert.equal(r.status, 0, r.stderr);
  return JSON.parse(readFileSync(join(out, "challenges.json"), "utf8")) as Json;
}

function fixture(mode: string): Json {
  const dir = tmp(`shape-${mode}-`);
  const r = spawnSync("bash", [join(REPO, "scripts/dev/web-fixture.sh"), mode, dir], { encoding: "utf8" });
  assert.equal(r.status, 0, r.stderr);
  return feed(dir, join(dir, "challenges"));
}

let cache: [string, Json][] | undefined;
/** This repository's feed and the three fixtures' (hostile, edge, private). */
function datasets(): [string, Json][] {
  cache ??= [["this repo", feed(REPO, join(REPO, "challenges"))], ...["hostile", "edge", "private"].map((m): [string, Json] => [m, fixture(m)])];
  return cache;
}

const clone = (x: Json): Json => structuredClone(x);
const obj = (x: Json): { [k: string]: Json } => x as { [k: string]: Json };
const arrOf = (x: Json): Json[] => x as Json[];
/** Challenge `i` of `d`. */
const chal = (d: Json, i = 0): { [k: string]: Json } => obj(arrOf(obj(d).challenges!)[i]!);

test("this repo's challenges.json has no problems", { skip }, () => {
  assert.deepEqual(checkShape(datasets()[0]![1]), []);
});

test("the hostile, edge and private fixtures have no problems", { skip }, () => {
  for (const [name, d] of datasets().slice(1)) assert.deepEqual(checkShape(d), [], name);
});

test("a renamed key fails", { skip }, () => {
  const d = clone(datasets()[0]![1]);
  const c = chal(d);
  c.attemptz = c.attempts!;
  delete c.attempts;
  assert.deepEqual(checkShape(d), ["challenges[0].attempts: expected array, got missing"]);
});

test("a retyped key fails", { skip }, () => {
  const d = clone(datasets()[0]![1]);
  obj(chal(d).record!).value = "1";
  assert.deepEqual(checkShape(d), ["challenges[0].record.value: expected number|null, got string"]);
});

test("extra keys pass", { skip }, () => {
  const d = clone(datasets()[0]![1]);
  obj(d).brand_new = { a: 1 };
  const c = chal(d);
  c.extra = [1];
  obj(c.record!).extra = "x";
  obj(obj(arrOf(c.attempts!)[0]!)).extra = null;
  assert.deepEqual(checkShape(d), []);
});

test("problems are not a single stop: every one is listed, with its index", { skip }, () => {
  const d = clone(datasets()[0]![1]);
  const cs = obj(d).challenges as Json[];
  delete obj(cs[0]!).slug;
  obj(cs[1]!).attempts = {};
  obj(d).generated_at = 5;
  assert.deepEqual(checkShape(d).sort(), [
    "challenges[0].slug: expected string, got missing",
    "challenges[1].attempts: expected array, got object",
    "generated_at: expected string, got integer",
  ]);
});

test("the root and null", () => {
  assert.deepEqual(checkShape([] as Json), ["(root): expected object, got array"]);
  assert.deepEqual(checkShape(null), ["(root): expected object, got null"]);
});

test("integer is not number", { skip }, () => {
  const d = clone(datasets()[0]![1]);
  obj(d).site_schema_version = 2.5;
  assert.deepEqual(checkShape(d), ["site_schema_version: expected integer, got number"]);
});

/** One place in `data` a schema entry applies: its path, the container and key to change. */
type Site = { path: string; shape: Shape; parent: { [k: string]: Json } | Json[]; key: string | number };

/** Every key in `data` that `shape` describes, an array's first elements only (`challenges`: all). */
function sites(data: Json, shape: Shape, path: string, out: Site[], seen: Set<string>): void {
  if (data === null || typeof data !== "object") return;
  if (shape.kind === "array" && shape.items !== undefined && Array.isArray(data)) {
    const n = path === "challenges" ? data.length : Math.min(data.length, 3);
    for (let i = 0; i < n; i++) {
      const p = `${path}[${i}]`;
      if (data[i] !== null && typeof data[i] === "object") sites(data[i]!, shape.items, p, out, seen);
      else out.push({ path: p, shape: shape.items, parent: data, key: i });
    }
  } else if (shape.kind === "object" && shape.keys !== undefined && !Array.isArray(data)) {
    const o = data as { [k: string]: Json };
    for (const [k, sub] of Object.entries(shape.keys)) {
      if (!Object.hasOwn(o, k)) continue;
      const p = path === "" ? k : `${path}.${k}`;
      out.push({ path: p, shape: sub, parent: o, key: k });
      sites(o[k]!, sub, p, out, seen);
    }
  }
}

/** The schema's own paths, `[]` for each array, with whether they may be absent. */
function schemaPaths(shape: Shape, path: string, out: Map<string, boolean>): void {
  if (shape.kind === "array" && shape.items) schemaPaths(shape.items, `${path}[]`, out);
  if (shape.kind === "object" && shape.keys) {
    for (const [k, s] of Object.entries(shape.keys)) {
      const p = path === "" ? k : `${path}.${k}`;
      out.set(p, s.optional === true);
      schemaPaths(s, p, out);
    }
  }
}

const generic = (p: string): string => p.replace(/\[\d+\]/g, "[]");
const expectedOf = (s: Shape): string => s.kind + (s.nullable ? "|null" : "");
/** A value of another type than `s` allows. */
function wrongFor(s: Shape): Json {
  return s.kind === "string" ? 5 : s.kind === "array" ? {} : s.kind === "object" ? [] : "x";
}
const without = (problems: string[], path: string): string[] => problems.filter((p) => p.startsWith(`${path}: `));

test("deleting any required key reports exactly that path; retyping any key reports it too", { skip }, () => {
  const exercised = new Set<string>();
  for (const [name, original] of datasets()) {
    // `type` is written for a research challenge only, which the build refuses: put one in.
    const data = clone(original);
    chal(data).type = "resource";
    const all: Site[] = [];
    sites(data, SHAPE, "", all, new Set());
    assert.ok(all.length > 100, name);
    for (const s of all) {
      exercised.add(generic(s.path));
      const parent = s.parent as { [k: string]: Json };
      const saved = parent[s.key as string]!;
      const isElement = Array.isArray(s.parent);
      if (!isElement && s.shape.optional !== true) {
        delete parent[s.key as string];
        assert.deepEqual(checkShape(data), [`${s.path}: expected ${expectedOf(s.shape)}, got missing`], `${name}: delete ${s.path}`);
        parent[s.key as string] = saved;
      }
      // A value of another type is reported at its path, and only there.
      parent[s.key as string] = wrongFor(s.shape);
      const got = typeOf(wrongFor(s.shape));
      assert.deepEqual(checkShape(data), [`${s.path}: expected ${expectedOf(s.shape)}, got ${got}`], `${name}: retype ${s.path}`);
      // null: allowed exactly where cb writes an Option.
      parent[s.key as string] = null;
      assert.deepEqual(checkShape(data), s.shape.nullable ? [] : [`${s.path}: expected ${expectedOf(s.shape)}, got null`], `${name}: null ${s.path}`);
      parent[s.key as string] = saved;
    }
    assert.deepEqual(checkShape(data), [], `${name} restored`);
  }
  // Every entry of the schema was reached by some real data, so each is proven enforced.
  const unreached = [...(() => { const m = new Map<string, boolean>(); schemaPaths(SHAPE, "", m); return m; })().keys()].filter((p) => !exercised.has(p));
  assert.deepEqual(unreached, []);
});

test("a fractional number is not an integer, in every integer key", { skip }, () => {
  for (const [name, data] of datasets()) {
    const all: Site[] = [];
    sites(data, SHAPE, "", all, new Set());
    for (const s of all.filter((x) => x.shape.kind === "integer")) {
      const parent = s.parent as { [k: string]: Json };
      const saved = parent[s.key as string]!;
      parent[s.key as string] = 1.5;
      assert.deepEqual(checkShape(data), [`${s.path}: expected ${expectedOf(s.shape)}, got number`], `${name}: ${s.path}`);
      parent[s.key as string] = saved;
    }
  }
});

test("the build fails on a changed shape and prints every problem", { skip }, () => {
  const d = clone(datasets()[0]![1]);
  const c = chal(d);
  delete c.attempts;
  c.record = { ...obj(c.record!), value: "1" };
  const dir = tmp("shape-build-");
  writeFileSync(join(dir, "challenges.json"), JSON.stringify(d));
  const build = new URL("../build.ts", import.meta.url).pathname;
  const r = spawnSync("node", [build, "--data", dir, "--site-toml", join(REPO, "site.toml"), "--base-url", "https://improve.blue"], { encoding: "utf8" });
  assert.equal(r.status, 1);
  assert.ok(r.stderr.includes("challenges[0].attempts: expected array, got missing\n"), r.stderr);
  assert.ok(r.stderr.includes("challenges[0].record.value: expected number|null, got string"), r.stderr);
});
