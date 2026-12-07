// The How it works page (cb 0.6.3 pages/how.rs), `how/index.html`: a hero, then a sticky contents list
// beside two groups, "How it's scored" (`#g-score`) and "Why it's safe" (`#g-safe`). Every fixed
// sentence is cb's own; what is particular to a challenge comes only from its data and its context.
// The page covers the open (and opening) challenges that are not research. With one, its own parts
// sit in the page's sections (h3). With several, the shared parts stay h3 sections, once, and each
// challenge gets an h3 with its name in each group, its own parts under it as h4s.
import * as art from "./art.ts";
import { betterWords, codeText, metricLabel, publicRepo } from "./challenge.ts";
import type { SiteConfig } from "./config.ts";
import { ada, adaCost, displayName } from "./data.ts";
import {
  a, caption, concat, EMPTY, el, Href, isEmpty, stackCell, stackCol, stackRow, stackRowHead, stackTable, text, untrustedPlain,
  type Html,
} from "./html.ts";
import { hasRecord } from "./hub.ts";
import { arr, asF64, asU64, get, set, strOf, type Json } from "./json.ts";
import * as judging from "./judging.ts";
import * as num from "./num.ts";

export const TITLE = "How it works";
export const DESCRIPTION = "How entries are scored, and why you can trust the result.";

const LEDE =
  "One number decides each challenge, measured by the main repository's own judge. And two promises: a program that fails the challenge's checks can't take the record, and nothing in your pull request decides how it is judged.";

/** From entry to crown: `[class, text]`, where the class is `""` for plain text, `"b"` for a `<b>`
 * and otherwise a `<span>`'s. */
const FLOW: readonly (readonly [string, string])[] = [
  ["", " "],
  ["b", "your PR"],
  ["", " ──▶ "],
  ["b", "checked"],
  ["", " ──▶ "],
  ["b", "scored"],
  ["", " ──▶ "],
  ["b", "added to main"],
  ["", " ──▶ "],
  ["b", "2 more runs"],
  ["", " ──▶ "],
  ["flow-crown", "♛ record"],
  ["", "\n               │            │                              │\n               ▼            ▼                              ▼\n          "],
  ["flow-no", "✗ refused"],
  ["", "    "],
  ["flow-ok", "a claim"],
  ["", "                  "],
  ["flow-no", "✗ not past the bar"],
  ["", "\n        "],
  ["flow-aside", "(push again)  (posted on PR)               (recorded)"],
];

/** "Can an entry attack the scoring system?" in patch mode. */
const ATTACK_PATCH =
  "The gate reads your pull request only as stored files and runs nothing from it; it writes your patched files out as data for the judge, which comes from the main repository. Your program is verified and scored as an unprivileged user with no network, in a copy it cannot write, with the workflow's tokens removed. A patch is checked again against main as it stands before it lands.";

// cb's ATTACK_INPLACE (the same in place) is not ported: web/ renders patch-mode challenges only
// (`check` in site.ts refuses the rest), so `attackShared` below never needs it.

type Own = (c: Json, sfx: string) => Html | null;

/** One section of a group: its id and heading, the part every challenge shares and the part for one
 * challenge. */
type Section = {
  id: string;
  title: string;
  shared: Html | null;
  /** The challenge's own part, given the suffix of its ids: `-<slug>` with several challenges, empty with one. */
  own: Own;
  /** The heading of a challenge's own part when it differs from `title` (the inputs). */
  ownTitle: ((c: Json) => string) | null;
};

const p = (body: Html): Html => el("p", [], body);
const none: Own = () => null;

/** The open and opening challenges (`state` `open` or `pending`) that are not research. */
function covered(data: Json): Json[] {
  return arr(get(data, "challenges")).filter((c) => {
    const s = get(c, "state");
    return get(c, "type") !== "research" && (s === "open" || s === "pending");
  });
}

/** The flow from entry to crown, `pre.flow`. */
function flow(): Html {
  const body = concat(
    FLOW.map(([cls, t]) => (cls === "" ? text(t) : cls === "b" ? el("b", [], text(t)) : el("span", [["class", cls]], text(t)))),
  );
  return el("pre", [["class", "flow"], ["tabindex", "0"]], body);
}

