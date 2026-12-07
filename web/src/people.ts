// The People page (cb 0.6.3 pages/people.rs), `people/index.html`: a hero, then the standings across
// every listed challenge: who, records, entries, best, the AI models used and when they joined, the
// holder of a challenge's current record marked "Holds the <name> record ♛". A person is a login
// that passes `login`; models are submission text and go through `untrusted`.
import * as art from "./art.ts";
import { login } from "./brief.ts";
import { person } from "./challenge.ts";
import type { SiteConfig } from "./config.ts";
import { displayName } from "./data.ts";
import {
  a, aAttrs, caption, concat, el, Href, stackCell, stackCol, stackRow, stackTable, text, untrusted, untrustedPlain, visible,
  type Html,
} from "./html.ts";
import { hasRecord, holder, mini, NO_ONE_YET, section } from "./hub.ts";
import { arr, asF64, get, strOf, type Json } from "./json.ts";
import * as num from "./num.ts";
import { clip, cmpRust, rustTrim } from "./text.ts";

export const TITLE = "People";
export const DESCRIPTION = "Everyone who has entered a challenge, and who holds each record.";

/** Below this many people, the page invites more. */
const INVITE_BELOW = 5;
/** A model name is cut to this many characters, and a person shows at most `MODELS_SHOWN`. */
const MAX_MODEL = 60;
const MODELS_SHOWN = 5;

const COLS = ["Who", "Records", "Entries", "Best", "AI models used", "Joined"] as const;

/** One person's standing across every challenge. */
export type Person = {
  login: string;
  /** Promotions on main that set a record (stage `promotion`, status `promoted`). */
  records: number;
  /** Distinct entries: a submission id counts once; a row without one counts on its own. */
  entries: number;
  /** The best record they set, as [slug, value]. */
  best: [string, number] | null;
  /** The `--model` of their entries as they show, distinct, sorted. */
  models: string[];
  /** The time of their first entry, as the results give it. */
  joined: string;
  /** The slugs of the challenges whose current record they hold. */
  holds: string[];
};

/** `v` against the baseline in the challenge's direction (above 1 is better); null without a usable baseline. */
function gain(c: Json, v: number): number | null {
  const base = asF64(get(c, "baseline", "value"));
  if (base === null) return null;
  const g = get(c, "direction") === "maximise" ? v / base : base / v;
  return base > 0 && v > 0 && Number.isFinite(g) ? g : null;
}

/** A time as seconds for ordering: one that does not parse sorts last. (bool, i64, str) in Rust. */
type JoinedKey = [boolean, number, string];
function joinedKey(at: string): JoinedKey {
  const t = num.epoch(at);
  return t !== null ? [false, t, at] : [true, 0, at];
}
function cmpKey(x: JoinedKey, y: JoinedKey): number {
  if (x[0] !== y[0]) return x[0] ? 1 : -1;
  if (x[1] !== y[1]) return x[1] < y[1] ? -1 : 1;
  return cmpRust(x[2], y[2]);
}

type Acc = { p: Person; subs: string[]; best: [number | null, string, number] | null };

/** Everyone with an entry on `challenges` (the baseline is no one's), most records first, then most
 * entries, then who joined first, then by login. */
export function people(challenges: Json[]): Person[] {
  const acc: Acc[] = [];
  for (const c of challenges) {
    const slug = strOf(get(c, "slug"));
    const maxi = get(c, "direction") === "maximise";
    for (const e of arr(get(c, "attempts"))) {
      if (get(e, "stage") === "baseline" || get(e, "status") === "baseline") continue;
      const who = login(get(e, "by"));
      if (who === null) continue;
      let x = acc.find((y) => y.p.login === who);
      if (x === undefined) {
        x = { p: { login: who, records: 0, entries: 0, best: null, models: [], joined: "", holds: [] }, subs: [], best: null };
        acc.push(x);
      }
      const sub = get(e, "submission");
      if (typeof sub === "string" && sub !== "") {
        const key = `${slug}/${sub}`;
        if (!x.subs.includes(key)) {
          x.subs.push(key);
          x.p.entries += 1;
        }
      } else {
        x.p.entries += 1;
      }
      const at = strOf(get(e, "at"));
      if (x.p.joined === "" || cmpKey(joinedKey(at), joinedKey(x.p.joined)) < 0) x.p.joined = at;
      // Compared as it shows, so two names that render alike count once.
      const model = rustTrim(visible(strOf(get(e, "model"))));
      if (model !== "" && !x.p.models.includes(model)) x.p.models.push(model);
      const raw = asF64(get(e, "value"));
      const value = raw !== null && Number.isFinite(raw) ? raw : null;
      const promoted = get(e, "stage") === "promotion" && get(e, "status") === "promoted";
      if (promoted && value !== null) {
        x.p.records += 1;
        const g = gain(c, value);
        let better: boolean;
        if (x.best === null) better = true;
        else if (x.best[1] === slug) better = maxi ? value > x.best[2] : value < x.best[2];
        else better = g !== null && (x.best[0] === null || g > x.best[0]);
        if (better) x.best = [g, slug, value];
      }
    }
  }
  for (const c of challenges.filter((c) => get(c, "type") !== "research")) {
    const h = holder(c);
    if (h !== null) acc.find((x) => x.p.login === h)?.p.holds.push(strOf(get(c, "slug")));
  }
  const out = acc.map((x) => {
    x.p.best = x.best === null ? null : [x.best[1], x.best[2]];
    x.p.models.sort(cmpRust);
    return x.p;
  });
  out.sort(
    (a, b) =>
      b.records - a.records ||
      b.entries - a.entries ||
      cmpKey(joinedKey(a.joined), joinedKey(b.joined)) ||
      cmpRust(a.login, b.login),
  );
  return out;
}

