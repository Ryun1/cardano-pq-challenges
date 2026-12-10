// A port of cb-v0.6.3:crates/cb/src/pages/layout.rs's test-only helpers `check_links` and
// `structure_problems` (with `scan_page`, `resolve`, `tokens` and GLYPHS), run on every page the
// golden test builds. Both return [] when there is nothing to report.
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import { baseUrl, isExternal, isLink } from "../src/config-rules.ts";
import { AVATARS, Href } from "../src/html.ts";
import { rustTrim, splitWhitespace } from "../src/text.ts";

const isAlnumDash = (c: string | undefined): boolean => c !== undefined && /^[A-Za-z0-9-]$/.test(c);
const isAlpha = (c: string | undefined): boolean => c !== undefined && /^[A-Za-z]$/.test(c);
const isWs = (c: string | undefined): boolean => c !== undefined && /^[ \t\n\f\r]$/.test(c);
const lower = (s: string): string => s.replace(/[A-Z]/g, (c) => c.toLowerCase());

/** How many [A-Za-z0-9-] characters of `t` start at `from`. */
function nameLen(t: string, from: number): number {
  let n = 0;
  while (isAlnumDash(t[from + n])) n++;
  return n;
}
function skipWs(t: string, from: number): number {
  let j = from;
  while (isWs(t[j])) j++;
  return j;
}

type Scanned = { ids: string[]; urls: [string, string][]; h1: number; problems: string[] };

/** A scanner for cb's own output: tags, double-quoted attribute values, comments, the doctype, and
 * `<script>`/`<style>` raw text. Anything else is a problem; scanning stops at the first. */
export function scanPage(t: string): Scanned {
  const s: Scanned = { ids: [], urls: [], h1: 0, problems: [] };
  let i = 0;
  for (;;) {
    const off = t.indexOf("<", i);
    if (off < 0) break;
    i = off;
    if (t.startsWith("<!--", i)) {
      const e = t.indexOf("-->", i + 4);
      if (e < 0) {
        s.problems.push("an unclosed comment");
        return s;
      }
      i = e + 3;
      continue;
    }
    if (t.startsWith("<!", i) || t.startsWith("</", i)) {
      const e = t.indexOf(">", i);
      if (e < 0) {
        s.problems.push(`ends inside a tag at ${i}`);
        return s;
      }
      i = e + 1;
      continue;
    }
    const n = nameLen(t, i + 1);
    if (n === 0 || !isAlpha(t[i + 1])) {
      s.problems.push(`a \`<\` that starts no tag at ${i}`);
      return s;
    }
    const tag = lower(t.slice(i + 1, i + 1 + n));
    let j = i + 1 + n;
    for (;;) {
      j = skipWs(t, j);
      if (j >= t.length) {
        s.problems.push(`ends inside <${tag}>`);
        return s;
      }
      if (t[j] === ">") {
        j += 1;
        break;
      }
      if (t.startsWith("/>", j)) {
        j += 2;
        break;
      }
      const m = nameLen(t, j);
      if (m === 0) {
        s.problems.push(`an attribute that cannot be parsed in <${tag}>`);
        return s;
      }
      const name = lower(t.slice(j, j + m));
      j += m;
      let value = "";
      if (t.startsWith('="', j)) {
        const e = t.indexOf('"', j + 2);
        if (e < 0) {
          s.problems.push(`ends inside the value of ${name} in <${tag}>`);
          return s;
        }
        value = t.slice(j + 2, e);
        j = e + 1;
      } else if (t[j] === "=") {
        s.problems.push(`${name} in <${tag}>: a value that is not double-quoted`);
        return s;
      }
      if (name === "id") s.ids.push(value);
      else if (name === "href" || name === "src") s.urls.push([name, value]);
    }
    if (tag === "h1") s.h1 += 1;
    if (tag === "script" || tag === "style") {
      const e = lower(t.slice(j)).indexOf(`</${tag}`);
      if (e < 0) {
        s.problems.push(`an unclosed <${tag}>`);
        return s;
      }
      j += e;
    }
    i = j;
  }
  return s;
}

/** `path` (no fragment) from the directory `dir`, `.` and `..` resolved; null if it leaves the root
 * or has an empty segment. */
