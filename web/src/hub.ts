// The hub (cb 0.6.3 pages/hub.rs), `index.html`: under the Aero theme a desktop of two windows, the
// Welcome window (the headline, intro and buttons) and the Challenges window with a card per
// challenge. Only the `hub_aero` path is ported; the plain hub (hero, steps, table, activity) is
// something web/ does not render. The helpers other pages share (`badge`, `timeHtml`, `times`,
// `people`, ...) live here too.
import { cards, window } from "./aero.ts";
import { login } from "./brief.ts";
import type { SiteConfig } from "./config.ts";
import { aAttrs, concat, el, Href, Repo, text, untrusted, untrustedPlain, type Html } from "./html.ts";
import { menuItems, page } from "./layout.ts";
import { arr, finite, get, type Json } from "./json.ts";
import { recordIsBaseline, utc, utcIso } from "./num.ts";
import type { Page } from "./site.ts";
import { rustFixed } from "./rustfmt.ts";
import { rustTrim } from "./text.ts";

/** What the hub says of an open challenge that only has its baseline. */
export const NO_ONE_YET = "No one has beaten the starting program yet";

/** `3.48×` (one decimal from 10× up). */
export function times(v: number): string {
  return `${rustFixed(v, v >= 10 ? 1 : 2)}×`;
}

/** The distinct people with an entry on challenge `c` (every author but the baseline's): its
 * attempts, or for a research challenge its submissions. A person is a `by` that passes
 * `login`. */
export function people(c: Json): number {
  const attempts = get(c, "attempts");
  const rows = Array.isArray(attempts) ? attempts : arr(get(c, "submissions"));
  const isBase = (r: Json): boolean =>
    get(r, "stage") === "baseline" || get(r, "status") === "baseline" || get(r, "baseline") === true;
  const who = new Set<string>();
  for (const r of rows) {
    if (isBase(r)) continue;
    const l = login(get(r, "by"));
    if (l !== null) who.add(l);
  }
  return who.size;
}

/** Whether `c` has a record beyond its baseline: a finite record value that is not the baseline. */
export function hasRecord(c: Json): boolean {
  return finite(get(c, "record", "value")) !== null && !recordIsBaseline(c);
}

/** The login holding `c`'s record, when it has one (`hasRecord`) with a holder. */
export function holder(c: Json): string | null {
  if (!hasRecord(c)) return null;
  const by = get(c, "record", "by");
  return typeof by === "string" && rustTrim(by) !== "" ? by : null;
}

/** The value the terminal scores: the record's, else the baseline's. */
export function standing(c: Json): number | null {
  return finite(get(c, "record", "value")) ?? finite(get(c, "baseline", "value"));
}

/** `<span class="out out-<class>"><span aria-hidden="true">glyph</span> word</span>` for one
 * `[glyph, word, class]` of `outcome`. */
export function badge([glyph, word, cls]: readonly [string, string, string]): Html {
  const body = concat([el("span", [["aria-hidden", "true"]], text(glyph)), text(" "), text(word)]);
  return el("span", [["class", `out out-${cls}`]], body);
}

/** `<time datetime="…Z">2026-12-04 13:00 UTC</time>` for an ISO time, else the text as it is (a
 * dash when empty). */
export function timeHtml(at: string): Html {
  const iso = utcIso(at);
  if (iso !== null) return el("time", [["datetime", iso]], text(utc(at)));
  return rustTrim(at) === "" ? text("–") : untrusted(at);
}

/** `<span class="mini">…</span>`: a cell's second line. */
export function mini(body: Html): Html {
  return el("span", [["class", "mini"]], body);
}

/** `<span class="…">word</span>`. */
export function pill(cls: string, body: Html): Html {
  return el("span", [["class", cls]], body);
}

/** A section with its id and `<h2>`, then a link on the heading's right when given. */
export function section(id: string, heading: string, right: Html | null, body: Html): Html {
  let head = el("h2", [], text(heading));
  if (right !== null) head = concat([head, el("span", [["class", "right"]], right)]);
  return el("section", [["id", id]], concat([el("div", [["class", "head"]], head), body]));
}

/** The hub's headline when `site.toml` sets none. */
const HEADLINE = "Make Cardano quantum-safe, one cheaper check at a time.";

/** The open and pending challenges, in `challenges.json` order. */
function openOf(challenges: Json[]): Json[] {
  return challenges.filter((c) => get(c, "state") === "open" || get(c, "state") === "pending");
}

/** The hero's words: the headline (the page's one `<h1>`), the intro and two buttons. */
function welcome(open: Json[], cfg: SiteConfig): Html {
  const headline = cfg.headline !== null && rustTrim(cfg.headline) !== "" ? cfg.headline : HEADLINE;
  const copy: Html[] = [el("h1", [], untrustedPlain(headline))];
  if (rustTrim(cfg.intro) !== "") copy.push(el("p", [["class", "intro"]], untrustedPlain(cfg.intro)));
  const buttons: Html[] = [aAttrs(Href.internal("join/index.html", 0), [["class", "button"]], text("Bring your agent →"))];
  let see: [Href, string] | null = null;
  if (open.length === 1) {
    const p = get(open[0], "page");
    const h = typeof p === "string" ? Href.internal(p, 0) : null;
    if (h !== null) see = [h, get(open[0], "state") === "open" ? "See the open challenge" : "See the challenge"];
  } else if (open.length > 1) {
    see = [Href.fragment("challenges"), "See the challenges"];
  }
  if (see !== null) buttons.push(aAttrs(see[0], [["class", "button outline"]], text(see[1])));
  copy.push(el("p", [["class", "buttons"]], concat(buttons)));
  return concat(copy);
}

/** The Aero hub's `<main>`: the Welcome window, then the Challenges window with a card per
 * challenge. */
function hubAero(data: Json, cfg: SiteConfig): Html {
  const challenges = arr(get(data, "challenges"));
  const upcoming = arr(get(data, "upcoming"));
  const main = window("welcome", "Welcome", "home", welcome(openOf(challenges), cfg));
  // A private repository is never linked.
  const repo = cfg.repo !== null && cfg.publicRepo ? Repo.parse(cfg.repo) : null;
  const propose = repo !== null ? Href.propose(repo) : null;
  return concat([main, window("challenges", "Challenges", "folder", cards(challenges, upcoming, propose))]);
}

/** The hub's `<main>` content from `challenges.json`'s data. */
export function hub(data: Json, cfg: SiteConfig): Html {
  if (cfg.theme !== "aero") throw new Error(`web: theme ${JSON.stringify(cfg.theme)} is not supported by web/ (cb renders it)`);
  return hubAero(data, cfg);
}

/** The hub, `index.html`. */
export function hubPage(data: Json, cfg: SiteConfig, _base: string): Page[] {
  const main = hub(data, cfg);
  const alternates: [("json" | "markdown"), Href][] = [];
  const j = Href.internal("challenges.json", 0);
  if (j !== null) alternates.push(["json", j]);
  const m = Href.internal("agent.md", 0);
  if (m !== null) alternates.push(["markdown", m]);
  const body = page(
    {
      cfg,
      menu: menuItems(data, cfg, 0),
      depth: 0,
      title: cfg.title,
      description: null,
      scripts: [],
      alternates,
      home: true,
      generatedAt: typeof get(data, "generated_at") === "string" ? (get(data, "generated_at") as string) : "",
    },
    main,
  );
  return [{ path: "index.html", body }];
}
