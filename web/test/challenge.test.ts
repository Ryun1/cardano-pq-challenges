// Ports of the patch-mode tests of cb 0.6.3 pages/challenge.rs that do not need the Rust fixture
// site (that fixture's byte-for-byte check is scripts/test/web-parity.sh), plus the helpers.
import { test } from "node:test";
import assert from "node:assert/strict";
import { loadSiteConfig } from "../src/config.ts";
import { challengePage, challengePages, codeText, copyButton, metricLabel, betterWords, person, publicRepo } from "../src/challenge.ts";
import { droppedAttrs, htmlStr } from "../src/html.ts";
import { limitRows } from "../src/brief.ts";
import type { Json } from "../src/json.ts";
import { pagePath } from "../src/submission.ts";

const cfg = loadSiteConfig(new URL("../../site.toml", import.meta.url).pathname);
const lms: Json = {
  slug: "lms", title: "LMS", state: "open", page: "lms/index.html", submission_mode: "patch", metric: "cost", direction: "minimise",
  display: { name: "LMS", headline: "Cheap.", plain: ["Make it cheaper."] },
  context: { metrics: [{ key: "cost", label: "Cost" }] },
  baseline: { value: 1.0 }, record: { value: 3.4, by: "heidi", at: "2026-12-01T00:00:00Z", submission: "heidi-x" },
  cost: { now: 185_000.0, was: 643_000.0, unit: "lovelace", per: "signature check" },
  attempts: [{ by: "heidi", status: "promoted", submission: "heidi-x", at: "2026-12-01T00:00:00Z", value: 3.4, diff: "diffs/lms/heidi-x.patch", pr: 7 }],
  budget: [{ label: "Compute", limit: 100, now: 38, started: 39 }],
  editable: ["program.flat.hex"], max_bytes: 2048,
};
const data: Json = { challenges: [lms], upcoming: [], generated_at: "2026-12-05T00:00:00Z" };
const render = (c: Json): string => htmlStr(challengePage(c, data, cfg, "2026-12-05T00:00:00Z", "https://improve.blue"));
const ids = (p: string): string[] => [...p.matchAll(/<section[^>]* id="([^"]+)"/g)].map((m) => m[1]!);

test("the page has the trimmed sections in order", () => {
  droppedAttrs();
  const p = render(lms);
  assert.equal(droppedAttrs(), 0);
  assert.deepEqual(ids(p), ["hero", "records", "budget", "enter"]);
  assert.equal(p.split("<h1").length - 1, 1);
  assert.ok(p.includes('<span class="big-n">0.185 ₳</span> <span class="big-u">per signature check</span>'));
  assert.ok(p.includes('<p class="big-x">3.48× cheaper</p><p class="big-sub">was 0.643 ₳</p>'));
  assert.ok(p.includes("♛ <bdi>heidi</bdi>") && p.includes("PR #7") && p.includes("See the changes"));
  assert.ok(p.includes("Compute") && p.includes("38%") && p.includes("(was 39%)"));
  for (const gone of ['id="attempts"', 'id="lineage"', 'id="measured"']) assert.ok(!p.includes(gone), gone);
});

test("a closed challenge says so and has no prompt", () => {
  const p = render({ ...(lms as object), state: "closed" } as Json);
  assert.ok(p.includes("This challenge is closed to new submissions.") && p.includes("See the records"));
  assert.ok(!p.includes('class="copy"') && !p.includes("To take the crown"));
});

test("a pending challenge sets no bar and says so", () => {
  const p = render({ ...(lms as object), state: "pending", baseline: null } as Json);
  assert.ok(p.includes("The bar is set by the first run on main.") && p.includes("Opening"));
  assert.ok(p.includes("No baseline has been scored yet"));
});

test("without a record the starting program holds", () => {
  const c = { ...(lms as object), record: { value: 1.0, status: "baseline" }, attempts: [] } as Json;
  const p = render(c);
  assert.ok(p.includes("No one yet") && p.includes("the starting program holds"));
  assert.ok(p.includes("The starting program still holds."));
});