// ---- How it's scored ----

/** The formula and its explanation, from `[scoring]`. */
const formula: Own = (c) => {
  const s = get(c, "context", "scoring");
  const f = set(get(s, "formula"));
  if (f === null) return null;
  const out: Html[] = [el("p", [["class", "formula"]], untrustedPlain(f))];
  for (const e of arr(get(s, "explain"))) {
    const t = set(e);
    if (t !== null) out.push(p(untrustedPlain(t)));
  }
  return concat(out);
};

/** What the score is and which way is better; with a `[cost]` in lovelace, what it costs; the bar;
 * the facts of the measurement. */
const score: Own = (c) => {
  const out: Html[] = [p(concat([text("The score is the "), untrustedPlain(metricLabel(c)), text(`, and ${betterWords(c)}.`)]))];
  const cost = adaCost(c);
  if (cost !== null) {
    const [now, was] = cost;
    const perText = set(get(c, "cost", "per"));
    const per = perText === null ? text("check") : untrustedPlain(perText);
    const parts: Html[] = [text(`The starting program costs about ${ada(was)} per `), per, text(".")];
    if (hasRecord(c)) {
      const v = num.minus(num.valueText(c, asF64(get(c, "record", "value"))));
      parts.push(text(` The record's score of ${v} means about ${ada(now)} per `), per, text(", the starting cost divided by the score."));
    }
    out.push(p(concat(parts)));
  }
  out.push(p(text(`The bar for a new record: ${num.minStep(c)}.`)));
  out.push(
    el(
      "dl",
      [["class", "facts"]],
      concat(judging.facts(c).map(([k, v]) => el("div", [], concat([el("dt", [], text(k)), el("dd", [], v)])))),
    ),
  );
  return concat(out);
};

/** The `[[checks]]` with a group: the rows of the test-group table. */
function checks(c: Json): Json[] {
  return arr(get(c, "context", "checks")).filter((k) => set(get(k, "group")) !== null);
}

/** The sum of the cases of `checks`, when there are any. */
function cases(c: Json): number | null {
  let n = 0;
  for (const k of checks(c)) n += asU64(get(k, "cases")) ?? 0;
  return n > 0 ? n : null;
}

/** Whether the inputs are salted: true, fixed: false, or unsaid (null). */
function salted(c: Json): boolean | null {
  const s = get(c, "judging", "salted_inputs");
  return typeof s === "boolean" ? s : null;
}

/** Fresh or fixed inputs, and the correctness cases that come first. */
const inputs: Own = (c, sfx) => {
  const s = salted(c);
  if (s === null) return null;
  const out: Html[] = [
    p(text(s ? "Each run draws new inputs from a fresh random seed, so there's no fixed test to memorise." : "Every run uses the same fixed inputs.")),
  ];
  const n = cases(c);
  if (n !== null) {
    const sent = concat([
      text(`Before it is measured, your program must answer all ${n} correctness cases (see `),
      a(Href.fragmentId(`y-wrong${sfx}`), text("can a wrong answer win?")),
      text(" below)."),
    ]);
    out.push(p(sent));
  }
  return concat(out);
};

/** The steps from a pull request to a record, for the challenge's mode and inputs. */
const steps: Own = (c) => {
  const out: Html[] = [el("ol", [], concat(judging.steps(c).map((s) => el("li", [], text(s)))))];
  if (salted(c) === true) {
    out.push(el("p", [["class", "note"]], text("A claim that only just clears the bar can miss on the confirming runs. Aim comfortably past it.")));
  }
  return concat(out);
};

// ---- Why it's safe ----