export function resolveFrom(dir: string[], path: string): string | null {
  const segs = [...dir];
  for (const seg of path.split("/")) {
    if (seg === "") return null;
    if (seg === ".") continue;
    if (seg === "..") {
      if (segs.pop() === undefined) return null;
      continue;
    }
    segs.push(seg);
  }
  return segs.join("/");
}

function kind(p: string): "file" | "dir" | "none" {
  try {
    const s = statSync(p);
    return s.isFile() ? "file" : s.isDirectory() ? "dir" : "none";
  } catch {
    return "none";
  }
}

/** Every `.html` file under `dir`, as paths relative to it, sorted. */
export function walkHtml(dir: string): string[] {
  const out: string[] = [];
  const walk = (rel: string): void => {
    for (const e of readdirSync(join(dir, rel), { withFileTypes: true })) {
      const r = rel === "" ? e.name : `${rel}/${e.name}`;
      if (e.isDirectory()) walk(r);
      else if (e.name.endsWith(".html")) out.push(r);
    }
  };
  walk("");
  return out.sort();
}

const pathOk = (p: string): boolean => p !== "" && /^[A-Za-z0-9._/-]+$/.test(p);

type Json = any; // challenges.json, read as the Rust reads it: a missing key is null

/** Every problem with the links of the site in `out`, served at `base`; empty when there is none.
 * Each `href`/`src` of each `.html` file must be `#id` with that id on the page; `data:,`; an
 * avatar; a `[[links]]` URL challenges.json lists; `https://github.com/` then `[A-Za-z0-9._/-]+`;
 * `<base>/<path>[#id]` naming an existing file; or, except in `404.html`, a relative
 * `<path>[#id]` naming an existing file inside `out`. Also: no `id` twice on a page, exactly one
 * `<h1>`, every page but 404.html reachable from index.html, and every page and agent that
 * challenges.json names exists. */
