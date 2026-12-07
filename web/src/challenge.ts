// A challenge's page (cb 0.6.3 pages/challenge.rs, patch mode, and pages.rs's `challenge_page`
// wrapper): `<slug>/index.html`. The hero (what it is, in the challenge's own words, and its
// diagram), where it stands, the progress chart, the records, the room left in a transaction,
// how to enter and the about section.
//
// Every string from a submission (login, model, summary) goes in through `untrusted`;
// repository text (`context.toml`'s display fields) through `untrustedPlain`; links only through
// `Href`. Not ported: the research page, and the in-place/research branches of Enter (a patch
// challenge always has a generated prompt, and the build refuses any other mode); `#not-checked`,
// `#why`, `#targets` and `#data` are only used by cb's research page.
import { mesh, seed, term } from "./art.ts";
import { limitRows } from "./brief.ts";
import { recordChart, summary } from "./chart.ts";
import type { SiteConfig } from "./config.ts";
import { ada, adaCost, displayName } from "./data.ts";
import {
  a, aAttrs, avatar, caption, concat, EMPTY, el, Href, isEmpty, Repo, stackCell, stackCol, stackRow, stackRowHead,
  stackTable, text, untrusted, untrustedPlain, type Html,
} from "./html.ts";
import { hasRecord, holder, mini, NO_ONE_YET, people, pill, section as hubSection, timeHtml, times } from "./hub.ts";
import { menuItems, page } from "./layout.ts";
import { arr, asU64, finite, get, set, strOf, type Json } from "./json.ts";
import * as num from "./num.ts";
import * as prompt from "./prompt.ts";
import { rustFixed } from "./rustfmt.ts";
import { isSlug, pageSlugs, type Page } from "./site.ts";
import { pagePath } from "./submission.ts";
import { stripInvisible } from "./text.ts";

/** The page sits one directory down: `<slug>/index.html`. */
const DEPTH = 1;

/** How many records show before "Show all N records". */
const RECORDS_SHOWN = 5;

const same = (x: Json, y: string): boolean => x === y;

function section(id: string, heading: string, body: Html): Html {
  return el("section", [["id", id]], concat([el("h2", [], text(heading)), body]));
}

function dlRow(term_: string, def: Html): Html {
  return concat([el("dt", [], text(term_)), el("dd", [], def)]);
}

/** The metric in words: its label from `context.metrics`, else its key. */
export function metricLabel(c: Json): string {
  const key = strOf(get(c, "metric"));
  for (const m of arr(get(c, "context", "metrics"))) {
    if (get(m, "key") === key) return set(get(m, "label")) ?? key;
  }
  return key;
}

export function betterWords(c: Json): string {
  return get(c, "direction") === "maximise" ? "higher is better" : "lower is better";
}

/** The attempt that set the standing record (newest first): the record's submission, else the
 * promoted entry at the record's time. */
function recordEntry(c: Json): Json | null {
  if (num.recordIsBaseline(c)) return null;
  const id = strOf(get(c, "record", "submission"));
  const at = strOf(get(c, "record", "at"));
  if (id === "" && at === "") return null;
  return (
    arr(get(c, "attempts")).find(
      (x) => get(x, "status") === "promoted" && (id === "" ? same(get(x, "at"), at) : same(get(x, "submission"), id)),
    ) ?? null
  );
}

/** `value_text` with U+2212 for minus, as the page prints numbers. */
function vt(c: Json, v: number | null): string {
  return num.minus(num.valueText(c, v));
}

/** The challenge's display title: `display.title`, else its title, else its slug. */
function title(c: Json): string {
  return set(get(c, "display", "title")) ?? set(get(c, "title")) ?? strOf(get(c, "slug"));
}

/** What one unit of the cost is, `[cost].per` ("signature check"), else "check". */
function per(c: Json): Html {
  const p = set(get(c, "cost", "per"));
  return p === null ? text("check") : untrustedPlain(p);
}

/** The promoted entries, newest first (as the attempts are listed). */
function records(c: Json): Json[] {
  return arr(get(c, "attempts")).filter((x) => get(x, "status") === "promoted");
}

/** `1 record`, `6 records`. */
function count(n: number, one: string, many: string): string {
  return `${n} ${n === 1 ? one : many}`;
}