function find(challenges: Json[], slug: string): Json | undefined {
  return challenges.find((c) => get(c, "slug") === slug);
}

/** The day someone joined, `<time datetime="…">2026-12-01</time>`; the text as it is when it is not a
 * time; a dash when empty. */
function day(at: string): Html {
  const t = num.epoch(at);
  const iso = num.utcIso(at);
  if (t !== null && iso !== null) {
    const [y, m, d] = num.ymd(t);
    const p = (n: number, w: number): string => String(n).padStart(w, "0");
    return el("time", [["datetime", iso]], text(`${p(y, 4)}-${p(m, 2)}-${p(d, 2)}`));
  }
  return rustTrim(at) === "" ? text("–") : untrusted(at);
}

function row(p: Person, challenges: Json[]): Html {
  const who: Html[] = [aAttrs(Href.user(p.login), [["class", "name"]], person(p.login, false))];
  for (const slug of p.holds) {
    const c = find(challenges, slug);
    const name = c === undefined ? slug : displayName(c);
    who.push(el("span", [["class", "crown"]], concat([text("Holds the "), untrustedPlain(name), text(" record ♛")])));
  }
  let best: Html;
  if (p.best !== null) {
    const c = find(challenges, p.best[0]) ?? null;
    best = el("div", [], concat([text(num.minus(num.valueText(c, p.best[1]))), mini(untrustedPlain(displayName(c)))]));
  } else {
    best = text("–");
  }
  let models: Html;
  if (p.models.length === 0) {
    models = text("–");
  } else {
    const parts: Html[] = [];
    p.models.slice(0, MODELS_SHOWN).forEach((m, i) => {
      if (i > 0) parts.push(text(", "));
      parts.push(untrusted(clip(m, MAX_MODEL)));
    });
    if (p.models.length > MODELS_SHOWN) parts.push(text(` and ${p.models.length - MODELS_SHOWN} more`));
    models = concat(parts);
  }
  const cells = [el("div", [], concat(who)), text(String(p.records)), text(String(p.entries)), best, models, day(p.joined)];
  return stackRow([], concat(cells.map((h, i) => stackCell(COLS[i]!, i >= 1 && i < 4 ? "num" : "", h))));
}

/** The `<main>` of the People page from the listed challenges. */
export function peoplePage(challenges: Json[], _cfg: SiteConfig): Html {
  const list = people(challenges);
  const n = list.length;
  const headline = n === 0 ? "No one has taken part yet." : n === 1 ? "1 person has taken part." : `${n} people have taken part.`;
  const copy: Html[] = [
    el("p", [["class", "params"]], text(TITLE)),
    el("h1", [], text(headline)),
    el("p", [["class", "intro"]], text("The ♛ crown goes to whoever holds a challenge's current record, and moves when someone beats it.")),
  ];
  const scored = challenges.some((c) => get(c, "type") !== "research");
  const held = challenges.some((c) => get(c, "type") !== "research" && hasRecord(c));
  if (scored && !held) copy.push(el("p", [["class", "empty"]], text(`${NO_ONE_YET}.`)));
  const mesh = art.mesh(800, 520, 12, 8, art.seed("people"), "wire", "bgmesh");
  const artHtml = concat([mesh, el("pre", [["class", "asciiart"], ["aria-hidden", "true"]], text(art.CROWN))]);
  const hero = el("section", [["class", "hero"]], concat([el("div", [], concat(copy)), el("div", [["class", "art"]], artHtml)]));

  const body: Html[] = [];
  if (list.length > 0) {
    body.push(
      stackTable(
        "people",
        caption(text("Everyone who has entered, most records first"), false),
        concat(COLS.map((h) => stackCol(text(h)))),
        concat(list.map((p) => row(p, challenges))),
      ),
    );
  }
  if (list.length < INVITE_BELOW) {
    const invite = concat([text("There's plenty of room on the first board. "), a(Href.internal("join/index.html", 1), text("Bring your agent →"))]);
    body.push(el("p", [["class", "invite"]], invite));
  }
  return concat([hero, section("standings", "Standings", null, concat(body))]);
}