export function checkLinks(out: string, base: string): string[] {
  const problems: string[] = [];
  const b = baseUrl(base);
  if (!b.ok) return [b.error];
  const root = b.value;
  let data: Json = null;
  try {
    data = JSON.parse(readFileSync(join(out, "challenges.json"), "utf8"));
  } catch {
    data = null;
  }
  const external: string[] = ((data?.challenges ?? []) as Json[]).flatMap((c) =>
    ((c?.display?.links ?? []) as Json[]).flatMap((l) => (typeof l?.url === "string" ? [l.url as string] : [])),
  );
  const pages = new Map<string, Scanned>();
  for (const rel of walkHtml(out)) {
    let t = "";
    try {
      t = readFileSync(join(out, rel), "utf8");
    } catch {
      t = "";
    }
    pages.set(rel, scanPage(t));
  }
  const edges = new Map<string, string[]>();
  for (const [rel, s] of pages) {
    const say = (m: string): void => void problems.push(`${rel}: ${m}`);
    for (const p of s.problems) say(p);
    const seen = new Set<string>();
    for (const id of s.ids) {
      if (seen.has(id)) say(`id ${JSON.stringify(id)} twice`);
      seen.add(id);
    }
    if (s.h1 !== 1) say(`${s.h1} <h1> elements, not one`);
    const segs = rel.split("/");
    const dir = segs.slice(0, -1);
    const is404 = rel === "404.html";
    for (const [attr, url] of s.urls) {
      const bad = (why: string): string => `${attr}=${JSON.stringify(url)}: ${why}`;
      let target: [string, string | null] | null = null;
      if (url === "" || url === "#") {
        say(bad("empty"));
      } else if (url.startsWith("#")) {
        if (!s.ids.includes(url.slice(1))) say(bad("no such id on this page"));
      } else if (url === "data:,") {
        // inline
      } else if (url.startsWith(AVATARS)) {
        const rest = url.slice(AVATARS.length);
        const k = rest.indexOf("?s=");
        const ok = k >= 0 && Href.user(rest.slice(0, k)) !== null && /^[0-9]+$/.test(rest.slice(k + 3));
        if (!ok) say(bad("not an avatar Href::avatar makes"));
      } else if (attr === "href" && external.includes(url)) {
        if (!isExternal(url)) say(bad("not a link config::is_external accepts"));
      } else if (url.startsWith("https://github.com/")) {
        if (!isLink(url)) say(bad("not a link config::is_link accepts"));
      } else {
        const h = url.indexOf("#");
        const path = h < 0 ? url : url.slice(0, h);
        const frag = h < 0 ? null : url.slice(h + 1);
        const prefix = `${root}/`;
        const fromRoot = path.startsWith(prefix) ? path.slice(prefix.length) : null;
        if (fromRoot === null && (is404 || path.includes(":") || path.startsWith("/"))) {
          say(bad(is404 ? "404.html links absolutely under the base URL only" : "not relative, nor under the base URL or https://github.com/"));
        } else {
          let trimmed = path;
          while (trimmed.startsWith(prefix)) trimmed = trimmed.slice(prefix.length);
          if (!pathOk(trimmed)) {
            say(bad("characters outside [A-Za-z0-9._/-]"));
          } else {
            const r = fromRoot !== null ? resolveFrom([], fromRoot) : resolveFrom(dir, path);
            if (r === null) {
              say(bad("leaves the site or has an empty segment"));
            } else {
              const k = kind(join(out, r));
              if (k !== "file") say(bad(k === "dir" ? "a directory, not a file" : "no such file"));
              else target = [r, frag];
            }
          }
        }
      }
      if (target !== null) {
        const [r, frag] = target;
        if (frag !== null && !(pages.get(r)?.ids.includes(frag) ?? false)) say(bad("no such id on the target page"));
        if (pages.has(r)) edges.set(rel, [...(edges.get(rel) ?? []), r]);
      }
    }
  }
  if (pages.has("index.html")) {
    const reached = new Set(["index.html"]);
    const todo = ["index.html"];
    for (let p = todo.pop(); p !== undefined; p = todo.pop()) {
      for (const n of edges.get(p) ?? []) {
        if (!reached.has(n)) {
          reached.add(n);
          todo.push(n);
        }
      }
    }
    for (const p of pages.keys()) if (p !== "404.html" && !reached.has(p)) problems.push(`${p}: not reachable from index.html`);
  } else {
    problems.push("index.html: missing");
  }
  if (data !== null) {
    const named: [string, Json][] = [];
    ((data.challenges ?? []) as Json[]).forEach((c, i) => {
      named.push([`challenges[${i}].page`, c?.page ?? null], [`challenges[${i}].agent`, c?.agent ?? null]);
      for (const k of ["attempts", "patches"]) {
        ((c?.[k] ?? []) as Json[]).forEach((r, j) => named.push([`challenges[${i}].${k}[${j}].page`, r?.page ?? null]));
      }
    });
    ((data.activity ?? []) as Json[]).forEach((r, i) => named.push([`activity[${i}].page`, r?.page ?? null]));
    for (const [k, v] of named) {
      if (v === null) continue;
      if (typeof v === "string" && pathOk(v)) {
        const r = resolveFrom([], v);
        if (r !== null && kind(join(out, r)) === "file") continue;
      }
      problems.push(`challenges.json ${k}: ${JSON.stringify(v)} was not written`);
    }
  }
  return problems;
}

type Tok = { t: "open"; tag: string; attrs: [string, string][] } | { t: "close"; tag: string } | { t: "text"; text: string };

/** cb's output as tags and text. Text is never read as markup (participant text is escaped), so only
 * a real `<` starts a tag. Script and style raw text is skipped; comments and the doctype dropped. */