/** `#hero`: the state and the parameters, the headline (the page's one `<h1>`), the plain
 * paragraphs and two buttons; beside them the board; under both, the progress chart. */
function hero(c: Json, generatedAt: string): Html {
  const state = strOf(get(c, "state"));
  const copy: Html[] = [
    el("p", [["class", "crumb"]], concat([a(Href.internal("index.html", DEPTH), text("Challenges")), text(" / "), untrustedPlain(title(c))])),
  ];
  let eyebrow = state === "open" ? pill("pill open", text("Open")) : state === "pending" ? pill("pill", text("Opening")) : pill("pill", text("Closed"));
  const params = set(get(c, "display", "params"));
  if (params !== null) eyebrow = concat([eyebrow, text(" "), el("span", [["class", "params"]], untrustedPlain(params))]);
  copy.push(el("p", [["class", "eyebrow"]], eyebrow));
  const headline = set(get(c, "display", "headline")) ?? set(get(c, "context", "one_line")) ?? title(c);
  copy.push(el("h1", [], untrustedPlain(headline)));
  const plain = arr(get(c, "display", "plain"))
    .map(set)
    .filter((s): s is string => s !== null);
  if (plain.length === 0) {
    const s = set(get(c, "summary"));
    if (s !== null) copy.push(el("p", [], untrustedPlain(s)));
  }
  for (const p of plain) copy.push(el("p", [], untrustedPlain(p)));
  const [target, label] = state === "closed" ? ["records", "See the records"] : ["enter", "Enter this challenge →"];
  const buttons = concat([
    aAttrs(Href.fragment(target), [["class", "button"]], text(label)),
    aAttrs(Href.internal("how/index.html", DEPTH), [["class", "button outline"]], text("How it works")),
  ]);
  copy.push(el("p", [["class", "buttons"]], buttons));
  const parts: Html[] = [el("div", [], concat(copy))];
  const b = board(c);
  if (b !== null) parts.push(b);
  const p = progress(c, generatedAt);
  if (p !== null) parts.push(p);
  return el("section", [["id", "hero"], ["class", "hero"]], concat(parts));
}

/** One stat of `#stands`: its name, its value and a line under it. */
function stat(valueClass: string, key: string, value: Html, sub: Html): Html {
  return el(
    "div",
    [["class", "stat"]],
    concat([el("dt", [], text(key)), el("dd", [["class", valueClass]], value), el("dd", [["class", "s"]], sub)]),
  );
}

/** The sentence that opens `#stands`. */
function standsLead(c: Json): Html {
  const state = strOf(get(c, "state"));
  const base = finite(get(c, "baseline", "value"));
  const rec = hasRecord(c) ? finite(get(c, "record", "value")) : null;
  if (state === "pending" || base === null) {
    return text(state === "closed" ? "Closed without a result." : "The bar is set by the first run on main.");
  }
  const closed = state === "closed";
  const lead: Html[] = [text(closed ? "Closed. " : "")];
  const cost = adaCost(c);
  if (rec !== null && cost !== null) {
    const [now, was] = cost;
    lead.push(text("One "), per(c), text(` now costs ${ada(now)}, down from ${ada(was)}. That's ${times(was / now)} cheaper than where we started.`));
  } else if (rec !== null) {
    const word = closed ? "The final record is" : "The record is";
    lead.push(text(`${word} ${vt(c, rec)}, ${num.gainText(c, rec, base)} on the starting program's ${vt(c, base)}.`));
  } else if (closed) {
    lead.push(text(`No record was set; the baseline was ${vt(c, base)}.`));
  } else {
    lead.push(text(`${NO_ONE_YET}.`));
    if (cost !== null) lead.push(text(" One "), per(c), text(` costs ${ada(cost[1])}.`));
  }
  return concat(lead);
}

/** A person: their GitHub avatar (when the login passes `Href.user`'s rule) and their login,
 * crowned (`♛`) when they hold the record. */
export function person(login: string, crowned: boolean): Html {
  const parts: Html[] = [];
  const src = Href.avatar(login, 64);
  if (src !== null) parts.push(avatar(src, "av", 24));
  if (crowned) parts.push(text("♛ "));
  parts.push(untrusted(login));
  return concat(parts);
}

