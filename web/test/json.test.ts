import test from "node:test";
import assert from "node:assert/strict";
import { get, strOf, asF64, asU64, arr, set, finite } from "../src/json.ts";

test("get follows a path, missing is null", () => {
  assert.equal(get({ a: [1] }, "a", 0), 1);
  assert.equal(get(null, "x"), null);
  assert.equal(get({ a: 1 }, "b"), null);
  assert.equal(get([1], 5), null);
  assert.equal(get({ a: 1 }, 0), null);
  assert.equal(get([1], "length"), null);
  assert.equal(get({}, "toString"), null);
  assert.equal(get({}, "__proto__"), null);
});
test("strOf, arr", () => {
  assert.equal(strOf(5), "");
  assert.equal(strOf("x"), "x");
  assert.deepEqual(arr(5), []);
  assert.deepEqual(arr([1]), [1]);
});
test("numbers", () => {
  assert.equal(asU64(1.5), null);
  assert.equal(asU64(-1), null);
  assert.equal(asU64(3), 3);
  assert.equal(asU64("3"), null);
  assert.equal(asF64(1.5), 1.5);
  assert.equal(asF64("1"), null);
  assert.equal(finite(Infinity), null);
  assert.equal(finite(2), 2);
});
test("set is non-empty after rustTrim", () => {
  assert.equal(set("  "), null);
  assert.equal(set(" a "), " a ");
  assert.equal(set(1), null);
  assert.equal(set("\uFEFF"), "\uFEFF");
});
