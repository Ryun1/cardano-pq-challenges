// A submission's page (cb 0.6.3 pages/submission.rs and pages.rs `submission_doc`): `pagePath` is
// shared with the challenge page; the rest renders `<slug>/s/<key>.html`. Every byte of the patch
// is the submitter's and reaches the page only through `untrustedPlain`.
import { person, metricLabel, publicRepo } from "./challenge.ts";
import type { SiteConfig } from "./config.ts";
import { ada, adaCost, displayName } from "./data.ts";
import { a, concat, el, Href, text, untrusted, untrustedPlain, type Html } from "./html.ts";
import { holder, timeHtml, times } from "./hub.ts";
import { arr, asU64, finite, get, set, strOf, type Json } from "./json.ts";
import { menuItems, page } from "./layout.ts";
import * as num from "./num.ts";
import { pageSlugs } from "./slugs.ts";
import type { Page, Patches } from "./site.ts";
import { charCount, rustTrim, rustTrimEnd } from "./text.ts";

/** The page a diff path gets: `diffs/<slug>/<key>.patch` -> `<slug>/s/<key>.html`. null for any
 * other shape, or when the page path would not be an `Href.internal` path. */
export function pagePath(slug: string, diff: string): string | null {
  const pre = `diffs/${slug}/`;
  if (!diff.startsWith(pre) || !diff.endsWith(".patch") || diff.length < pre.length + 6) return null;
  const key = diff.slice(pre.length, diff.length - 6);
  if (key === "" || key.includes("/")) return null;
  const p = `${slug}/s/${key}.html`;
  return Href.internal(p, 0) !== null ? p : null;
}

// ---- Task 10: the submission page (cb 0.6.3 pages/submission.rs and pages.rs `submission_doc`) ----

/** The page sits two directories down: `<slug>/s/<key>.html`. */
export const DEPTH = 2;

/** A file with more lines than this starts folded. */
const FOLD_LINES = 400;

/** A line longer than this (in characters) marks a file as compiled output, not source. */
const LONG_LINE = 2000;

/** The trailer lines `cb submit` writes at the top of a patch, shown on the page from the
 * results instead. */
const TRAILERS = ["Challenge:", "Builds-on:", "Model:", "Harness:", "Summary:"];

type PatchFile = { name: string; lines: string[] };

/** Rust `str::lines`: split on `\n`, strip a `\r` that precedes the `\n`, no final empty line. */
export function rustLines(s: string): string[] {
  const out: string[] = [];
  let i = 0;
  while (i < s.length) {
    const j = s.indexOf("\n", i);
    if (j < 0) {
      out.push(s.slice(i));
      break;
    }
    let line = s.slice(i, j);
    if (line.endsWith("\r")) line = line.slice(0, -1);
    out.push(line);
    i = j + 1;
  }
  return out;
}

function isCompiled(f: PatchFile): boolean {
  return f.name.endsWith(".hex") || f.lines.some((l) => charCount(l) > LONG_LINE);
}

/** The patch split into its description (the lines before the first `diff --git`, the leading
 * trailers dropped) and its files. */
export function split(patch: string): [string, PatchFile[]] {
  const desc: string[] = [];
  const files: PatchFile[] = [];
  let inTrailers = true;
  for (const line of rustLines(patch)) {
    if (line.startsWith("diff --git ")) {
      const rest = line.slice("diff --git ".length);
      const k = rest.lastIndexOf(" b/");
      const name = rustTrimEnd(k >= 0 ? rest.slice(k + 3) : rest);
      files.push({ name, lines: [] });
      continue;
    }
    const f = files[files.length - 1];
    if (f !== undefined) {
      f.lines.push(line);
      continue;
    }
    if (inTrailers && TRAILERS.some((t) => line.startsWith(t))) continue;
    if (inTrailers && rustTrim(line) === "" && desc.length === 0) continue;
    inTrailers = false;
    desc.push(line);
  }
  return [rustTrim(desc.join("\n")), files];
}

