// Ports of cb 0.6.3 pages/hub.rs's tests that use an aero config: aero_hub_reads_in_order and
// aero_hub_is_complete_without_script (on a small in-test site instead of the Rust fixture; the
// byte-for-byte check against cb is scripts/test/web-parity.sh), plus the pure helpers.
// Skipped (plain theme, which web/ does not render): hub_shows_cost_now_and_was_and_the_crown_holder,
// hub_without_records_says_no_one_yet, hub_lists_upcoming_greyed_with_when, the_fixture_hub_reads_in_order,
// a_hub_with_fixed_inputs_claims_no_fresh_inputs, the_terminal_scores_the_first_open_challenge_that_is_not_research,
// a_hub_with_nothing_open, the_hub_reads_with_awkward_data, only_upcoming_or_only_closed,
// hostile_titles_and_logins_are_text, the_builders_open_challenges_render, plain_hub_is_unchanged.
// people_counts_only_logins_the_people_page_counts and a_baseline_is_not_a_held_record are ported
// below as helper tests.
import { test } from "node:test";
import assert from "node:assert/strict";
import { loadSiteConfig } from "../src/config.ts";
import { droppedAttrs, htmlStr, text } from "../src/html.ts";
import { badge, hasRecord, holder, hub, hubPage, people, section, timeHtml } from "../src/hub.ts";
import type { Json } from "../src/json.ts";

const cfg = loadSiteConfig(new URL("../../site.toml", import.meta.url).pathname);
const lms: Json = {
  slug: "lms", state: "open", page: "lms/index.html", display: { name: "LMS", headline: "Cheap." },
  baseline: { value: 1.0 }, record: { value: 3.4, by: "heidi" }, cost: { now: 185_000.0, was: 643_000.0, unit: "lovelace" },
  attempts: [{ by: "heidi" }, { by: "bob", stage: "pr" }, { by: "bad login!" }, { by: "x", stage: "baseline" }],
};
const data: Json = { challenges: [lms], upcoming: [], generated_at: "2026-12-05T00:00:00Z" };

test("aero hub reads in order", () => {
  droppedAttrs();
  const h = htmlStr(hub(data, cfg));
  assert.equal(droppedAttrs(), 0);
  const order = [
    '<section class="win" id="welcome" aria-labelledby="welcome-t">', '<span class="wt" id="welcome-t">Welcome</span>',
    "<h1>", 'class="buttons"', '<section class="win" id="challenges" aria-labelledby="challenges-t">', '<ul class="ccards">',
  ];
  const pos = order.map((s) => { const i = h.indexOf(s); assert.ok(i >= 0, s); return i; });
  assert.deepEqual(pos, [...pos].sort((a, b) => a - b));
  assert.equal(h.split("<h1").length - 1, 1);
  for (const gone of ['class="strip"', 'id="activity"', 'id="new"', 'class="bgmesh"', "<table"]) assert.ok(!h.includes(gone), gone);
  assert.ok(h.includes("See the open challenge") && h.includes("× cheaper") && h.includes("♛"));
});

test("aero hub page is complete without script", () => {
  const [p] = hubPage(data, cfg, "https://improve.blue");
  assert.equal(p.path, "index.html");
  assert.equal(p.body.split("<button").length - 1, 1);
  assert.equal(p.body.split('<span class="caps"></span>').length - 1, 2);
  assert.ok(p.body.includes('class="aero aero-home"') && p.body.includes('rel="alternate"'));
});

test("a plain theme is refused", () => {
  assert.throws(() => hub(data, { ...cfg, theme: "plain" } as typeof cfg), /not supported by web\//);
});

test("people counts only logins; a baseline is not a held record", () => {
  assert.equal(people(lms), 2);
  assert.equal(holder(lms), "heidi");
  const base: Json = { baseline: { value: 1 }, record: { value: 1, by: "R", status: "baseline" } };
  assert.equal(hasRecord(base), false);
  assert.equal(holder(base), null);
});

test("badge, timeHtml and section", () => {
  assert.equal(htmlStr(badge(["✓", "Valid", "ok"])), '<span class="out out-ok"><span aria-hidden="true">✓</span> Valid</span>');
  assert.equal(htmlStr(timeHtml("")), "–");
  assert.equal(htmlStr(timeHtml("2026-12-04T13:00:00Z")), '<time datetime="2026-12-04T13:00:00Z">2026-12-04 13:00 UTC</time>');
  assert.equal(htmlStr(section("x", "H", text("r"), text("b"))), '<section id="x"><div class="head"><h2>H</h2><span class="right">r</span></div>b</section>');
});