test("more than five records fold the rest into details", () => {
  const one = (i: number): Json => ({ by: "a", status: "promoted", at: `2026-12-0${i}T00:00:00Z`, value: 1 + i });
  const p = render({ ...(lms as object), attempts: [1, 2, 3, 4, 5, 6, 7].map(one) } as Json);
  assert.ok(p.includes("Show all 7 records") && p.includes("Earlier records"));
});

test("hostile text is escaped", () => {
  const c = { ...(lms as object), display: { headline: "<script>x</script>", plain: ["<img src=x>"] } } as Json;
  const p = render(c);
  assert.ok(!p.includes("<script>x") && !p.includes("<img src=x"));
});

test("helpers", () => {
  assert.equal(metricLabel(lms), "Cost");
  assert.equal(metricLabel({ metric: "k" }), "k");
  assert.equal(betterWords({ direction: "maximise" }), "higher is better");
  assert.equal(betterWords(lms), "lower is better");
  assert.equal(htmlStr(codeText("a `b` c")), "a <code>b</code> c");
  assert.equal(htmlStr(copyButton("x", "Copy")), '<button type="button" class="copy" data-copy="x" hidden="">Copy</button>');
  assert.equal(htmlStr(person("bad login!", false)), "<bdi>bad login!</bdi>");
  assert.ok(htmlStr(person("heidi", true)).includes("♛ <bdi>heidi</bdi>"));
  assert.equal(publicRepo({ ...cfg, publicRepo: false }), null);
  assert.deepEqual(limitRows(lms).map((r) => r[0]), ["Editable", "Patched tree", "Ids", "Applies to", "Builds-on"]);
});

test("page paths follow the diff path", () => {
  assert.equal(pagePath("aiken-lms", "diffs/aiken-lms/ryun1-x.patch"), "aiken-lms/s/ryun1-x.html");
  for (const bad of ["diffs/other/x.patch", "diffs/aiken-lms/x.diff", "diffs/aiken-lms/a/b.patch", "diffs/aiken-lms/.patch", "diffs/aiken-lms/X.patch"]) {
    assert.equal(pagePath("aiken-lms", bad), null, bad);
  }
});

test("challengePages writes the page the challenge names", () => {
  const [p] = challengePages(data, cfg, "https://improve.blue");
  assert.equal(p!.path, "lms/index.html");
  assert.ok(p!.body.includes("<title>LMS: ") && p!.body.includes('href="../index.html"'));
});

// Ports of only_a_baseline_is_not_a_held_record, negative_numbers_carry_a_real_minus, the patch
// half of enter_in_every_state_and_mode, hostile_rows_are_text (patch mode) and the pending and
// fallback checks, which render a bare challenge with a default config.
import { NO_ONE_YET } from "../src/hub.ts";

const bare = { ...cfg, repo: null, publicRepo: true, join: null, setup: [] } as typeof cfg;
const renderBare = (c: Json, k = bare): string => {
  droppedAttrs();
  const s = htmlStr(challengePage(c, {}, k, "2026-12-05T00:00:00Z", "https://x"));
  assert.equal(droppedAttrs(), 0);
  for (const b of ["NaN", "undefined", ">null<", "inf<", "Infinity", "inf ₳"]) assert.ok(!s.includes(b), b);
  return s;
};
const MINUS = "−";

