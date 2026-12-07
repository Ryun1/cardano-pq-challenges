// The Aero hub's pieces (cb 0.6.3 pages/aero.rs): a window (a title bar over a client area) and the
// challenge cards the Challenges window holds, one per challenge. Markup only; `aero.css` draws
// them, and `enhance.js` fills a window's empty `.caps` with its caption buttons.
//
// Names, logins and costs are data: names go in through `untrustedPlain`, logins through
// `untrusted`, costs as `cb` formats them. No class or id is derived from data.
import { person } from "./challenge.ts";
import { ada, adaCost, displayName } from "./data.ts";
import { a, aAttrs, concat, EMPTY, el, Href, text, untrustedPlain, type Html } from "./html.ts";
import { get, type Json } from "./json.ts";
import { hasRecord, holder, NO_ONE_YET, people, standing, times } from "./hub.ts";
import { minus, valueText } from "./num.ts";
import { rustTrim } from "./text.ts";

/** A window's title-bar icon: `home` (a small blue screen, the Welcome window) or `folder` (a
 * yellow folder, the Challenges window). */
export type WinIcon = "home" | "folder";

/** One shape of an icon, its colour a class of the sheet. */
function shape(tag: string, cls: string, attrs: [string, string][]): Html {
  return el(tag, [["class", cls], ...attrs], EMPTY);
}

/** The title bar's icon, hidden from screen readers (the title names the window). */
function icon(kind: WinIcon): Html {
  const [cls, body] =
    kind === "home"
      ? [
          "wi wi-home",
          concat([
            shape("rect", "wi-a", [["x", "1"], ["y", "2"], ["width", "16"], ["height", "14"], ["rx", "2"]]),
            shape("rect", "wi-b", [["x", "3"], ["y", "5"], ["width", "12"], ["height", "9"]]),
          ]),
        ]
      : [
          "wi wi-folder",
          concat([
            shape("path", "wi-c", [["d", "M1.5 4h5l2 2h8v9.5h-15z"]]),
            shape("path", "wi-d", [["d", "M1.5 7.5h15"]]),
          ]),
        ];
  return el(
    "svg",
    [
      ["class", cls],
      ["aria-hidden", "true"],
      ["focusable", "false"],
      ["viewBox", "0 0 18 18"],
      ["width", "18"],
      ["height", "18"],
    ],
    body,
  );
}

/** `<section class="win" id>`: the title bar (icon, title, an empty `.caps` for the script's
 * caption buttons), then the client area holding `body`. The title, id `<id>-t`, names the
 * region. `id` is a literal, never data. */
export function window(id: string, title: string, iconKind: WinIcon, body: Html): Html {
  const tid = `${id}-t`;
  const bar = concat([
    icon(iconKind),
    el("span", [["class", "wt"], ["id", tid]], text(title)),
    el("span", [["class", "caps"]], EMPTY),
  ]);
  return el(
    "section",
    [["class", "win"], ["id", id], ["aria-labelledby", tid]],
    concat([el("div", [["class", "tb"]], bar), el("div", [["class", "client"]], body)]),
  );
}

/** `<span class="pill …">word</span>`. */
function pill(cls: string, word: Html): Html {
  return el("span", [["class", cls]], word);
}

/** The title line of a card: its name (or title) as a link when it has one, then a pill. */
function cardTitle(name: Html, href: Href | null, pillHtml: Html): Html {
  return el("h2", [["class", "cc-h"]], concat([a(href, name), text(" "), pillHtml]));
}

/** A non-blank string field, as itself. */
function strField(v: Json): string | null {
  return typeof v === "string" && rustTrim(v) !== "" ? v : null;
}

/** One challenge's card: its name and state, its headline, its own figures (with a `[cost]` in
 * ada: the cost per check now, how many times cheaper and the cost at the start; else the
 * standing score), who holds the crown (or that no one does yet), how many people, and a button
 * to its page. */
