// Tests of lib.js, the pure functions the page scripts share. Run with
// `node --test crates/cb/assets/site/test/lib.test.js`; the Rust test
// `site_js_unit_tests` runs it too.
"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const CB = require("../assets/lib.js");

test("relTime", () => {
  const now = Date.parse("2026-12-05T00:00:00Z");
  assert.equal(CB.relTime("2026-12-04T23:59:30Z", now), "just now");
  assert.equal(CB.relTime("2026-12-04T23:00:00Z", now), "60 min ago");
  assert.equal(CB.relTime("2026-12-04T12:00:00Z", now), "12 h ago");
  assert.equal(CB.relTime("2026-12-01T00:00:00Z", now), "4 days ago");
  assert.equal(CB.relTime("2026-01-01T00:00:00Z", now), "2026-01-01");
  assert.equal(CB.relTime("nope", now), "");
});
test("links", () => {
  assert.equal(CB.legacyTarget("#ledger-cbor", ["ledger-cbor"]), "ledger-cbor/index.html");
  assert.equal(CB.legacyTarget("#../x", ["ledger-cbor"]), null);
  assert.equal(CB.safeGithubUrl("javascript:alert(1)"), null);
  assert.equal(CB.safeGithubUrl("https://github.com.evil.io/"), null);
  assert.equal(CB.safeGithubUrl("https://github.com/o/r/pull/1"), "https://github.com/o/r/pull/1");
  assert.deepEqual(CB.prsFor({ pulls: [{ number: 1, challenges: ["a"] }, { number: 2, challenges: ["b"] }] }, "a").map(p => p.number), [1]);
});