test("only a baseline is not a held record", () => {
  const b = { at: "2026-12-01T10:00:00Z", stage: "baseline", status: "baseline", by: "maint", submission: "baseline", commit: "", value: 1.0 };
  for (const record of [null, { value: 1.0, by: "maint", at: "2026-12-01T10:00:00Z", status: "baseline" }]) {
    const c: Json = {
      slug: "x", title: "X", state: "open", direction: "maximise", metric: "fee_ratio", submission_mode: "patch", min_improvement_bips: 100,
      baseline: { value: 1.0, at: "2026-12-01T10:00:00Z" }, record, to_beat: 1.01, board: [], attempts: [b], patches: [],
      context: { cost: { baseline: 643118.0, unit: "lovelace", per: "signature check" } },
      cost: { unit: "lovelace", per: "signature check", was: 643118.0, now: 643118.0 },
    };
    let s = renderBare(c);
    assert.ok(s.includes(`${NO_ONE_YET}. One signature check costs 0.643 ₳.`));
    assert.ok(s.includes('<span class="big-n">0.643 ₳</span> <span class="big-u">per signature check</span>'));
    assert.ok(s.includes('<dd class="v-holder">No one yet</dd>'));
    assert.ok(s.includes('<dd class="v-take">≥ 1.0100</dd><dd class="s">1% past the baseline</dd>'));
    assert.ok(!s.includes("♛") && !s.includes("maint"));
    assert.ok(s.includes("The starting program still holds. The first valid entry that beats it by 1% takes the crown."));
    assert.ok(s.includes("0 people · 0 records"));
    s = renderBare({ ...(c as object), state: "closed" } as Json);
    assert.ok(s.includes("Closed. No record was set; the baseline was 1.0000.") && !s.includes("To take the crown") && s.includes("No record was set.</p>"));
  }
});

test("negative numbers carry a real minus", () => {
  const c: Json = {
    slug: "x", title: "X", state: "open", direction: "minimise", metric: "m", submission_mode: "patch", min_improvement_bips: 0,
    baseline: { value: -2.0, at: "2026-12-01T10:00:00Z" },
    record: { value: -3.5, by: "a", at: "2026-12-02T10:00:00Z", submission: "a-x", status: "promoted" }, to_beat: -3.6,
    attempts: [
      { at: "2026-12-02T10:00:00Z", stage: "promotion", status: "promoted", by: "a", submission: "a-x", value: -3.5 },
      { at: "2026-12-01T10:00:00Z", stage: "baseline", status: "baseline", value: -2.0 },
    ],
  };
  const s = renderBare(c);
  assert.ok(s.includes(`The record is ${MINUS}3.5000, +75.00% on the starting program&#39;s ${MINUS}2.0000.`));
  assert.ok(s.includes(`<span class="big-n">${MINUS}3.5000</span>`));
  assert.ok(s.includes(`<dd class="v-take">&lt; ${MINUS}3.6000</dd>`));
  assert.ok(s.includes(`>${MINUS}3.5000<`));
  for (const a of [">-2", ">-3", " -2", " -3"]) assert.ok(!s.includes(a), a);
});

test("enter in every state (patch half)", () => {
  const c: Json = {
    slug: "z", title: "Z", state: "closed", direction: "maximise", metric: "m", submission_mode: "patch", min_improvement_bips: 100, editable: ["a/"],
    max_bytes: 64, max_patch_bytes: 32, baseline: { value: 1.0, at: "2026-12-01T00:00:00Z" }, record: null, to_beat: 1.01, attempts: [], prompt: "Go.",
    agent: "z/agent.md", submit_steps: ["Fork it. Then edit."], judging: { statistic: "s", pairing: "p", runner: "r", salted_inputs: false },
  };
  let s = renderBare(c);
  const e = s.slice(s.indexOf('id="enter"'));
  assert.ok(e.includes("This challenge is closed to new submissions.") && !e.includes("cb work") && !e.includes("Limits"));
  const p: Json = { ...(c as object), state: "pending", baseline: null };
  s = renderBare(p);
  assert.ok(s.includes("No baseline has been scored yet") && s.includes("cb work z"));
  assert.ok(s.includes('<pre class="code" id="prompt-z" tabindex="0">Join the '));
  assert.ok(!s.includes("agent-prompt") && !s.includes("follow it.") && !s.includes("step-head"));
  assert.equal(s.split('<button type="button" class="copy"').length - 1, 2);
  assert.ok(!s.includes("The rules, briefly") && s.includes("<dt>Patch file</dt>") && s.includes("at most 32 bytes"));
  const pub = { ...bare, repo: "o/r" } as typeof cfg;
  assert.ok(!renderBare(p, pub).includes("RULES.md"));
  assert.ok(renderBare({ ...(p as object), rules_file: true } as Json, pub).includes('https://github.com/o/r/blob/main/challenges/z/RULES.md"'));
  const never = renderBare({ ...(c as object), baseline: null, record: null } as Json);
  assert.ok(never.includes("Closed without a result.") && !never.includes("Final record"));
});