/** The board beside the hero's words (`#stands`). null never: Rust returns Some in every case. */
function board(c: Json): Html | null {
  const state = strOf(get(c, "state"));
  const base = finite(get(c, "baseline", "value"));
  const attrs: [string, string][] = [["id", "stands"], ["class", "board"]];
  if (state === "pending" || base === null) {
    return el("div", attrs, el("p", [["class", "lead"]], standsLead(c)));
  }
  const rec = hasRecord(c) ? finite(get(c, "record", "value")) : null;
  const cost = adaCost(c);
  let big: string;
  let unit: Html;
  let cheaper: string | null = null;
  let sub: Html;
  if (rec !== null && cost !== null) {
    const [now, was] = cost;
    big = ada(now);
    unit = concat([text("per "), per(c)]);
    cheaper = `${times(was / now)} cheaper`;
    sub = text(`was ${ada(was)}`);
  } else if (cost !== null) {
    big = ada(cost[1]);
    unit = concat([text("per "), per(c)]);
    sub = standsLead(c);
  } else {
    big = vt(c, rec ?? base);
    unit = concat([untrustedPlain(metricLabel(c)), text(`, ${betterWords(c)}`)]);
    sub = standsLead(c);
  }
  const unitClass = cost !== null ? "big-u" : "big-u big-label";
  let fig = el("span", [["class", "big-n"]], text(big));
  if (!isEmpty(unit)) fig = concat([fig, text(" "), el("span", [["class", unitClass]], unit)]);
  const body: Html[] = [el("p", [["class", "big"]], fig)];
  if (cheaper !== null) body.push(el("p", [["class", "big-x"]], text(cheaper)));
  body.push(el("p", [["class", "big-sub"]], sub));
  const stats: Html[] = [];
  const login = holder(c);
  let who: Html;
  let since: Html;
  if (login !== null) {
    who = person(login, true);
    since = concat([text("since "), timeHtml(strOf(get(c, "record", "at")))]);
  } else if (hasRecord(c)) {
    who = text("–");
    since = timeHtml(strOf(get(c, "record", "at")));
  } else {
    who = text("No one yet");
    since = text("the starting program holds");
  }
  stats.push(stat("v-holder", "Record holder", who, since));
  if (state !== "closed") {
    const t = num.targetText(c);
    if (t !== null) stats.push(stat("v-take", "To take the crown", text(num.minus(t)), text(num.minStep(c))));
  }
  body.push(el("dl", [["class", "stats"]], concat(stats)));
  if (state !== "closed") {
    const note = num.pairedBarNote(c);
    if (note !== null) body.push(el("p", [["class", "note"]], text(note)));
  }
  const right = `${count(people(c), "person", "people")} · ${count(records(c).length, "record", "records")}`;
  body.push(el("p", [["class", "board-count"]], text(right)));
  return el("div", attrs, concat(body));
}

/** `#progress`: the chart at both sizes and the same facts as a sentence. null without a baseline. */
function progress(c: Json, generatedAt: string): Html | null {
  const wide = recordChart(c, generatedAt, "wide");
  if (wide === null) return null;
  const narrow = recordChart(c, generatedAt, "narrow");
  if (narrow === null) return null;
  const note = summary(c);
  if (note === null) return null;
  const body = concat([el("h2", [["class", "vh"]], text("Progress")), wide, narrow, el("p", [["class", "chart-note"]], text(note))]);
  return el("div", [["id", "progress"], ["class", "hero-chart"]], body);
}

/** Rust's `str::lines`: split on `\n`, a trailing `\r` dropped, no empty last line. */
function rustLines(s: string): string[] {
  if (s === "") return [];
  const ls = s.split("\n");
  if (ls[ls.length - 1] === "") ls.pop();
  return ls.map((l) => (l.endsWith("\r") ? l.slice(0, -1) : l));
}

/** `#about`, "About <name>": the diagram in a terminal window over a faceted mesh, and the
 * `[[links]]` as "Learn more". null with neither. */