/** Fresh inputs, then the test groups from `[[checks]]`. */
const wrong: Own = (c) => {
  const out: Html[] = [];
  if (salted(c) === true) {
    out.push(p(text("Every run draws fresh inputs, so a program that's right only on examples it has seen will fail.")));
  }
  const ks = checks(c);
  if (ks.length > 0) {
    out.push(p(text("Each group of tests is there to catch one kind of shortcut:")));
    const cols = concat(["Test group", "Cases", "What it tries"].map((h) => stackCol(text(h))));
    const rows = concat(
      ks.map((k) => {
        const n = asU64(get(k, "cases"));
        return stackRow(
          [],
          concat([
            stackRowHead(untrustedPlain(strOf(get(k, "group")))),
            stackCell("Cases", "num", text(n === null ? "" : String(n))),
            stackCell("What it tries", "", untrustedPlain(strOf(get(k, "catches")))),
          ]),
        );
      }),
    );
    out.push(stackTable("checks", caption(text("The test groups"), false), cols, rows));
  }
  const all = concat(out);
  return isEmpty(all) ? null : all;
};

/** The gate's rules for the challenge's mode. */
const attack: Own = (c) =>
  concat([
    p(text("Before anything is scored, the gate checks that:")),
    el("ul", [], concat(judging.gateRules(c).map((r) => el("li", [], codeText(r))))),
  ]);

/** `judge_note`. */
const judge: Own = (c) => {
  const n = set(get(c, "context", "judge_note"));
  return n === null ? null : p(untrustedPlain(n));
};

/** The cautions, "what the score leaves out". */
const cautions: Own = (c) => {
  const list = judging.cautions(c);
  if (list.length === 0) return null;
  return concat([p(text("What the score leaves out:")), el("ul", [], concat(list.map((t) => el("li", [], untrustedPlain(t)))))]);
};

/** The shared paragraph of "Can an entry attack the scoring system?": patch mode's words (the only
 * mode web/ renders); null when no challenge is covered. */
function attackShared(cs: Json[]): Html | null {
  return cs.length > 0 ? p(text(ATTACK_PATCH)) : null;
}

/** "Found a problem?": the security policy and the issues, when the repository is public. */
function report(cfg: SiteConfig): Html | null {
  const pr = publicRepo(cfg);
  if (pr === null) return null;
  const r = pr[1];
  const security = Href.github(`https://github.com/${r}/security/policy`);
  const issue = Href.github(`https://github.com/${r}/issues/new/choose`);
  if (security === null || issue === null) return null;
  return p(
    concat([
      text("If you find a wrong program that passes, or a judge bug that could change a result, please report it privately through the "),
      a(security, text("security policy")),
      text(". For anything else, "),
      a(issue, text("open an issue")),
      text("."),
    ]),
  );
}

// ---- The page ----

/** One group: `h2.group#<gid>`, then its sections. Adds its entries to `toc` (a `p.tocgroup`). */
function group(gid: string, heading: string, first: boolean, sections: Section[], cs: Json[], toc: Html[]): Html {
  const out: Html[] = [el("h2", [["class", first ? "group first" : "group"], ["id", gid]], text(heading))];
  const items: Html[] = [];
  const entry = (id: string, label: Html): void => {
    const h = Href.fragmentId(id);
    if (h !== null) items.push(el("li", [], a(h, label)));
  };
  if (cs.length <= 1) {
    for (const s of sections) {
      const own = cs.length > 0 ? s.own(cs[0]!, "") : null;
      const body = concat([s.shared ?? EMPTY, ...(own === null ? [] : [own])]);
      if (isEmpty(body)) continue;
      out.push(el("h3", [["id", s.id]], text(s.title)), body);
      entry(s.id, text(s.title));
    }
  } else {
    for (const s of sections) {
      if (s.shared !== null) {
        out.push(el("h3", [["id", s.id]], text(s.title)), s.shared);
        entry(s.id, text(s.title));
      }
    }
    for (const c of cs) {
      // Each id of a challenge's own is suffixed with its slug.
      const sfx = `-${strOf(get(c, "slug"))}`;
      const own: Html[] = [];
      for (const s of sections) {
        const body = s.own(c, sfx);
        if (body !== null) {
          const title = s.ownTitle !== null ? s.ownTitle(c) : s.title;
          own.push(el("h4", [["id", `${s.id}${sfx}`]], text(title)), body);
        }
      }
      if (own.length === 0) continue;
      const id = `${gid}${sfx}`;
      const name = untrustedPlain(displayName(c));
      out.push(el("h3", [["id", id]], name), concat(own));
      entry(id, name);
    }
  }
  toc.push(
    el("p", [["class", "tocgroup"]], a(Href.fragment(gid), text(heading))),
    el("ul", [], concat(items)),
  );
  return concat(out);
}