test("a private repository gets its note and an unmarked pull-request mount", () => {
  const c: Json = { slug: "z", title: "Z", state: "open", direction: "maximise", metric: "m", submission_mode: "patch", min_improvement_bips: 0, baseline: { value: 1, at: "2026-12-01T00:00:00Z" }, record: null, attempts: [] };
  const s = renderBare(c, { ...bare, repo: "o/r", publicRepo: false } as typeof cfg);
  // Once in the note under the prompt (when the prompt lacks it) and once in "By hand".
  assert.ok(s.includes("The repository is private"));
  assert.equal(s.match(/<div id="open-prs"[^>]*>/)![0], '<div id="open-prs">');
});

test("a pending challenge shows no chart, stats or crown", () => {
  const s = renderBare({ ...(lms as object), state: "pending", baseline: null, record: null, attempts: [] } as Json);
  const main = s;
  assert.ok(s.includes("No records yet: the bar is set by the first run on main."));
  assert.ok(!main.includes('class="chart') && !main.includes('class="stats"') && !main.includes("♛"));
});

test("hostile text in every field is text", () => {
  const evil = "\"><script>alert(1)</script>\u202e";
  const c: Json = {
    slug: "h", title: "T", state: "open", direction: "maximise", metric: evil, submission_mode: "patch", min_improvement_bips: 250, baseline: { value: 2.0, at: "t0" },
    record: { value: 3.0, by: evil, at: evil, submission: "javascript:alert(1)", status: "promoted" }, to_beat: 3.075,
    // The title goes into the generated prompt as repository text (context.toml refuses invisible characters there).
    display: { name: evil, title: "T", headline: evil, params: evil, plain: [evil], diagram: "a\nb", diagram_title: evil, diagram_caption: evil },
    cost: { unit: "lovelace", per: evil, was: 100.0, now: 50.0 }, budget: [{ key: "k", label: evil, limit: 10.0, started: 4.0, now: 2.0 }],
    attempts: [{ at: evil, status: "promoted", stage: "promotion", value: 3.0, by: evil, model: evil, summary: evil, pr: 7, submission: "javascript:alert(1)", diff: "javascript:alert(1)" }],
  };
  const s = renderBare(c);
  assert.ok(!s.includes("<script>alert") && !s.includes("\u202e"));
  assert.ok(s.includes("2.5% past the record") && s.includes("♛ <bdi>"));
  for (const h of s.split('href="').slice(1).map((r) => r.slice(0, r.indexOf('"')))) assert.ok(!h.startsWith("javascript"), h);
});

test("challengePages writes nothing for a null page or a reserved slug", () => {
  const mk = (slug: string, page: Json): Json => ({ ...(lms as object), slug, page });
  const d = (c: Json): Json => ({ challenges: [c], upcoming: [], generated_at: "t" });
  assert.deepEqual(challengePages(d(mk("lms", null)), cfg, "https://x"), []);
  assert.deepEqual(challengePages(d(mk("feeds", "feeds/index.html")), cfg, "https://x"), []);
  assert.deepEqual(challengePages(d(mk("lms", "other/index.html")), cfg, "https://x"), []);
});
