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