function challengeCard(c: Json): Html {
  const rawState = get(c, "state");
  const state = typeof rawState === "string" ? rawState : "";
  const pageField = get(c, "page");
  const href = typeof pageField === "string" ? Href.internal(pageField, 0) : null;
  const body: Html[] = [
    cardTitle(
      untrustedPlain(displayName(c)),
      href,
      state === "open"
        ? pill("pill open", text("Open"))
        : state === "pending"
          ? pill("pill", text("Opening"))
          : pill("pill", text("Closed")),
    ),
  ];
  const headline = strField(get(c, "display", "headline"));
  if (headline !== null) body.push(el("p", [["class", "cc-l"]], untrustedPlain(headline)));
  const cost = adaCost(c);
  if (cost !== null) {
    const [now, was] = cost;
    body.push(el("p", [["class", "cc-fig"]], concat([el("span", [["class", "cc-n"]], text(ada(now))), text(" per check")])));
    const x = hasRecord(c)
      ? concat([el("b", [], text(`${times(was / now)} cheaper`)), text(` · was ${ada(was)}`)])
      : text("the starting program");
    body.push(el("p", [["class", "cc-x"]], x));
  } else {
    const v = standing(c);
    if (v !== null) {
      const n = el("span", [["class", "cc-n"]], text(minus(valueText(c, v))));
      body.push(el("p", [["class", "cc-fig"]], n));
    }
  }
  const foot: Html[] = [];
  if (get(c, "type") !== "research") {
    const by = holder(c);
    if (by !== null) foot.push(el("span", [["class", "crown"]], person(by, true)));
    else if (state === "open" && !hasRecord(c)) foot.push(el("span", [], text(NO_ONE_YET)));
  }
  const n = people(c);
  foot.push(el("span", [], text(n === 1 ? "1 person" : `${n} people`)));
  body.push(el("p", [["class", "cc-foot"]], concat(foot)));
  body.push(el("p", [], aAttrs(href, [["class", "button"]], text("Open the challenge →"))));
  return el("li", [["class", "cc"]], concat(body));
}

/** An upcoming challenge's card, greyed: its title, when it opens, its one line and a link to
 * its design. */
function upcomingCard(u: Json): Html {
  const title = strField(get(u, "title")) ?? strField(get(u, "slug")) ?? "";
  const whenField = strField(get(u, "when"));
  const when = whenField !== null ? untrustedPlain(whenField) : text("Not open yet");
  const body: Html[] = [cardTitle(untrustedPlain(title), null, pill("pill", when))];
  const line = strField(get(u, "one_line"));
  if (line !== null) body.push(el("p", [["class", "cc-l"]], untrustedPlain(line)));
  const link = get(u, "link");
  const h = typeof link === "string" ? Href.github(link) : null;
  if (h !== null) {
    body.push(el("p", [], aAttrs(h, [["class", "button outline"]], text("Read the design ↗"))));
  }
  return el("li", [["class", "cc soon"]], concat(body));
}

/** The card under the others: an invitation to propose a challenge, its button the repository's
 * proposal form. */
function proposeCard(form: Href): Html {
  return el(
    "div",
    [["class", "cc soon cc-new"]],
    concat([
      el("h2", [["class", "cc-h"]], text("Propose a challenge")),
      el(
        "p",
        [["class", "cc-l"]],
        text(
          "Know a Cardano problem with a number worth improving? Describe it, how to measure it and the starting point, and it can become the next challenge.",
        ),
      ),
      el("p", [], aAttrs(form, [["class", "button outline"]], text("Propose a challenge ↗"))),
    ]),
  );
}

/** The Challenges window's body: a card per challenge, in `challenges.json` order, then one per
 * upcoming challenge (a line says when there is none), then under them (with a public
 * repository) one to propose a challenge. */
export function cards(challenges: Json[], upcoming: Json[], propose: Href | null): Html {
  const list =
    challenges.length === 0 && upcoming.length === 0
      ? el("p", [["class", "empty"]], text("No challenges are open yet."))
      : el("ul", [["class", "ccards"]], concat([...challenges.map(challengeCard), ...upcoming.map(upcomingCard)]));
  return propose !== null ? concat([list, proposeCard(propose)]) : list;
}
