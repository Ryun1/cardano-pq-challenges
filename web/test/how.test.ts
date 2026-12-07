// Ports of cb 0.6.3 pages/how.rs's tests that do not need the Rust fixture site (that byte-for-byte
// check is scripts/test/web-parity.sh). In-place wording (ATTACK_INPLACE) is not rendered by web/, so
// the in-place halves of the mode test are left out.
import { test } from "node:test";
import assert from "node:assert/strict";
import { loadSiteConfig } from "../src/config.ts";
import { droppedAttrs, htmlStr } from "../src/html.ts";
import { DESCRIPTION, howPage, TITLE } from "../src/how.ts";
import type { Json } from "../src/json.ts";

const cfg = loadSiteConfig(new URL("../../site.toml", import.meta.url).pathname);

function render(data: Json, c = cfg): string {
  droppedAttrs();
  const s = htmlStr(howPage(data, c));
  assert.equal(droppedAttrs(), 0);
  for (const bad of ["NaN", "undefined", ">null<", "inf<", "inf ₳"]) assert.ok(!s.includes(bad), bad);
  return s;
}

const bare = (slug: string, salted: boolean): Json => ({
  slug, type: "resource", status: "open", state: "open", submission_mode: "patch", direction: "minimise", metric: "instructions",
  min_improvement_bips: 100, max_bytes: 4096, max_patch_bytes: 1024, judging: { salted_inputs: salted }, baseline: { value: 10.0 },
  record: null, to_beat: 9.9, attempts: [], context: {}, display: { name: slug }, cost: null, budget: [],
});
const h3Ids = (s: string): string[] => [...s.matchAll(/<h3 id="([^"]*)"/g)].map((m) => m[1]!);

test("titles", () => {
  assert.equal(TITLE, "How it works");
  assert.equal(DESCRIPTION, "How entries are scored, and why you can trust the result.");
});

test("one challenge: both groups, every section in the contents, no h4", () => {
  const s = render({ challenges: [bare("zed", true)] });
  assert.ok(s.includes('<h2 class="group first" id="g-score">How it&#39;s scored</h2>'));
  assert.ok(s.includes('<h2 class="group" id="g-safe">Why it&#39;s safe</h2>'));
  const toc = s.slice(s.indexOf('<nav class="toc"'), s.indexOf("</nav>"));
  const ids = h3Ids(s);
  assert.deepEqual(ids, ["s-idea", "s-score", "s-inputs", "s-steps", "s-not", "y-wrong", "y-attack", "y-use", "y-report"]);
  for (const id of ids) assert.ok(toc.includes(`href="#${id}"`), id);
  assert.ok(!s.includes("<h4") && s.includes('<pre class="flow"') && s.includes("♛ record"));
});

test("several challenges get a heading each, links land", () => {
  const two = bare("two-b", true) as Record<string, any>;
  two.display = { name: "Two <b>" };
  two.context = { judge_note: "Two's own judge.", checks: [{ group: "Edges", cases: 4 }] };
  const one = bare("one-a", false) as Record<string, any>;
  one.context = { checks: [{ group: " ", cases: 5 }] };
  const s = render({ challenges: [one, two] });
  for (const m of s.matchAll(/href="#([^"]*)"/g)) assert.ok(s.includes(`id="${m[1]}"`), m[1]);
  assert.ok(s.includes("all 4 correctness cases") && s.includes('href="#y-wrong-two-b"'));
  assert.ok(!s.includes("all 5 correctness") && !s.includes("#y-wrong-one-a"));
  const ids = h3Ids(s);
  for (const id of ["s-idea", "s-steps", "s-not", "y-wrong", "y-attack", "y-use", "g-score-one-a", "g-score-two-b", "g-safe-one-a", "g-safe-two-b"]) {
    assert.equal(ids.filter((i) => i === id).length, 1, id);
  }
  assert.ok(s.includes('<h3 id="g-score-two-b">Two &lt;b&gt;</h3>'));
  assert.ok(s.includes('<h4 id="y-judge-two-b">') && !s.includes('id="y-judge-one-a"'));
  assert.ok(s.includes('<h4 id="s-inputs-one-a">The same inputs every time</h4>'));
  assert.ok(s.includes('<h4 id="s-inputs-two-b">Fresh inputs every time</h4>'));
  // Closed and research challenges are left out; with none covered only the shared parts show.
  const closed = { ...(bare("three-c", true) as object), state: "closed" } as Json;
  const research = { ...(bare("four-d", true) as object), type: "research" } as Json;
  const t = render({ challenges: [bare("one-a", false), closed, research] });
  assert.ok(!t.includes("three-c") && !t.includes("four-d") && !t.includes("<h4"));
  const u = render({ challenges: [closed] });
  assert.ok(!u.includes('id="s-score"') && u.includes('id="s-idea"'));
  assert.ok(render({ challenges: [] }).includes('id="s-idea"'));
});