/** A line's class: added, removed, a hunk header or a file header. */
export function lineClass(line: string): string {
  if (line.startsWith("+++ ") || line.startsWith("--- ")) return "dl dl-meta";
  if (line.startsWith("@")) return "dl dl-hunk";
  if (line.startsWith("+")) return "dl dl-add";
  if (line.startsWith("-")) return "dl dl-del";
  if (line.startsWith(" ") || line === "") return "dl";
  return "dl dl-meta";
}

export function fileHtml(i: number, f: PatchFile): Html {
  const count = (p: string): number => f.lines.filter((l) => l.startsWith(p) && !l.startsWith(`${p}${p}${p} `)).length;
  const adds = count("+");
  const dels = count("-");
  const compiled = isCompiled(f);
  const summary = [el("span", [["class", "diff-name"]], untrustedPlain(f.name)), el("span", [["class", "diff-stat"]], text(`+${adds} −${dels}`))];
  if (compiled) summary.push(el("span", [["class", "diff-stat"]], text("compiled output, folded")));
  // A space keeps an empty line one line tall.
  const body = concat(f.lines.map((l) => el("div", [["class", lineClass(l)]], untrustedPlain(l === "" ? " " : l))));
  const d = concat([el("summary", [], concat(summary)), el("div", [["class", "diff-body"]], body)]);
  const attrs: [string, string][] = [["class", "diff-file"], ["id", `f${i}`]];
  if (!compiled && f.lines.length <= FOLD_LINES) attrs.push(["open", ""]);
  return el("details", attrs, d);
}

/** The `<main>` of a submission's page: `att` is its newest attempt with this diff, `patch` the
 * diff's text. */
