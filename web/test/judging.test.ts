import { test } from "node:test";
import assert from "node:assert/strict";
import { FIXED_INPUTS, FRESH_SEEDS, PAIRING, PAIRING_FIXED, cautions, facts, gateRules, pairing, steps } from "../src/judging.ts";
import type { Json } from "../src/json.ts";

const ch = (mode: string, salted: boolean): Json => ({
  slug: "z", submission_mode: mode, max_bytes: 64, max_patch_bytes: 32,
  judging: { statistic: "s", pairing: "p", runner: "r", salted_inputs: salted },
  context: { cautions: ["", "Only one check.", "  "] },
});
const words = (f: [string, { __html: string }][]): string[] => f.map(([k, v]) => `${k}: ${v.__html}`);

test("patch mode steps, rules and facts", () => {
  const c = ch("patch", false);
  const s = steps(c);
  assert.ok(s.includes("It becomes the record only if both runs clear the bar."));
  assert.ok(s.includes(FIXED_INPUTS) && !s.includes(FRESH_SEEDS));
  assert.ok(s.includes("A patch rejected on main is removed."));
  const g = gateRules(c);
  assert.ok(g[0]!.includes("`challenges/z/submissions/<id>.patch`"));
  assert.ok(g.some((r) => r.includes("at most 32 bytes")));
  assert.ok(g.some((r) => r.includes("at most 64 bytes")));
  const f = words(facts(c));
  assert.ok(f.includes(`Pairing: ${PAIRING_FIXED}`));
  assert.ok(!f.includes("Pairing: p"));
  assert.ok(f.includes("Inputs: Fixed"));
  assert.ok(f.some((x) => x.startsWith("Large jumps: ")));
});

test("in place steps, rules and facts", () => {
  const c = ch("inplace", true);
  const s = steps(c);
  assert.ok(s.includes("A maintainer merges it.") && s.includes(FRESH_SEEDS));
  assert.ok(s.some((x) => x.includes("two independent runs with fresh seeds")));
  const g = gateRules(c);
  assert.ok(g.includes("Every changed path is under one challenge, `challenges/z/`."));
  assert.ok(g.includes("The editable tree is at most 64 bytes."));
  assert.ok(g.some((r) => r.includes("is a symlink or a gitlink")));
  const f = words(facts(c));
  assert.ok(f.includes(`Pairing: ${PAIRING}`));
  assert.ok(f.includes("Inputs: Salted per run"));
  assert.ok(!f.some((x) => x.startsWith("Large jumps")));
  const quiet = { ...(c as object), judging: {} } as Json;
  assert.equal(pairing(quiet), PAIRING);
  assert.ok(!words(facts(quiet)).some((x) => x.startsWith("Inputs")));
  assert.ok(gateRules({ slug: "z" }).includes("The editable tree is at most the cap."));
});

test("cautions leave out blank lines", () => {
  assert.deepEqual(cautions(ch("patch", true)), ["Only one check."]);
  assert.deepEqual(cautions({}), []);
});

test("the statistic and runner are text", () => {
  const c = ch("patch", true) as { judging: { runner: string } };
  c.judging.runner = "<script>x</script>";
  const f = words(facts(c as unknown as Json));
  assert.ok(f.some((x) => x.includes("&lt;script&gt;")));
  assert.ok(!f.some((x) => x.includes("<script")));
});