// Beyond the brief: the edges the page relies on.
test("relTime at its boundaries and on odd input", () => {
  const now = Date.parse("2026-12-05T00:00:00Z");
  assert.equal(CB.relTime("2026-12-04T23:58:31Z", now), "just now"); // 89 s
  assert.equal(CB.relTime("2026-12-04T23:58:30Z", now), "2 min ago"); // 90 s
  assert.equal(CB.relTime("2026-12-03T12:00:01Z", now), "36 h ago"); // just under 36 h
  assert.equal(CB.relTime("2026-12-03T12:00:00Z", now), "2 days ago");
  assert.equal(CB.relTime("2026-10-21T00:00:00Z", now), "2026-10-21"); // 45 days
  assert.equal(CB.relTime("2026-12-05T00:00:30Z", now), "just now"); // clock skew
  assert.equal(CB.relTime("2026-12-09T00:00:00Z", now), "2026-12-09"); // the future: a date
  for (const bad of [undefined, null, 5, {}, "", "2026-13-45T00:00:00Z"]) {
    assert.equal(CB.relTime(bad, now), "");
  }
  assert.equal(CB.relTime("2026-12-04T23:00:00Z", NaN), "");
});
test("legacy targets name only a listed slug", () => {
  const slugs = ["ledger-cbor", "aiken-lms"];
  assert.equal(CB.legacyTarget("#aiken-lms", slugs), "aiken-lms/index.html");
  for (const h of ["", "#", "#main", "#Aiken-lms", "#aiken-lms/", "#aiken-lms?x", "#%61iken-lms", "#javascript:alert(1)", "#//evil.example", "#-a", null, 3]) {
    assert.equal(CB.legacyTarget(h, slugs), h === "#%61iken-lms" ? "aiken-lms/index.html" : null, String(h));
  }
  assert.equal(CB.legacyTarget("#a", null), null);
  assert.equal(CB.legacyTarget("#a/b", ["a/b"]), null); // a listed value that is not a slug
});
test("safeGithubUrl accepts only plain github.com paths", () => {
  for (const u of ["https://github.com/", "https://github.com/o/r/pulls", "https://github.com/o/r/pull/12"]) {
    assert.equal(CB.safeGithubUrl(u), u);
  }
  for (const u of ["http://github.com/o", "https://github.com", "https://github.com@evil.io/", "https://evil.io/https://github.com/",
    "https://github.com/o/r\"onclick=x", "https://github.com/o r", "//github.com/o", " https://github.com/o", "HTTPS://github.com/o", null, 1, {}]) {
    assert.equal(CB.safeGithubUrl(u), null, String(u));
  }
});
test("prsFor reads only well-formed state", () => {
  for (const s of [null, undefined, "x", {}, { pulls: "x" }, { pulls: [null, 3, { challenges: "a" }] }]) {
    assert.deepEqual(CB.prsFor(s, "a"), []);
  }
  assert.ok(Object.isFrozen(CB));
});
test("a pull request links only into the page's own repository", () => {
  const repo = "Ryun1/cardano-pq-challenges";
  // Built from the number and the page's repository: state.json carries no URL.
  assert.equal(CB.prUrl(12, repo), "https://github.com/Ryun1/cardano-pq-challenges/pull/12");
  assert.equal(CB.prUrl(9999999999, repo), "https://github.com/Ryun1/cardano-pq-challenges/pull/9999999999");
  for (const n of [0, -1, 1.5, 1e21, NaN, Infinity, 10000000000, "12", "https://github.com/Ryun1/cardano-pq-challenges/pull/12",
    "javascript:alert(1)", null, undefined, [12], { valueOf: () => 12 }]) {
    assert.equal(CB.prUrl(n, repo), null, String(n));
  }
  for (const r of ["", "Ryun1", "Ryun1/..", "a/b/c", "a b/c", null, 12, "Ryun1/x\"/pull/1"]) {
    assert.equal(CB.prUrl(1, r), null, String(r));
  }
});
test("winNext gives a window's whole class after an action", () => {
  assert.equal(CB.winNext("win", "min"), "win min");
  assert.equal(CB.winNext("win", "close"), "win min");
  assert.equal(CB.winNext("win", "max"), "win max");
  assert.equal(CB.winNext("win max", "max"), "win");
  assert.equal(CB.winNext("win max", "min"), "win min");
  assert.equal(CB.winNext("win min", "restore"), "win");
  assert.equal(CB.winNext("win max", "unmax"), "win");
  // Esc un-maximises: a minimised or plain window stays as it is
  assert.equal(CB.winNext("win min", "unmax"), "win min");
  assert.equal(CB.winNext("win", "unmax"), "win");
  for (const c of ["win", "win min", "win max"]) {
    for (const a of ["", "front", "Min", "toString", null, undefined, 1]) assert.equal(CB.winNext(c, a), c, c + " " + a);
  }
  // a class it does not know reads as a plain window's
  for (const c of ["", "win front", "x", null, 3]) assert.equal(CB.winNext(c, "unmax"), "win", String(c));
});

test("winClamp keeps a drag offset whole and in bounds, always admitting 0 (home)", () => {
  assert.equal(CB.winClamp(12.6, -50, 300), 13);
  assert.equal(CB.winClamp(-80, -50, 300), -50);
  assert.equal(CB.winClamp(400, -50, 300), 300);
  // bounds that leave out 0 widen to take it in: a window at home never moves
  assert.equal(CB.winClamp(0, 40, 300), 0);
  assert.equal(CB.winClamp(-9, 40, 300), 0);
  assert.equal(CB.winClamp(90, 40, 300), 90);
  assert.equal(CB.winClamp(0, -300, -40), 0);
  assert.equal(CB.winClamp(9, -300, -40), 0);
  assert.equal(CB.winClamp(-90, -300, -40), -90);
  assert.equal(CB.winClamp(5, 40, 10), 5);
  assert.equal(CB.winClamp(50, 40, 10), 10);
  for (const v of [NaN, undefined, "x", {}]) assert.equal(CB.winClamp(v, -5, 5), 0, String(v));
  assert.equal(CB.winClamp(1, NaN, 5), 0);
  assert.ok(Object.is(CB.winClamp(-0.2, -5, 5), 0));
});
