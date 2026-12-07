// Port of cb 0.6.3 pages/aero.rs `mod tests`.
import { test } from "node:test";
import assert from "node:assert/strict";
import { cards, window } from "../src/aero.ts";
import { droppedAttrs, EMPTY, Href, htmlStr, Repo, text } from "../src/html.ts";
import { NO_ONE_YET } from "../src/hub.ts";
import type { Json } from "../src/json.ts";

const count = (s: string, pat: string): number => s.split(pat).length - 1;

function ch(slug: string, extra: Record<string, Json>): Json {
  const c: Record<string, Json> = {
    slug,
    state: "open",
    display: { name: slug.toUpperCase() },
    baseline: { value: 1.0 },
    record: null,
    cost: { now: 643_000.0, was: 643_000.0, unit: "lovelace" },
  };
  for (const [k, v] of Object.entries(extra)) c[k] = v;
  return c;
}

test("window is a title bar over a client", () => {
  const w = htmlStr(window("welcome", "Welcome", "home", text("hi")));
  assert.ok(w.startsWith('<section class="win" id="welcome" aria-labelledby="welcome-t"><div class="tb"><svg class="wi wi-home" aria-hidden="true"'), w);
  assert.ok(w.includes('<span class="wt" id="welcome-t">Welcome</span><span class="caps"></span></div><div class="client">hi</div></section>'), w);
  const f = htmlStr(window("challenges", "Challenges", "folder", EMPTY));
  assert.ok(f.includes('<svg class="wi wi-folder" aria-hidden="true"'), f);
  assert.ok(
    f.startsWith('<section class="win" id="challenges" aria-labelledby="challenges-t">') &&
      f.includes('<span class="wt" id="challenges-t">Challenges</span>'),
    f,
  );
});

test("a card per challenge with its own figures", () => {
  droppedAttrs();
  const lms = ch("lms", {
    page: "lms/index.html",
    display: { name: "LMS", headline: "Cheaper LMS." },
    record: { value: 3.48, by: "Ryun1", status: "promoted" },
    cost: { now: 184_714.0, was: 643_000.0, unit: "lovelace" },
  });
  const slh = ch("slh", { cost: { now: 7_646_000.0, was: 7_646_000.0, unit: "lovelace" } });
  const soon: Json = { slug: "z", title: "Zed", when: "Later", one_line: "Soon.", link: "https://github.com/o/r/issues/1" };
  const form = Href.propose(Repo.parse("o/r")!);
  const h = htmlStr(cards([lms, slh], [soon], form));
  assert.ok(h.startsWith('<ul class="ccards"><li class="cc">'), h);
  assert.equal(count(h, '<li class="cc">'), 2, h);
  assert.equal(count(h, '<li class="cc soon">'), 1, h);
  assert.equal(count(h, '<div class="cc soon cc-new">'), 1, h);
  assert.ok(h.includes('<h2 class="cc-h"><a href="lms/index.html">LMS</a> <span class="pill open">Open</span></h2>'), h);
  assert.ok(
    h.endsWith(
      '<a href="https://github.com/o/r/issues/new?template=propose-a-challenge.yml" class="button outline" rel="noopener noreferrer">Propose a challenge ↗</a></p></div>',
    ),
    h,
  );
  const lmsCard = h.slice(0, h.indexOf("</li>"));
  for (const s of [
    '<a href="lms/index.html">LMS</a>',
    "Cheaper LMS.",
    "0.185 ₳</span> per check",
    "<b>3.48× cheaper</b> · was 0.643 ₳",
    "Ryun1",
    "Open the challenge →",
  ]) {
    assert.ok(lmsCard.includes(s), `${s} in ${lmsCard}`);
  }
  let slhCard = h.slice(h.indexOf("</li>"));
  slhCard = slhCard.slice(0, slhCard.indexOf("cc soon"));
  assert.ok(slhCard.includes("7.646 ₳") && slhCard.includes(NO_ONE_YET), slhCard);
  assert.ok(!slhCard.includes("cheaper") && !slhCard.includes("♛"), slhCard);
  assert.ok(h.includes("Zed") && h.includes("Later") && h.includes("Read the design ↗"));
  assert.ok(htmlStr(cards([], [], null)).includes("No challenges are open yet."));
  const none = htmlStr(cards([], [], form));
  assert.ok(none.includes("No challenges are open yet.") && none.includes("Propose a challenge"));
  // A hostile name or holder is text.
  const bad = ch("x", {
    display: { name: "<script>n" },
    record: { value: 2.0, by: "<b>x" },
    cost: { now: 1.0e6, was: 2.0e6, unit: "lovelace" },
  });
  const hb = htmlStr(cards([bad], [], null));
  assert.ok(!hb.includes("<script>") && !hb.includes("<b>x"), hb);
  assert.equal(droppedAttrs(), 0);
});