test("fixed text is generic and follows salting; the bar follows min_improvement_bips", () => {
  for (const salted of [true, false]) {
    const s = render({ challenges: [bare("zed", salted)] });
    for (const bad of ["LMS", "signature", "217", "Cardano", "lovelace", "₳", "transaction"]) assert.ok(!s.includes(bad), bad);
    assert.ok(s.includes("A patch is checked again against main as it stands before it lands."));
    assert.equal(s.includes("fresh seeds"), salted);
    assert.equal(s.includes("Fresh inputs every time"), salted);
    assert.equal(s.includes("The same inputs every time"), !salted);
  }
  const c = bare("zed", true) as Record<string, any>;
  c.min_improvement_bips = 250;
  assert.ok(render({ challenges: [c] }).includes("2.5% past the baseline"));
  c.min_improvement_bips = 0;
  assert.ok(render({ challenges: [c] }).includes("any improvement"));
});

test("formula, checks, judge note and cautions appear when present, and the cost is about", () => {
  const c = bare("zed", true) as Record<string, any>;
  c.cost = { now: 185000, was: 643000, unit: "lovelace", per: "check" };
  c.context = {
    scoring: { formula: "fee = memory", explain: ["Size is paid every time"] },
    checks: [{ group: "Valid signatures", cases: 87, catches: "one byte changed" }, { group: "Edges", cases: 30 }],
    judge_note: "faithful re-implementation", cautions: ["a real validator adds its own costs"],
  };
  const s = render({ challenges: [c] });
  assert.ok(s.includes('<p class="formula">fee = memory</p>') && s.includes("Size is paid every time"));
  assert.ok(s.includes('<table class="checks stack"') && s.includes("Valid signatures</th>") && s.includes(">87</td>"));
  assert.ok(s.includes("all 117 correctness cases") && s.includes("faithful re-implementation"));
  assert.ok(s.includes("a real validator adds its own costs") && s.includes("about 0.643 ₳"));
  assert.ok(s.includes("a cost worked out from the score"));
});

test("found a problem only with a public repo", () => {
  const data = { challenges: [bare("zed", true)] };
  const s = render(data);
  assert.ok(s.includes('id="y-report"') && s.includes('/security/policy"'));
  const t = render(data, { ...cfg, publicRepo: false });
  assert.ok(!t.includes('id="y-report"') && !t.includes("/security"));
  assert.ok(!render(data, { ...cfg, repo: null }).includes('id="y-report"'));
});

test("repository text is escaped", () => {
  const c = bare("zed", true) as Record<string, any>;
  c.context = {
    scoring: { formula: "<script>f</script>", explain: ["<b>e</b>"] },
    checks: [{ group: "<i>g</i>", cases: 3, catches: "<u>c</u>" }], judge_note: "<img src=x>", cautions: ["<s>w</s>"],
  };
  const s = render({ challenges: [c] });
  for (const raw of ["<script", "<b>e", "<i>g", "<u>c", "<img", "<s>w"]) assert.ok(!s.includes(raw), raw);
  assert.ok(s.includes("&lt;script&gt;f&lt;/script&gt;"));
});