export function submissionPage(c: Json, att: Json, patch: string, cfg: SiteConfig): Html {
  const slug = strOf(get(c, "slug"));
  const name = displayName(c);
  const commit = set(get(att, "commit"));
  const id = set(get(att, "submission")) ?? (commit !== null ? [...commit].slice(0, 7).join("") : "submission");
  const crumb = concat([
    a(Href.internal("index.html", DEPTH), text("Challenges")),
    text(" / "),
    a(Href.internal(`${slug}/index.html`, DEPTH), untrustedPlain(name)),
    text(" / "),
    untrusted(id),
  ]);
  const main: Html[] = [el("p", [["class", "crumb"]], crumb)];

  const [sym, word] = num.outcome(strOf(get(att, "stage")), strOf(get(att, "status")));
  const eyebrow = concat([el("span", [["class", "pill"]], text(`${sym} ${word}`)), text(" "), timeHtml(strOf(get(att, "at")))]);
  main.push(el("p", [["class", "eyebrow"]], eyebrow));
  main.push(el("h1", [["class", "sub-title"]], untrusted(set(get(att, "summary")) ?? id)));

  // Who, with what
  const who: Html[] = [];
  const login = set(get(att, "by"));
  if (login !== null) {
    const recSub = get(c, "record", "submission");
    const crowned = holder(c) === login && (typeof recSub === "string" ? recSub : null) === set(get(att, "submission"));
    const p = person(login, crowned);
    const user = Href.user(login);
    who.push(user !== null ? a(user, p) : p);
  }
  const tools: Html[] = [];
  const m = set(get(att, "model"));
  if (m !== null) tools.push(untrusted(m));
  const h = set(get(att, "harness"));
  if (h !== null) tools.push(untrusted(h));
  if (tools.length > 0) {
    const w: Html[] = [text(" with ")];
    tools.forEach((t, i) => {
      if (i > 0) w.push(text(" in "));
      w.push(t);
    });
    who.push(concat(w));
  }
  main.push(el("p", [["class", "sub-who"]], concat(who)));

  // The result
  const stats: Html[] = [];
  const stat = (k: string, v: Html, s: Html): Html =>
    el("div", [["class", "stat"]], concat([el("dt", [], text(k)), el("dd", [["class", "v"]], v), el("dd", [["class", "s"]], s)]));
  const v = finite(get(att, "value"));
  const cost = adaCost(c);
  if (cost !== null && v !== null && v > 0) {
    const was = cost[1];
    stats.push(stat("Cheaper", text(times(v)), text("than the starting program")));
    stats.push(stat("Cost per check", text(ada(was / v)), text(`started at ${ada(was)}`)));
  }
  if (v !== null) stats.push(stat("Score", text(num.minus(num.valueText(c, v))), untrustedPlain(metricLabel(c))));
  if (stats.length > 0) main.push(el("dl", [["class", "stats"]], concat(stats)));

  // Links
  const links: Html[] = [];
  const repo = publicRepo(cfg);
  const pr = asU64(get(att, "pr"));
  if (repo !== null && pr !== null) links.push(a(Href.pr(repo[0], pr), text(`Pull request #${pr}`)));
  const diff = get(att, "diff");
  const dh = typeof diff === "string" ? Href.internal(diff, DEPTH) : null;
  if (dh !== null) links.push(a(dh, text("Raw patch")));
  if (links.length > 0) main.push(el("p", [], concat(links.map((l, i) => (i === 0 ? l : concat([text(" · "), l]))))));

  // The patch
  const [desc, files] = split(patch);
  // Source first, in the patch's order; compiled output after it.
  const ordered = [...files.filter((f) => !isCompiled(f)), ...files.filter(isCompiled)];
  const sec: Html[] = [el("h2", [], text("What they changed"))];
  if (desc !== "") {
    // One element per line: the escaper turns a newline into a space.
    const lines = concat(rustLines(desc).map((l) => el("div", [], untrustedPlain(l === "" ? " " : l))));
    sec.push(el("div", [["class", "patch-msg"]], lines));
  }
  if (ordered.length === 0) {
    sec.push(el("p", [["class", "empty"]], text("The patch changes no file.")));
  } else {
    const list = concat(
      ordered.map((f, i) =>
        el("li", [], concat([a(Href.fragmentId(`f${i}`), untrustedPlain(f.name)), text(" "), el("span", [["class", "diff-stat"]], text(`${f.lines.length} lines`))])),
      ),
    );
    sec.push(el("ul", [["class", "diff-files"]], list));
    sec.push(el("div", [["class", "patch"]], concat(ordered.map((f, i) => fileHtml(i, f)))));
  }
  main.push(el("section", [["id", "patch"]], concat(sec)));
  return concat(main);
}

/** `<slug>/s/<key>.html` for the newest promoted attempt of each diff that has a patch. */
export function submissionPages(data: Json, cfg: SiteConfig, _base: string, patches: Patches): Page[] {
  const out: Page[] = [];
  const generatedAt = strOf(get(data, "generated_at"));
  const slugs = pageSlugs(data);
  for (const c of arr(get(data, "challenges"))) {
    const slug = strOf(get(c, "slug"));
    if (!slugs.includes(slug)) continue;
    const done: string[] = [];
    for (const att of arr(get(c, "attempts")).filter((x) => get(x, "status") === "promoted")) {
      const diff = get(att, "diff");
      if (typeof diff !== "string" || done.includes(diff)) continue;
      done.push(diff);
      const path = pagePath(slug, diff);
      const patch = patches.find(([p]) => p === diff);
      if (path === null || patch === undefined) continue;
      const id = set(get(att, "submission")) ?? "submission";
      const body = page(
        {
          cfg,
          menu: menuItems(data, cfg, DEPTH),
          depth: DEPTH,
          title: `${id} · ${displayName(c)}`,
          description: null,
          scripts: [],
          alternates: [],
          home: false,
          generatedAt,
        },
        submissionPage(c, att, patch[1], cfg),
      );
      out.push({ path, body });
    }
  }
  return out;
}