function aboutSection(c: Json): Html | null {
  let artBox = EMPTY;
  const diagram = get(c, "display", "diagram");
  if (typeof diagram === "string") {
    const lines = rustLines(diagram.replace(/^\n+|\n+$/g, "")).map((l): [string, string] => ["", stripInvisible(l)]);
    const name = stripInvisible(set(get(c, "display", "diagram_title")) ?? "diagram.txt");
    const sd = seed(`challenge ${strOf(get(c, "slug"))}`);
    const parts: Html[] = [mesh(500, 360, 9, 6, sd, "fill", "diagmesh"), term(name, lines, false)];
    const cap = set(get(c, "display", "diagram_caption"));
    if (cap !== null) parts.push(el("p", [["class", "diagcap"]], untrustedPlain(cap)));
    artBox = el("div", [["class", "art diagram"]], concat(parts));
  }
  const links: Html[] = [];
  for (const l of arr(get(c, "display", "links"))) {
    const href = Href.external(strOf(get(l, "url")));
    if (href === null) continue;
    const label = set(get(l, "label"));
    if (label === null) continue;
    let li = a(href, untrustedPlain(label));
    const n = set(get(l, "note"));
    if (n !== null) li = concat([li, el("span", [["class", "mini"]], untrustedPlain(n))]);
    links.push(el("li", [], li));
  }
  if (isEmpty(artBox) && links.length === 0) return null;
  const body: Html[] = [];
  if (links.length > 0) {
    body.push(el("div", [], concat([el("h3", [], text("Learn more")), el("ul", [["class", "links"]], concat(links))])));
  }
  body.push(artBox);
  const h2 = concat([text("About "), untrustedPlain(displayName(c))]);
  const sec = concat([el("div", [["class", "head"]], el("h2", [], h2)), el("div", [["class", "about"]], concat(body))]);
  return el("section", [["id", "about"]], sec);
}

/** A share of a transaction's limit in words: `38%`, `under 1%`. */
function share(v: number, limit: number): string {
  const p = (v / limit) * 100;
  return p > 0 && p < 0.5 ? "under 1%" : `${rustFixed(p, 0)}%`;
}

/** A width in the budget bar's 1000-unit viewBox. */
function barWidth(v: number, limit: number): string {
  return rustFixed(Math.min(Math.max((v / limit) * 1000, 0), 1000), 1);
}

/** `#budget`, "Room left in a transaction". null without a `[[budget]]` entry that has a limit
 * and a value now. */
function budgetSection(c: Json): Html | null {
  const rows: Html[] = [];
  for (const r of arr(get(c, "budget"))) {
    const label = set(get(r, "label")) ?? set(get(r, "key"));
    if (label === null) continue;
    const limit = finite(get(r, "limit"));
    if (limit === null || !(limit > 0)) continue;
    const now = finite(get(r, "now"));
    if (now === null) continue;
    const started = finite(get(r, "started"));
    let pct = text(share(now, limit));
    if (started !== null && share(started, limit) !== share(now, limit)) {
      pct = concat([pct, text(" "), el("span", [["class", "was"]], text(`(was ${share(started, limit)})`))]);
    }
    const rect = (cls: string, y: string, h: string, w: string): Html =>
      el("rect", [["class", cls], ["x", "0"], ["y", y], ["width", w], ["height", h]], EMPTY);
    const bars = concat([
      rect("b-lim", "0", "12", "1000.0"),
      rect("b-was", "0", "12", started === null ? "0.0" : barWidth(started, limit)),
      rect("b-now", "3", "6", barWidth(now, limit)),
    ]);
    const svg = el(
      "svg",
      [["class", "budget-bar"], ["aria-hidden", "true"], ["focusable", "false"], ["viewBox", "0 0 1000 12"], ["preserveAspectRatio", "none"]],
      bars,
    );
    const li = concat([el("b", [], untrustedPlain(label)), svg, el("span", [["class", "b-pct"]], pct)]);
    rows.push(el("li", [], li));
  }
  if (rows.length === 0) return null;
  const lead = concat([text("How much of a transaction's fixed allowance one "), per(c), text(" takes. The less it takes, the more is left for everything else.")]);
  const body = concat([el("p", [["class", "note"]], lead), el("ul", [["class", "budget"]], concat(rows))]);
  const key = (cls: string, word: string): Html => el("li", [], concat([el("span", [["class", cls]], EMPTY), text(word)]));
  const legend = el(
    "ul",
    [["class", "legend"], ["aria-hidden", "true"]],
    concat([key("key key-now", "Now"), key("key key-was", "Start"), key("key key-lim", "Limit")]),
  );
  return hubSection("budget", "Room left in a transaction", legend, body);
}