export function tokens(t: string): Tok[] | string {
  const out: Tok[] = [];
  let i = 0;
  while (i < t.length) {
    const off = t.indexOf("<", i);
    if (off < 0) {
      out.push({ t: "text", text: t.slice(i) });
      break;
    }
    if (off > i) out.push({ t: "text", text: t.slice(i, off) });
    i = off;
    if (t.startsWith("<!--", i)) {
      const e = t.indexOf("-->", i + 4);
      if (e < 0) return "an unclosed comment";
      i = e + 3;
      continue;
    }
    if (t.startsWith("<!", i)) {
      const e = t.indexOf(">", i);
      if (e < 0) return "an unclosed doctype";
      i = e + 1;
      continue;
    }
    if (t.startsWith("</", i)) {
      const n = nameLen(t, i + 2);
      const e = t.indexOf(">", i);
      if (e < 0) return "ends inside an end tag";
      out.push({ t: "close", tag: lower(t.slice(i + 2, i + 2 + n)) });
      i = e + 1;
      continue;
    }
    const n = nameLen(t, i + 1);
    if (n === 0 || !isAlpha(t[i + 1])) return `a \`<\` that starts no tag at ${i}`;
    const tag = lower(t.slice(i + 1, i + 1 + n));
    let j = i + 1 + n;
    const attrs: [string, string][] = [];
    for (;;) {
      j = skipWs(t, j);
      if (j >= t.length) return `ends inside <${tag}>`;
      if (t.startsWith("/>", j)) {
        j += 2;
        break;
      }
      if (t[j] === ">") {
        j += 1;
        break;
      }
      const m = nameLen(t, j);
      if (m === 0) return `an attribute that cannot be parsed in <${tag}>`;
      const name = lower(t.slice(j, j + m));
      j += m;
      let value = "";
      if (t.startsWith('="', j)) {
        const e = t.indexOf('"', j + 2);
        if (e < 0) return `ends inside ${name} in <${tag}>`;
        value = t.slice(j + 2, e);
        j = e + 1;
      }
      attrs.push([name, value]);
    }
    if (tag === "script" || tag === "style") {
      const e = lower(t.slice(j)).indexOf(`</${tag}`);
      if (e < 0) return `an unclosed <${tag}>`;
      j += e;
    }
    out.push({ t: "open", tag, attrs });
    i = j;
  }
  return out;
}

/** The glyphs `num::outcome` and the lineage put before an outcome's word. */
const GLYPHS = ["◆", "▲", "△", "◌", "●", "✕", "!", "?"];
const firstChar = (s: string): string => [...s][0] ?? "";
const get = (attrs: [string, string][], k: string): string | undefined => attrs.find(([n]) => n === k)?.[1];
const q = (s: string): string => JSON.stringify(s);

/** Every way one generated page breaks the structure rules (accessibility, and working with scripts
 * off); empty when there is none. See layout.rs `structure_problems` for the list. */
