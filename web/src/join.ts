// "Bring your agent" (cb 0.6.3 pages/join.rs), `join/index.html`: a hero, the challenges (open ones
// linked, upcoming ones greyed out), a card per open challenge in menu order, and what the agent
// reads. A patch-mode card carries its generated prompt with the copy button; an in-place or
// research card sends the reader to its challenge page. Every string is maintainer text.
import { copyButton } from "./challenge.ts";
import type { SiteConfig, Upcoming } from "./config.ts";
import { displayName } from "./data.ts";
import { a, concat, el, Href, text, untrustedPlain, type Html } from "./html.ts";
import { get, strOf, type Json } from "./json.ts";
import * as prompt from "./prompt.ts";
import { rustTrim } from "./text.ts";

export const TITLE = "Bring your agent";
export const DESCRIPTION = "Enter a challenge with an AI coding agent: pick a challenge and copy its prompt.";

/** What an agent reads, and why. */
const READS: readonly (readonly [string, string])[] = [
  ["AGENT.md", "How to behave: stay inside its work folder, report every result, wait for your go-ahead."],
  ["challenges/<slug>/PROMPT.md", "The task on one page: what the program must do, how it's priced, what gets refused."],
  ["challenges/<slug>/RULES.md", "Entry names, daily limits and conduct."],
];

/** The challenges the menu lists, in its order: open and pending ones with a page. */
function listed(challenges: Json[]): Json[] {
  return challenges
    .filter((c) => get(c, "state") === "open" || get(c, "state") === "pending")
    .filter((c) => {
      const p = get(c, "page");
      return typeof p === "string" && Href.internal(p, 1) !== null;
    });
}

/** `site.toml`'s upcoming challenges that are not also listed, as the menu shows them. */
function upcoming(challenges: Json[], cfg: SiteConfig): Upcoming[] {
  return cfg.upcoming.filter((u) => !challenges.some((c) => get(c, "slug") === u.slug));
}

function pickList(challenges: Json[], cfg: SiteConfig): Html {
  const items: Html[] = [];
  for (const c of listed(challenges)) {
    const slug = strOf(get(c, "slug"));
    const sub = get(c, "state") === "pending" ? "Open, not scored yet" : "Open now";
    const body = concat([
      el("span", [["class", "name"]], untrustedPlain(displayName(c))),
      el("span", [["class", "sub"]], text(sub)),
    ]);
    items.push(el("li", [], a(Href.fragmentId(`join-${slug}`), body)));
  }
  for (const u of upcoming(challenges, cfg)) {
    const when = rustTrim(u.when) === "" ? "Coming soon" : u.when;
    const body = concat([
      el("span", [["class", "name"]], untrustedPlain(u.title)),
      el("span", [["class", "sub"]], untrustedPlain(when)),
    ]);
    items.push(el("li", [["class", "soon"]], body));
  }
  return el("ul", [["class", "joinlist"]], concat(items));
}

function card(c: Json, cfg: SiteConfig): Html {
  const slug = strOf(get(c, "slug"));
  const d = get(c, "display");
  const title = [get(d, "title"), get(c, "title")].find((t): t is string => typeof t === "string" && rustTrim(t) !== "") ?? slug;
  const body: Html[] = [el("h2", [], untrustedPlain(title))];
  const headline = get(d, "headline");
  if (typeof headline === "string" && rustTrim(headline) !== "") body.push(el("p", [["class", "lead"]], untrustedPlain(headline)));
  const p0 = get(c, "page");
  const page = typeof p0 === "string" ? Href.internal(p0, 1) : null;
  const p = prompt.generated(c, cfg);
  if (p !== null) {
    body.push(
      el("p", [], text("Copy this into Claude Code, Codex or any coding agent. It sets everything up and checks each attempt with the real judge before anything is sent.")),
    );
    const id = `prompt-${slug}`;
    body.push(el("pre", [["class", "code"], ["id", id], ["tabindex", "0"]], text(p)));
    body.push(copyButton(id, "Copy prompt"));
    body.push(
      el("p", [["class", "note"]], text("Your agent will need git, the GitHub CLI (signed in) and Rust. It works on macOS, Linux, or Windows through WSL.")),
    );
    body.push(el("p", [], a(page, text("The challenge page →"))));
  } else {
    body.push(el("p", [], concat([text("Enter from the challenge page: "), a(page, text("how to enter →"))])));
  }
  // Exactly "joincard": enhance.js's picker sets the whole class, so another class here would be lost.
  return el("article", [["class", "joincard"], ["id", `join-${slug}`]], concat(body));
}

function reads(): Html {
  const items = READS.map(([file, what]) => el("li", [], concat([el("b", [], el("code", [], text(file))), el("p", [], text(what))])));
  const s = concat([el("h2", [], text("What your agent reads")), el("ul", [["class", "joinreads"]], concat(items))]);
  return el("section", [["id", "reads"]], s);
}

/** The `<main>` of the join page. */
export function joinPage(challenges: Json[], cfg: SiteConfig): Html {
  const copy = concat([
    el("p", [["class", "params"]], text(TITLE)),
    el("h1", [], text("Enter with an AI coding agent.")),
    el(
      "p",
      [["class", "intro"]],
      text("Most entries come from someone working with an agent like Claude Code or Codex. Pick a challenge and copy its prompt. Your agent then sets everything up, reads the rules, tests each idea with the real judge, and only sends an entry when you say so."),
    ),
  ]);
  const pick = concat([el("h2", [], text("Challenges")), pickList(challenges, cfg)]);
  const hero = el("section", [["class", "hero"]], concat([el("div", [], copy), el("div", [["class", "joinpick"]], pick)]));
  const open = listed(challenges);
  const cards = open.length === 0 ? el("p", [["class", "empty"]], text("No challenge is open right now.")) : concat(open.map((c) => card(c, cfg)));
  const parts = [hero, el("div", [["class", "joincards"]], cards)];
  // The files are the patch-mode flow's: an in-place or research challenge has its own.
  if (open.some(prompt.isPatch)) parts.push(reads());
  return concat(parts);
}