const RECORD_COLS = ["Who", "What they changed", "Result", "When", "Links"];

/** One record's row: who (♛ on the holder) and with which model, what they changed, the score
 * and its cost per check, when, and links to its pull request and its patch. */
function recordRow(c: Json, r: Json, crowned: boolean, repo: Repo | null): Html {
  const by = set(get(r, "by"));
  let who: Html = by === null ? text("–") : crowned ? el("span", [["class", "crown who"]], person(by, true)) : el("b", [["class", "who"]], person(by, false));
  const model = set(get(r, "model"));
  if (model !== null) who = concat([who, mini(concat([text("with "), untrusted(model)]))]);
  const sum = set(get(r, "summary"));
  const what = sum === null ? text("–") : untrusted(sum);
  const v = finite(get(r, "value"));
  const scoreText = num.minus(num.valueByBar(c, v));
  const cost = adaCost(c);
  let score: Html;
  if (cost !== null && v !== null && v > 0) {
    score = concat([
      el("b", [["class", "now"]], text(`${ada(cost[1] / v)} per check`)),
      mini(text(`${times(v)} cheaper · score ${scoreText}`)),
    ]);
  } else {
    score = text(scoreText);
  }
  if (isEmpty(score)) score = text("–");
  const links: Html[] = [];
  const diff = get(r, "diff");
  const pp = typeof diff === "string" ? pagePath(strOf(get(c, "slug")), diff) : null;
  const pageHref = pp === null ? null : Href.internal(pp, DEPTH);
  if (pageHref !== null) links.push(a(pageHref, text("See the changes")));
  const pr = asU64(get(r, "pr"));
  if (repo !== null && pr !== null) links.push(a(Href.pr(repo, pr), text(`PR #${pr}`)));
  if (pageHref === null && typeof diff === "string") {
    const h = Href.internal(diff, DEPTH);
    if (h !== null) links.push(a(h, text("Patch")));
  }
  // One span: a phone's stacked cell is a grid, which would put the " · " on a line of its own.
  const linksCell = links.length === 0 ? text("–") : el("span", [], concat(links.map((l, i) => (i === 0 ? l : concat([text(" · "), l])))));
  const cells = concat([
    stackRowHead(el("div", [], who)),
    stackCell("What they changed", "", what),
    stackCell("Result", "num", el("div", [], score)),
    stackCell("When", "", timeHtml(strOf(get(r, "at")))),
    stackCell("Links", "", linksCell),
  ]);
  return stackRow([], cells);
}

/** A records table of `rows`, captioned `name`. */
function recordsTable(name: string, rows: Html): Html {
  const cols = concat(RECORD_COLS.map((c) => stackCol(text(c))));
  return stackTable("records", caption(text(name), false), cols, rows);
}

/** `#records`: every record, newest first, the first five shown and the rest in a `<details>`;
 * then the open pull requests (`enhance.js` lists them from the deploy's `state.json`). */
function recordsSection(c: Json, cfg: SiteConfig): Html {
  const repo = publicRepo(cfg);
  const recs = records(c);
  const crowned = hasRecord(c) ? recordEntry(c) : null;
  let body: Html;
  if (recs.length === 0) {
    let words: string;
    switch (strOf(get(c, "state"))) {
      case "pending":
        words = "No records yet: the bar is set by the first run on main.";
        break;
      case "closed":
        words = "No record was set.";
        break;
      default: {
        const p = num.stepPct(asU64(get(c, "min_improvement_bips")) ?? 0);
        words =
          p !== null
            ? `The starting program still holds. The first valid entry that beats it by ${p} takes the crown.`
            : "The starting program still holds. The first valid entry that beats it takes the crown.";
      }
    }
    body = el("p", [["class", "empty"]], text(words));
  } else {
    const row = (r: Json): Html => recordRow(c, r, crowned !== null && crowned === r, repo === null ? null : repo[0]);
    const shown = recs.slice(0, RECORDS_SHOWN);
    const more = recs.slice(RECORDS_SHOWN);
    body = recordsTable("Records, newest first", concat(shown.map(row)));
    if (more.length > 0) {
      const d = concat([el("summary", [], text(`Show all ${recs.length} records`)), recordsTable("Earlier records", concat(more.map(row)))]);
      body = concat([body, el("details", [["class", "more"]], d)]);
    }
  }
  // A static link, and enhance.js's list from state.json. Mounted only for a public repository;
  // the repository a listed pull request must belong to is the one this page's own links use.
  let pulls = EMPTY;
  if (repo !== null) {
    const h = Href.github(`https://github.com/${repo[1]}/pulls`);
    if (h !== null) pulls = el("p", [], a(h, text("Open pull requests on GitHub")));
  }
  const slug = strOf(get(c, "slug"));
  const boxAttrs: [string, string][] = [["id", "open-prs"]];
  if (cfg.publicRepo && isSlug(slug)) {
    boxAttrs.push(["data-slug", slug]);
    if (repo !== null) boxAttrs.push(["data-repo", repo[1]]);
  }
  body = concat([body, el("div", boxAttrs, pulls)]);
  return hubSection("records", "Records", null, body);
}