export function structureProblems(html: string): string[] {
  const toks = tokens(html);
  if (typeof toks === "string") return [toks];
  const p: string[] = [];
  const textOf = (i: number, tag: string): string => {
    let depth = 0;
    let s = "";
    for (const t of toks.slice(i + 1)) {
      if (t.t === "open" && t.tag === tag) depth++;
      else if (t.t === "close" && t.tag === tag) {
        if (depth === 0) break;
        depth--;
      } else if (t.t === "text") s += t.text;
    }
    return s;
  };
  let h1 = 0;
  let level = 0;
  let main = false;
  let skip = false;
  let lang = false;
  let title: string | undefined;
  let siteTitle: string | undefined;
  const labels: string[] = [];
  const controls: [string, string | undefined][] = [];
  const regions: [string | undefined, string | undefined][] = [];
  const ids = new Map<string, string>();
  toks.forEach((t, i) => {
    if (t.t !== "open") return;
    const { tag, attrs } = t;
    const attr = (k: string): string | undefined => get(attrs, k);
    const id = attr("id");
    if (id !== undefined) ids.set(id, textOf(i, tag));
    if (attr("role") === "region") regions.push([attr("aria-label"), attr("aria-labelledby")]);
    const hm = /^h(\d+)$/.exec(tag);
    if (hm !== null && Number(hm[1]) >= 1 && Number(hm[1]) <= 6) {
      const n = Number(hm[1]);
      if (n === 1) h1++;
      if (n > level + 1) p.push(`<h${n}> after <h${level}>: a level skipped`);
      level = n;
    }
    const ti = attr("tabindex");
    if (ti !== undefined && (!/^[+-]?\d+$/.test(ti) || Number(ti) > 0)) p.push(`<${tag}> with tabindex above 0`);
    if (attr("autofocus") !== undefined) p.push(`<${tag}> with autofocus`);
    const classes = attr("class") ?? "";
    const has = (c: string): boolean => classes.split(" ").includes(c);
    switch (tag) {
      case "html":
        lang = attr("lang") === "en";
        break;
      case "main":
        main ||= attr("id") === "main";
        break;
      case "a":
        if (attr("href") === "#main") skip = true;
        else if (has("brand")) siteTitle = attr("aria-label") ?? textOf(i, "a");
        break;
      case "title":
        title ??= textOf(i, "title");
        break;
      case "noscript":
        p.push("a <noscript>");
        break;
      case "table": {
        let j = i + 1;
        while (j < toks.length && toks[j]!.t === "text" && rustTrim((toks[j] as { text: string }).text) === "") j++;
        const nt = toks[j];
        const ok = nt !== undefined && nt.t === "open" && nt.tag === "caption" && rustTrim(textOf(j, "caption")) !== "";
        if (!ok) p.push(`<table class=${q(classes)}> without a caption`);
        break;
      }
      case "th":
        if (attr("scope") === undefined) p.push(`<th> without scope: ${q(rustTrim(textOf(i, "th")))}`);
        break;
      case "svg": {
        const named = attr("role") === "img" && rustTrim(attr("aria-label") ?? "") !== "";
        if (!named && attr("aria-hidden") !== "true") p.push(`<svg class=${q(classes)}> neither named nor hidden`);
        break;
      }
      case "button":
      case "form": {
        const words = textOf(i, tag);
        if (tag === "button" && rustTrim(words) === "" && rustTrim(attr("aria-label") ?? "") === "") p.push(`<button class=${q(classes)}> without a name`);
        if (attr("hidden") === undefined) p.push(`<${tag} class=${q(classes)}> shown without a script: ${q(rustTrim(words))}`);
        break;
      }
      case "label": {
        const f = attr("for");
        if (f !== undefined) labels.push(f);
        break;
      }
      case "select":
      case "input":
        controls.push([tag, attr("id")]);
        break;
      case "span":
        if (has("out")) {
          const n1 = toks[i + 1];
          if (n1?.t === "open" && n1.tag === "span") {
            const g = toks[i + 2];
            const glyph = g?.t === "text" ? g.text : "";
            const c3 = toks[i + 3];
            const w = toks[i + 4];
            const word = c3?.t === "close" && w?.t === "text" && w.text.startsWith(" ") && /^\p{Alphabetic}$/u.test(firstChar(w.text.slice(1)));
            if (get(n1.attrs, "aria-hidden") !== "true" || glyph === "" || ![...glyph].every((c) => GLYPHS.includes(c)) || !word) {
              p.push(`an outcome glyph ${q(glyph)} not hidden then a word`);
            }
          } else if (n1?.t === "text" && GLYPHS.includes(firstChar(n1.text))) {
            p.push(`an outcome glyph read aloud: ${q(n1.text)}`);
          }
        }
        break;
      default:
    }
  });
  if (h1 !== 1) p.push(`${h1} <h1> elements, not one`);
  if (!main) p.push('no <main id="main">');
  if (!skip) p.push("no skip link to #main");
  if (!lang) p.push('no <html lang="en">');
  for (const [tag, id] of controls) {
    if (id === undefined || !labels.includes(id)) p.push(`<${tag} id=${id === undefined ? "None" : q(id)}> without a <label for>`);
  }
  const names: string[] = [];
  for (const [label, by] of regions) {
    const raw = label ?? (by !== undefined ? ids.get(by) : undefined);
    const name = raw === undefined ? "" : splitWhitespace(raw).join(" ");
    if (name === "") p.push("a region without a name");
    else if (names.includes(name)) p.push(`two regions named ${q(name)}`);
    else names.push(name);
  }
  if (title !== undefined && siteTitle !== undefined) {
    const suffix = `: ${siteTitle}`;
    const page = title.endsWith(suffix) ? title.slice(0, -suffix.length) : undefined;
    if (title !== siteTitle && !(page !== undefined && rustTrim(page) !== "")) p.push(`<title> ${q(title)} does not end ": ${siteTitle}"`);
  } else {
    p.push("no <title> or no .brand");
  }
  return p;
}

/** What a hostile page must not hold: a tag with an event-handler attribute (a name starting `on`,
 * as the tokens read it, case-insensitively), a `<script>` without `src`, or markup tokens cannot
 * read (an unparseable tag such as `<img/onerror=x>` is a problem, not a pass). */
export function rawMarkupProblems(html: string): string[] {
  const toks = tokens(html);
  if (typeof toks === "string") return [`unreadable markup: ${toks}`];
  const p: string[] = [];
  for (const t of toks) {
    if (t.t !== "open") continue;
    for (const [name] of t.attrs) if (name.startsWith("on")) p.push(`<${t.tag}> with the event handler ${name}`);
    if (t.tag === "script" && get(t.attrs, "src") === undefined) p.push("a <script> without src");
  }
  return p;
}