/** "Shown, but not scored": names a cost or a transaction's limits only when a challenge here has one. */
function notScored(cs: Json[]): Html {
  const cost = cs.some((c) => get(c, "cost") !== null);
  const budget = cs.some((c) => arr(get(c, "budget")).length > 0);
  const shown =
    cost && budget
      ? "A challenge's page can show more than its score: a cost worked out from the score, or how much of a transaction's limits the program takes."
      : cost
        ? "A challenge's page can show more than its score, such as a cost worked out from the score."
        : budget
          ? "A challenge's page can show more than its score, such as how much of a transaction's limits the program takes."
          : "A challenge's page can show figures beside its score.";
  return p(text(`${shown} These are there for context. Only the score decides a record.`));
}

/** The heading of the inputs section: fresh when every challenge's are salted, the same when every
 * one's are fixed, else plain. */
function inputsTitle(cs: Json[]): string {
  if (cs.length > 0 && cs.every((c) => salted(c) === true)) return "Fresh inputs every time";
  if (cs.length > 0 && cs.every((c) => salted(c) === false)) return "The same inputs every time";
  return "The inputs";
}

/** The `<main>` of the How it works page. */
export function howPage(data: Json, cfg: SiteConfig): Html {
  const cs = covered(data);
  const scored: Section[] = [
    {
      id: "s-idea",
      title: "The idea",
      shared: p(text("Each challenge comes down to one number, its score. The judge comes from the main repository, never from your pull request: it checks that your program is correct, then measures it and compares it with the record. The best score confirmed on main holds the record.")),
      own: none,
      ownTitle: null,
    },
    { id: "s-formula", title: "The formula", shared: null, own: formula, ownTitle: null },
    { id: "s-score", title: "The score", shared: null, own: score, ownTitle: null },
    { id: "s-inputs", title: inputsTitle(cs), shared: null, own: inputs, ownTitle: (c) => inputsTitle([c]) },
    { id: "s-steps", title: "From entry to crown", shared: flow(), own: steps, ownTitle: null },
    { id: "s-not", title: "Shown, but not scored", shared: notScored(cs), own: none, ownTitle: null },
  ];
  const safe: Section[] = [
    {
      id: "y-wrong",
      title: "Can a wrong answer win?",
      shared: p(text("No. The challenge's verifier checks every entry before it is scored, and an entry that fails is rejected with no score.")),
      own: wrong,
      ownTitle: null,
    },
    { id: "y-attack", title: "Can an entry attack the scoring system?", shared: attackShared(cs), own: attack, ownTitle: null },
    { id: "y-judge", title: "Is the judge the real thing?", shared: null, own: judge, ownTitle: null },
    {
      id: "y-use",
      title: "Can I use a record in production?",
      shared: el("p", [["class", "note"]], text("Not as it is. Records aren't audited. Treat a record as a fast starting point for a proper review.")),
      own: cautions,
      ownTitle: null,
    },
    { id: "y-report", title: "Found a problem?", shared: report(cfg), own: none, ownTitle: null },
  ];
  const toc: Html[] = [];
  const prose = concat([group("g-score", "How it's scored", true, scored, cs, toc), group("g-safe", "Why it's safe", false, safe, cs, toc)]);

  const copy = concat([el("p", [["class", "params"]], text(TITLE)), el("h1", [], text(DESCRIPTION)), el("p", [["class", "intro"]], text(LEDE))]);
  const artHtml = concat([art.mesh(800, 520, 12, 8, art.seed("how"), "wire", "bgmesh"), art.shield(art.seed("how shield"))]);
  const hero = el("section", [["class", "hero"]], concat([el("div", [], copy), el("div", [["class", "art"]], artHtml)]));
  const doc = el(
    "div",
    [["class", "doc"]],
    concat([el("nav", [["class", "toc"], ["aria-label", "Contents"]], concat(toc)), el("div", [["class", "prose"]], prose)]),
  );
  return concat([hero, doc]);
}
