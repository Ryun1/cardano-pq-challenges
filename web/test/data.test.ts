import { test } from "node:test";
import assert from "node:assert/strict";
import { ada, adaCost, costOf, displayName, isCommit, submissionId } from "../src/data.ts";
import type { Json } from "../src/json.ts";

const j = (x: unknown): Json => x as Json;

test("cost, ada and display name", () => {
  const c = j({ slug: "s", cost: { unit: "lovelace", per: "signature check", was: 643118, now: 184713.6 } });
  assert.deepEqual(costOf(c), [184713.6, 643118]);
  assert.equal(ada(184714), "0.185 ₳");
  assert.equal(ada(643118), "0.643 ₳");
  assert.equal(ada(184713.6), "0.185 ₳");
  assert.equal(ada(499), "0.000499 ₳");
  assert.equal(ada(500), "0.001 ₳");
  assert.equal(ada(123), "0.000123 ₳");
  assert.equal(ada(12), "0.0000120 ₳");
  assert.equal(ada(1), "0.00000100 ₳");
  assert.equal(ada(0.4), "< 0.000001 ₳");
  assert.equal(ada(99.996), "0.000100 ₳");
  assert.equal(ada(499.9999), "0.000500 ₳");
  assert.equal(ada(0), "0.000 ₳");
  assert.equal(ada(NaN), "NaN ₳");
  assert.equal(displayName(j({ slug: "s", display: { name: " " } })), "s");
  assert.equal(displayName(j({ slug: "s", display: { name: "N" } })), "N");
  assert.equal(displayName(j({})), "");
  assert.deepEqual(adaCost(c), costOf(c));
  assert.equal(adaCost(j({ cost: { unit: "cycles", now: 1, was: 2 } })), null);
  assert.equal(costOf(j({ cost: null })), null);
  assert.equal(costOf(j({})), null);
  assert.equal(costOf(j({ cost: { now: 0, was: 1 } })), null);
});

test("submission ids and commits", () => {
  assert.equal(submissionId("alice-x"), "alice-x");
  assert.equal(submissionId("baseline"), null);
  assert.equal(submissionId("../x"), null);
  assert.equal(submissionId(5 as unknown as Json), null);
  assert.equal(isCommit("a".repeat(40)), true);
  assert.equal(isCommit("A".repeat(40)), false);
  assert.equal(isCommit("a".repeat(39)), false);
  assert.equal(isCommit("a".repeat(39) + "\n"), false);
});