/** Text with `code` spans between backticks, as `limitRows` writes them. */
export function codeText(s: string): Html {
  return concat(s.split("`").map((part, i) => (i % 2 === 1 ? el("code", [], text(part)) : text(part))));
}

/** The repository, when the site may link to it. */
export function publicRepo(cfg: SiteConfig): [Repo, string] | null {
  if (cfg.repo === null || !cfg.publicRepo) return null;
  const r = Repo.parse(cfg.repo);
  return r === null ? null : [r, cfg.repo];
}

/** `<button class="copy" data-copy="…" hidden>`: the page script shows it and copies `target`. */
export function copyButton(target: string, label: string): Html {
  return el("button", [["type", "button"], ["class", "copy"], ["data-copy", target], ["hidden", ""]], text(label));
}

/** `#limits`: what a submission must stay within, as a `<dl>`. */
function limitsHtml(c: Json): Html | null {
  const rows = limitRows(c);
  if (rows.length === 0) return null;
  const dl = concat(rows.map(([term_, value]) => dlRow(term_, codeText(value))));
  return concat([el("h3", [["id", "limits"]], text("Limits")), el("dl", [["class", "limits"]], dl)]);
}

const PENDING_NOTE = "No baseline has been scored yet: the bar is set by the first run on main.";

/** `#enter` of an open or pending patch-mode challenge: the generated prompt with its copy button,
 * the "By hand" commands in a `<details>`, the rules briefly, and where to read more. */
function patchEnter(c: Json, cfg: SiteConfig, agentPrompt: string, lines: string[]): Html {
  const slug = strOf(get(c, "slug"));
  const body: Html[] = [
    el(
      "p",
      [["class", "enter-lead"]],
      text("Copy this into Claude Code, Codex or any coding agent. It sets everything up and checks each attempt with the real judge before anything is sent."),
    ),
  ];
  if (get(c, "state") === "pending") body.push(el("p", [["class", "enter-note"]], text(PENDING_NOTE)));
  // The generated prompt says so already; an `agent_prompt` of the maintainer's may not.
  if (!cfg.publicRepo && !agentPrompt.includes(prompt.PRIVATE_REPO)) {
    body.push(el("p", [["class", "enter-note"]], text(prompt.PRIVATE_REPO)));
  }
  const id = `prompt-${slug}`;
  body.push(el("pre", [["class", "code"], ["id", id], ["tabindex", "0"]], text(agentPrompt)), copyButton(id, "Copy prompt"));

  const lead = `You'll need git, the GitHub CLI (signed in) and Rust. ${prompt.whereToRun(cfg, "page")}`;
  const hid = `byhand-${slug}`;
  const hand = concat([
    el("summary", [], text("By hand")),
    el("p", [], codeText(lead)),
    el("pre", [["class", "code"], ["id", hid], ["tabindex", "0"]], text(lines.join("\n"))),
    copyButton(hid, "Copy commands"),
    el(
      "p",
      [],
      codeText(
        `Edit the files in \`work/${slug}/\` and check each change with \`cb score ${slug}\`. \`cb submit\` scores your work again, commits the patch and opens the pull request; it also takes \`--model "…"\` and \`--harness "…"\`, the AI model and the tool you used, which are published as written: use the names their makers use in public, such as \`Claude Opus 5.5\` and \`Claude Code\`. ${prompt.nextAttempt(slug)}`,
      ),
    ),
  ]);
  body.push(el("details", [["class", "byhand"]], hand));

  const rules = arr(get(c, "display", "rules")).filter((r): r is string => set(r) !== null);
  if (rules.length > 0) {
    body.push(el("h3", [], text("The rules, briefly")), el("ul", [["class", "rules"]], concat(rules.map((r) => el("li", [], untrustedPlain(r))))));
  } else {
    // No `rules` in context.toml: the limits a submission must stay within.
    const l = limitsHtml(c);
    if (l !== null) body.push(l);
  }
  let links = a(Href.internal("how/index.html", DEPTH), text("How it works"));
  const path = `challenges/${slug}/RULES.md`;
  // Linked only when `cb feed` found the file (`rules_file`).
  const repo = get(c, "rules_file") === true ? publicRepo(cfg) : null;
  const h = repo === null ? null : Href.blob(repo[0], path);
  if (h !== null) links = concat([links, text(" · "), a(h, text("The full rules (RULES.md)"))]);
  body.push(el("p", [["class", "enter-links"]], links));
  return concat(body);
}

/** `#enter`. A closed challenge says so and nothing else; an open or pending one has `patchEnter`. */
function enterSection(c: Json, cfg: SiteConfig): Html {
  if (get(c, "state") === "closed") {
    return section("enter", "Enter", el("p", [["class", "enter-lead"]], text("This challenge is closed to new submissions.")));
  }
  const p = prompt.generated(c, cfg);
  const lines = prompt.byHand(c, cfg);
  if (p === null || lines === null) throw new Error(`web: ${strOf(get(c, "slug"))}: a challenge that is not patch mode is not supported by web/ (cb renders it)`);
  return section("enter", "Enter", patchEnter(c, cfg, p, lines));
}

/** The `<main>` of a challenge's page, in order: `#hero` (holding `#stands` and `#progress`),
 * `#records`, `#budget`, `#enter` and `#about`. */
export function challengePage(c: Json, _data: Json, cfg: SiteConfig, generatedAt: string, _baseUrl: string): Html {
  const main = [hero(c, generatedAt), recordsSection(c, cfg)];
  const b = budgetSection(c);
  if (b !== null) main.push(b);
  main.push(enterSection(c, cfg));
  const ab = aboutSection(c);
  if (ab !== null) main.push(ab);
  return concat(main);
}

/** pages.rs `title_of`: the challenge's title when not blank, else its slug. */
function titleOf(c: Json): string {
  const t = get(c, "title");
  return typeof t === "string" && set(t) !== null ? t : strOf(get(c, "slug"));
}

/** `<slug>/index.html` for each listed challenge with a `page`. Only the pages `pageSlugs` names
 * (a valid, unreserved slug whose `page` is `<slug>/index.html`): the build deletes and rewrites
 * exactly those, and a `page` anywhere else would write outside what it owns. */
export function challengePages(data: Json, cfg: SiteConfig, base: string): Page[] {
  const out: Page[] = [];
  const generatedAt = strOf(get(data, "generated_at"));
  const slugs = pageSlugs(data);
  for (const c of arr(get(data, "challenges"))) {
    const slug = strOf(get(c, "slug"));
    if (!slugs.includes(slug)) continue;
    const path = `${slug}/index.html`;
    const alternates: ["json" | "markdown", Href][] = [];
    const feed = get(c, "feed");
    const fh = typeof feed === "string" ? Href.internal(feed, 1) : null;
    if (fh !== null) alternates.push(["json", fh]);
    const agent = get(c, "agent");
    const ah = typeof agent === "string" ? Href.internal(agent, 1) : null;
    if (ah !== null) alternates.push(["markdown", ah]);
    const main = challengePage(c, data, cfg, generatedAt, base);
    const body = page(
      {
        cfg,
        menu: menuItems(data, cfg, 1),
        depth: 1,
        title: titleOf(c),
        description: set(get(c, "summary")),
        scripts: [],
        alternates,
        home: false,
        generatedAt,
      },
      main,
    );
    out.push({ path, body });
  }
  return out;
}
