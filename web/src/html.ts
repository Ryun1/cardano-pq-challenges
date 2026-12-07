// The one way the site turns text into markup and strings into links (cb 0.6.3 pages/html.rs).
//
// Every page shows text written by strangers, so rendering code never builds markup, CSS or a
// URL from a string. Everything here is an allowlist:
//
// - `Html` is markup that is always complete (never ends inside a tag, attribute value,
//   comment, script or style), so joining `Html` values can only place text in element content.
//   Its brand is a module-private symbol, so no other module can write one. It is made only by
//   `lit` (static markup, checked by a strict scanner), `text` / `untrusted` / `untrustedPlain`
//   (escaping), `el` (allowlisted tag and attribute names, escaped and quoted values), `a` /
//   `aAttrs`, `script`, `link`, `blankIcon`, `avatar`, `svgAvatar` (the only elements that carry
//   a URL, each taking an `Href` of the kind it needs), `cspMeta`, and the table builders.
// - `Href` is a URL that passed an allowlist and remembers its kind.
//
// Checks that depend only on names written in the generator's source are programming errors and
// throw. Data never throws: the `Href` builders and `ident` return null, and the module's one
// deliberate drop is an attribute whose VALUE fails its rule (counted by `droppedAttrs`).
//
// Attribute values have whitespace controls turned into spaces and other invisible characters
// dropped, then `& < > " '` escaped.
//
// json_script is not ported: no page that web/ renders uses it.

import { baseUrl, isExternal, isLink, isRepo, type Rgb } from "./config-rules.ts";
import { stripInvisible } from "./text.ts";

export type { Rgb };

declare const brand: unique symbol;

/** Markup. Only this module's functions make one. */
export type Html = { readonly __html: string; readonly [brand]: true };

function mk(s: string): Html {
  return Object.freeze({ __html: s }) as unknown as Html;
}

export function htmlStr(h: Html): string {
  return h.__html;
}

export function isEmpty(h: Html): boolean {
  return h.__html === "";
}

export const EMPTY: Html = mk("");

export function concat(parts: Iterable<Html>): Html {
  let out = "";
  for (const p of parts) out += p.__html;
  return mk(out);
}

/** Fixed markup written in the generator's source, and complete (see `scan`). Throws, in every
 * build, on anything else: a programming error, never data. */
export function lit(s: string): Html {
  const e = scan(s);
  if (e !== null) throw new Error(`lit: ${e}: ${JSON.stringify(s)}`);
  return mk(s);
}

const ESCAPES: Record<string, string> = {
  "&": "&amp;",
  "<": "&lt;",
  ">": "&gt;",
  '"': "&quot;",
  "'": "&#39;",
};

function escape(s: string): string {
  return s.replace(/[&<>"']/g, (c) => ESCAPES[c]!);
}

/** Whitespace controls (`\n`, `\r`, `\t`, U+0085, U+2028, U+2029) as one space each, then every
 * other invisible character dropped: the text as `untrusted` shows it. */
export function visible(s: string): string {
  let mapped = "";
  for (const c of s) {
    mapped += c === "\n" || c === "\r" || c === "\t" || c === "\u0085" || c === " " || c === " " ? " " : c;
  }
  return stripInvisible(mapped);
}

/** Escapes `& < > " '` (trusted text: the generator's own words, maintainer files). */
export function text(s: string): Html {
  return mk(escape(s));
}

/** Submission text in page content: whitespace controls as spaces, invisible characters
 * dropped, escaped, then `<bdi>…</bdi>`. */
export function untrusted(s: string): Html {
  return mk(`<bdi>${escape(visible(s))}</bdi>`);
}

/** `untrusted` without the `<bdi>`, for elements whose content is text only. */
export function untrustedPlain(s: string): Html {
  return mk(escape(visible(s)));
}

/** Tags `el` and `lit` accept. `script`, `style` and `link` are made only by their typed
 * builders. Adding a name is a one-line, reviewed change. */
const TAGS: readonly string[] = Object.freeze([
  // document
  "html", "head", "body", "title", "meta",
  // sections
  "header", "nav", "main", "footer", "section", "article", "aside", "div",
  "h1", "h2", "h3", "h4", "h5", "h6", "p", "hr", "br", "wbr", "figure", "figcaption", "blockquote",
  // lists and tables
  "ul", "ol", "li", "dl", "dt", "dd", "table", "caption", "colgroup", "col", "thead", "tbody", "tfoot",
  "tr", "th", "td",
  // phrasing
  "a", "span", "pre", "code", "kbd", "samp", "em", "strong", "b", "i", "small", "sub", "sup", "abbr",
  "time", "bdi", "mark", "del", "ins", "s", "q",
  // interactive (scripts wire them; nothing submits)
  "details", "summary", "button", "label", "select", "option", "optgroup", "form", "input",
  // SVG charts
  "svg", "g", "path", "line", "polyline", "polygon", "rect", "circle", "ellipse", "text", "tspan", "desc",
]);

/** The SVG tags (and `title`, which SVG shares with HTML): where `"svg"` attributes go. */
const SVG: readonly string[] = Object.freeze([
  "svg", "g", "path", "line", "polyline", "polygon", "rect", "circle", "ellipse", "text", "tspan", "desc", "title",
]);

/** Elements with no end tag. */
const VOID: readonly string[] = Object.freeze(["meta", "hr", "br", "wbr", "col", "input"]);

/** Whether `<tag/>` closes the element: a void element, or an SVG one other than `title`. */
function selfCloses(tag: string): boolean {
  return VOID.includes(tag) || (SVG.includes(tag) && tag !== "title");
}

function tagAllowed(tag: string): boolean {
  return TAGS.includes(tag);
}

/** What an attribute's value may be (Rust `Val`): `any` (escaped; never a URL, code or CSS,
 * because no such attribute is listed), `ident` (`[A-Za-z0-9_ -]+`), `plain`
 * (`[A-Za-z0-9 .,%-]*`), `transform` (`plain` plus parentheses), `paint` (a colour), or an array
 * (`OneOf`: exactly one of these). */
type Val = "any" | "ident" | "plain" | "transform" | "paint" | readonly string[];

/** Which tags an attribute is allowed on (Rust `On`): `any`, `svg`, or an array of tags. */
type On = "any" | "svg" | readonly string[];

const FLAG: Val = Object.freeze([""]);
const one = (...v: string[]): Val => Object.freeze(v);
const tags = (...v: string[]): On => Object.freeze(v);

/** Attributes `el` and `lit` accept, besides `data-*` (any value) and `aria-*` (any value,
 * except the id references below, which are `ident`). No URL-bearing attribute, no event
 * handler, no `style`. Adding a name is a one-line, reviewed change. */
const ATTRS: readonly (readonly [string, On, Val])[] = Object.freeze([
  // global
  ["id", "any", "ident"],
  ["class", "any", "ident"],
  ["title", "any", "any"],
  ["lang", "any", "ident"],
  ["dir", "any", one("ltr", "rtl", "auto")],
  ["hidden", "any", FLAG],
  ["tabindex", "any", one("0", "-1")],
  ["role", "any", "ident"],
  ["translate", "any", one("yes", "no")],
  // document
  ["charset", tags("meta"), one("utf-8")],
  ["name", tags("meta", "select", "input"), "ident"],
  ["content", tags("meta"), "any"],
  // phrasing and tables
  ["datetime", tags("time", "del", "ins"), "any"],
  ["scope", tags("th"), one("row", "col", "rowgroup", "colgroup")],
  ["colspan", tags("th", "td"), "plain"],
  ["rowspan", tags("th", "td"), "plain"],
  ["headers", tags("th", "td"), "ident"],
  ["span", tags("col", "colgroup"), "plain"],
  ["start", tags("ol"), "plain"],
  ["reversed", tags("ol"), FLAG],
  ["value", tags("option", "li", "input"), "any"],
  ["selected", tags("option"), FLAG],
  ["open", tags("details"), FLAG],
  ["type", tags("button"), one("button")],
  ["type", tags("input"), one("search", "text", "checkbox", "radio")],
  ["checked", tags("input"), FLAG],
  ["placeholder", tags("input"), "any"],
  ["autocomplete", tags("input"), one("on", "off")],
  ["label", tags("optgroup"), "any"],
  ["disabled", tags("button", "select", "option", "optgroup", "input"), FLAG],
  ["for", tags("label"), "ident"],
  // SVG
  ["viewBox", tags("svg"), "plain"],
  ["preserveAspectRatio", tags("svg"), "plain"],
  ["focusable", tags("svg"), one("true", "false")],
  ["width", "svg", "plain"],
  ["height", "svg", "plain"],
  ["x", "svg", "plain"],
  ["y", "svg", "plain"],
  ["x1", "svg", "plain"],
  ["y1", "svg", "plain"],
  ["x2", "svg", "plain"],
  ["y2", "svg", "plain"],
  ["cx", "svg", "plain"],
  ["cy", "svg", "plain"],
  ["r", "svg", "plain"],
  ["rx", "svg", "plain"],
  ["ry", "svg", "plain"],
  ["dx", "svg", "plain"],
  ["dy", "svg", "plain"],
  ["d", "svg", "plain"],
  ["pathLength", "svg", "plain"],
  ["points", "svg", "plain"],
  ["transform", "svg", "transform"],
  ["fill", "svg", "paint"],
  ["stroke", "svg", "paint"],
  ["opacity", "svg", "plain"],
  ["fill-opacity", "svg", "plain"],
  ["stroke-opacity", "svg", "plain"],
  ["stroke-width", "svg", "plain"],
  ["stroke-dasharray", "svg", "plain"],
  ["stroke-linecap", "svg", "plain"],
  ["stroke-linejoin", "svg", "plain"],
  ["vector-effect", "svg", "plain"],
  ["shape-rendering", "svg", "plain"],
  ["text-anchor", "svg", "plain"],
  ["dominant-baseline", "svg", "plain"],
  ["font-size", "svg", "plain"],
] as const);

/** `aria-*` attributes whose value is an id reference. */
const ARIA_IDREFS: readonly string[] = Object.freeze([
  "aria-controls", "aria-labelledby", "aria-describedby", "aria-owns", "aria-activedescendant",
]);

const isLower = (c: number): boolean => c >= 0x61 && c <= 0x7a;
const isDigit = (c: number): boolean => c >= 0x30 && c <= 0x39;
const isUpper = (c: number): boolean => c >= 0x41 && c <= 0x5a;
const isAlpha = (c: number): boolean => isLower(c) || isUpper(c);
const isAlnum = (c: number): boolean => isAlpha(c) || isDigit(c);
const isHex = (c: number): boolean => isDigit(c) || (c >= 0x41 && c <= 0x46) || (c >= 0x61 && c <= 0x66);

/** True when every UTF-16 unit passes `ok` (a non-ASCII unit never does, as in Rust's byte
 * checks). */
function all(s: string, ok: (c: number) => boolean): boolean {
  for (let i = 0; i < s.length; i++) if (!ok(s.charCodeAt(i))) return false;
  return true;
}

/** The value rule for `name` on `tag`, or null if the attribute is not allowed there. */
function attrRule(tag: string, name: string): Val | null {
  const suffixOk = (rest: string): boolean =>
    rest !== "" && all(rest, (c) => isLower(c) || isDigit(c) || c === 0x2d);
  if (name.startsWith("data-")) return suffixOk(name.slice(5)) ? "any" : null;
  if (name.startsWith("aria-")) {
    return suffixOk(name.slice(5)) ? (ARIA_IDREFS.includes(name) ? "ident" : "any") : null;
  }
  for (const [n, on, val] of ATTRS) {
    const here = on === "any" ? true : on === "svg" ? SVG.includes(tag) : on.includes(tag);
    if (n === name && here) return val;
  }
  return null;
}

/** `[A-Za-z0-9_ -]+` */
export function isIdent(s: string): boolean {
  return s !== "" && all(s, (c) => isAlnum(c) || c === 0x5f || c === 0x20 || c === 0x2d);
}

/** `s` if it is an identifier (`[A-Za-z0-9_ -]+`), else null: check a value derived from data
 * with this before it goes in an `id`, `class`, `for`, `headers` or `aria-` id reference. */
export function ident(s: string): string | null {
  return isIdent(s) ? s : null;
}

function isPaint(s: string): boolean {
  const hex = (h: string): boolean => [3, 4, 6, 8].includes(h.length) && all(h, isHex);
  if (s === "none" || s === "currentColor" || s === "transparent") return true;
  if (s.startsWith("#")) return hex(s.slice(1));
  if (s.startsWith("var(--")) {
    const rest = s.slice(6);
    if (!rest.endsWith(")")) return false;
    const n = rest.slice(0, -1);
    return n !== "" && all(n, (c) => isLower(c) || isDigit(c) || c === 0x2d);
  }
  return s.length >= 1 && s.length <= 20 && all(s, isLower);
}

function valueOk(rule: Val, v: string): boolean {
  const plain = (c: number): boolean =>
    isAlnum(c) || c === 0x20 || c === 0x2e || c === 0x2c || c === 0x25 || c === 0x2d;
  if (typeof rule !== "string") return rule.includes(v);
  switch (rule) {
    case "any":
      return true;
    case "ident":
      return isIdent(v);
    case "plain":
      return all(v, plain);
    case "transform":
      return all(v, (c) => plain(c) || c === 0x28 || c === 0x29) && !v.toLowerCase().includes("url");
    case "paint":
      return isPaint(v);
  }
}

/** A name at the start of `s`: an ASCII letter, then ASCII letters, digits and `-`. */
function nameAt(s: string): string | null {
  if (s.length === 0 || !isAlpha(s.charCodeAt(0))) return null;
  let n = 1;
  while (n < s.length) {
    const c = s.charCodeAt(n);
    if (!(isAlnum(c) || c === 0x2d)) break;
    n++;
  }
  return s.slice(0, n);
}

const asciiLower = (s: string): string => s.replace(/[A-Z]/g, (c) => c.toLowerCase());

/** `lit`'s scanner: `s` is text and complete tags only. Text may hold `>` and `&` but no `<`
 * that does not start a tag. A start tag is an allowlisted name, then attributes separated by
 * spaces or newlines, each allowlisted on that tag, either bare (a flag) or `="value"` with a
 * value that passes its rule and holds no `<`; then `>`, or `/>` on a void or SVG element. No
 * name twice. An end tag is `</name>`. The only `<!` allowed is one `<!doctype html>` (any
 * case) at the very start: no comments, no CDATA, no processing instructions. Anything else
 * (including the end of `s` inside a tag) is refused. Returns the refusal, or null. */
export function scan(s: string): string | null {
  const DOCTYPE = "<!doctype html>";
  let i = 0;
  if (asciiLower(s.slice(0, DOCTYPE.length)) === DOCTYPE) i = DOCTYPE.length;
  for (;;) {
    const off = s.indexOf("<", i);
    if (off < 0) return null;
    i = off;
    const rest = s.slice(i);
    if (rest.startsWith("<!")) return "`<!` (a comment, CDATA or a second doctype)";
    if (rest.startsWith("</")) {
      const body = rest.slice(2);
      const name = nameAt(body);
      if (name === null) return "a `</` that is not an end tag";
      if (!tagAllowed(name)) return `tag </${name}>`;
      if (!body.slice(name.length).startsWith(">")) return `end tag </${name} not closed by >`;
      i += 2 + name.length + 1;
      continue;
    }
    const tag = nameAt(rest.slice(1));
    if (tag === null) return "a `<` that does not start a tag: write &lt;";
    if (!tagAllowed(tag)) return `tag <${tag}>`;
    let j = i + 1 + tag.length;
    const seen: string[] = [];
    for (;;) {
      let ws = 0;
      while (j + ws < s.length && (s[j + ws] === " " || s[j + ws] === "\n")) ws++;
      j += ws;
      const at = s.slice(j);
      if (at === "") return `ends inside <${tag}>`;
      if (at.startsWith(">")) {
        j += 1;
        break;
      }
      if (at.startsWith("/>")) {
        if (!selfCloses(tag)) return `<${tag}/> does not close <${tag}>`;
        j += 2;
        break;
      }
      if (ws === 0) return `attributes of <${tag}> not separated by a space`;
      const name = nameAt(at);
      if (name === null) return `bad attribute in <${tag}>`;
      if (seen.includes(name)) return `attribute ${JSON.stringify(name)} twice`;
      seen.push(name);
      j += name.length;
      let value = "";
      if (s.startsWith('="', j)) {
        const v = s.slice(j + 2);
        const end = v.indexOf('"');
        if (end < 0) return "ends inside an attribute value";
        value = v.slice(0, end);
        if (value.includes("<")) return `\`<\` in the value of ${JSON.stringify(name)}`;
        j += 2 + end + 1;
      } else if (s.startsWith("=", j)) {
        return `${JSON.stringify(name)}: values are double-quoted`;
      }
      const rule = attrRule(tag, name);
      if (rule === null) return `attribute ${JSON.stringify(name)} on <${tag}>`;
      if (!valueOk(rule, value)) {
        return `value ${JSON.stringify(value)} for ${JSON.stringify(name)} on <${tag}> (${JSON.stringify(rule)})`;
      }
    }
    i = j;
  }
}

/** Attributes left out because their value failed its rule, since the module loaded. */
let dropped = 0;

/** How many attributes `el` and `aAttrs` have left out since the last call, because their
 * value failed its rule; resets to 0. Page tests assert it is 0 for an honest fixture. */
export function droppedAttrs(): number {
  const n = dropped;
  dropped = 0;
  return n;
}

/** How many attributes have been left out so far, without resetting the count: the build
 * prints a warning when it adds to it. */
export function droppedSoFar(): number {
  return dropped;
}

/** ` name="value"` for each attribute, after checking it on `tag` (throws on a refusal). */
function attrsMarkup(tag: string, attrs: readonly (readonly [string, string])[]): string {
  let out = "";
  attrs.forEach(([name, value], k) => {
    const rule = attrRule(tag, name);
    if (rule === null) throw new Error(`el: attribute ${JSON.stringify(name)} on <${tag}>`);
    if (attrs.slice(0, k).some(([n]) => n === name)) {
      throw new Error(`el: attribute ${JSON.stringify(name)} twice on <${tag}>`);
    }
    if (valueOk(rule, value)) out += ` ${name}="${escape(visible(value))}"`;
    else dropped++;
  });
  return out;
}

/** An element. The tag and attribute names must be on the allowlists (`TAGS`, `ATTRS`,
 * `data-*`, `aria-*`), each attribute allowed on that tag and given once: otherwise a throw (a
 * programming error, never data). Each value must pass its attribute's rule (check a value
 * derived from data with `ident` first; never pass submission text to `id`, `class`, ...); an
 * attribute whose value fails is left out (counted by `droppedAttrs`), the rest of the element
 * kept. Values are escaped and double-quoted. `body` is markup; a void element takes an empty
 * one. URLs, `<script>`, `<style>` and `<link>` come only from the typed builders. */
export function el(tag: string, attrs: readonly (readonly [string, string])[], body: Html): Html {
  if (!tagAllowed(tag)) throw new Error(`el: tag <${tag}>`);
  let out = `<${tag}${attrsMarkup(tag, attrs)}>`;
  if (VOID.includes(tag)) {
    if (!isEmpty(body)) throw new Error(`el: <${tag}> has no body`);
  } else {
    out += body.__html + `</${tag}>`;
  }
  return mk(out);
}

/** `<a href>` when `href` is not null, with `rel="noopener noreferrer"` for a link off the
 * site, else `<span>`. Any kind of `Href` may be a link except an avatar. */
export function a(href: Href | null, body: Html): Html {
  return aAttrs(href, [], body);
}

/** `a` with more attributes (as `el` checks them on `<a>`: `href` and `rel` are not among
 * them), e.g. the skip link's `class`. */
export function aAttrs(href: Href | null, attrs: readonly (readonly [string, string])[], body: Html): Html {
  if (href === null) return el("span", attrs, body);
  if (href.kind === "avatar") throw new Error("a: an avatar is an image, not a link");
  const rel =
    href.kind === "absolute" || href.kind === "github" || href.kind === "external"
      ? ' rel="noopener noreferrer"'
      : "";
  return mk(`<a href="${escape(href.url)}"${attrsMarkup("a", attrs)}${rel}>${body.__html}</a>`);
}

/** `<script src defer>` for a script the generator ships: an `Href.asset` (or, for `404.html`,
 * `Href.absoluteAsset`) ending in `.js` only. */
export function script(src: Href): Html {
  if (!src.isAsset() || !src.url.endsWith(".js")) throw new Error(`script: not a .js asset: ${src.url}`);
  return mk(`<script src="${escape(src.url)}" defer></script>`);
}

/** What a `<link>` is for (Rust `LinkRel`, with `Alternate(Mime)` spelled out): each fixes its
 * own `rel`, `type`, `as` and `crossorigin`. */
export type LinkRel = "stylesheet" | "preload-font" | "icon" | "alternate-json" | "alternate-markdown";

/** Rust's `Mime`: what an `alternate` link points at. */
export type Mime = "json" | "markdown";

/** A `<link>`; throws, in every build, if `href`'s kind does not fit `rel`. */
export function link(rel: LinkRel, href: Href): Html {
  const url = escape(href.url);
  const asset = (ext: string): boolean => href.isAsset() && href.url.endsWith(ext);
  switch (rel) {
    case "stylesheet":
      if (!asset(".css")) throw new Error(`link: a style sheet is a .css asset: ${href.url}`);
      return mk(`<link rel="stylesheet" href="${url}">`);
    case "preload-font":
      if (!asset(".woff2")) throw new Error(`link: a font is a .woff2 asset: ${href.url}`);
      return mk(`<link rel="preload" href="${url}" as="font" type="font/woff2" crossorigin>`);
    case "icon":
      if (!asset(".svg")) throw new Error(`link: the icon is an .svg asset: ${href.url}`);
      return mk(`<link rel="icon" type="image/svg+xml" href="${url}">`);
    case "alternate-json":
    case "alternate-markdown": {
      if (href.kind !== "internal" && href.kind !== "absolute") {
        throw new Error(`link: an alternate is an internal or absolute href: ${href.url}`);
      }
      const mime = rel === "alternate-json" ? "application/json" : "text/markdown";
      return mk(`<link rel="alternate" type="${mime}" href="${url}">`);
    }
  }
}

/** An avatar `<img>`: `class` (the generator's own), empty `alt` (the login is always written
 * beside it), sized `px` square, lazy, and sent without a referrer. Throws unless `src` is an
 * `Href.avatar`. */
export function avatar(src: Href, cls: string, px: number): Html {
  if (src.kind !== "avatar") throw new Error(`avatar: not an avatar: ${src.url}`);
  if (!isIdent(cls)) throw new Error(`avatar: class ${JSON.stringify(cls)}`);
  if (!Number.isInteger(px) || px < 0) throw new Error(`avatar: size ${px}`);
  return mk(
    `<img class="${cls}" src="${escape(src.url)}" alt="" width="${px}" height="${px}" loading="lazy" ` +
      `decoding="async" referrerpolicy="no-referrer">`,
  );
}

/** Rust `format!("{:.1}", v)`: one decimal, exact on the binary value, ties to even. A local
 * port until num.ts's `rustFixed` exists (Task 4): the caller maps non-finite to 0 first. */
function fixed1(v: number): string {
  if (Object.is(v, -0)) return "-0.0";
  if (Math.abs(v) >= 1e21) return `${BigInt(v)}.0`;
  const q = v * 4;
  if (Number.isInteger(q) && Math.abs(q % 2) === 1) {
    // an exact tie (v is an odd multiple of 0.25): pick the even tenth
    const lo = Math.floor(v * 10);
    const n = lo % 2 === 0 ? lo : lo + 1;
    const t = (Math.abs(n) / 10).toFixed(1);
    return n < 0 || (n === 0 && v < 0) ? `-${t}` : t;
  }
  return v.toFixed(1);
}

/** An avatar in an SVG chart: `<image>` at (`x`, `y`), `size` square, its numbers printed with
 * one decimal. Throws unless `src` is an `Href.avatar`. */
export function svgAvatar(src: Href, cls: string, x: number, y: number, size: number): Html {
  if (src.kind !== "avatar") throw new Error(`svgAvatar: not an avatar: ${src.url}`);
  if (!isIdent(cls)) throw new Error(`svgAvatar: class ${JSON.stringify(cls)}`);
  const n = (v: number): string => fixed1(Number.isFinite(v) ? v : 0);
  return mk(
    `<image class="${cls}" href="${escape(src.url)}" x="${n(x)}" y="${n(y)}" width="${n(size)}" height="${n(size)}"/>`,
  );
}

/** `<link rel="icon" href="data:,">`: no favicon request. */
export function blankIcon(): Html {
  return mk('<link rel="icon" href="data:,">');
}

/** The Content-Security-Policy every page carries, the run-time backstop to the build-time
 * script scan: nothing loads unless allowed; scripts, styles and fonts only from the site
 * itself; images from the site, `data:` and GitHub avatars; `fetch` only to the site; no
 * `<base>`; no form submits. Delivered as a `<meta>`, so the directives a meta policy ignores
 * (`frame-ancestors`, `report-uri`, `sandbox`) are absent. */
export const CSP =
  "default-src 'none'; script-src 'self'; style-src 'self'; " +
  "img-src 'self' data: https://avatars.githubusercontent.com; font-src 'self'; " +
  "connect-src 'self'; base-uri 'none'; form-action 'none'";

/** `<meta http-equiv="Content-Security-Policy" content="…">` with `CSP`: fixed text. */
export function cspMeta(): Html {
  return mk(`<meta http-equiv="Content-Security-Policy" content="${CSP}">`);
}

const hex2 = (n: number): string => n.toString(16).padStart(2, "0");

/** The accent colours as `assets/accent.css`: three numbers each, in fixed CSS. Linked after
 * `style.css`. The dark accent is for screens only. */
export function accentCss(light: Rgb, dark: Rgb): string {
  const hex = ([r, g, b]: Rgb): string => `#${hex2(r)}${hex2(g)}${hex2(b)}`;
  const [l, d] = [hex(light), hex(dark)];
  return (
    `:root{--accent:${l}}\n` +
    `@media screen and (prefers-color-scheme: dark){:root:not([data-theme=light]){--accent:${d}}}\n` +
    `@media screen{:root[data-theme=dark]{--accent:${d}}}\n`
  );
}

/** The site's icon, `assets/favicon.svg`: a shield with a tick, white on the light accent, in
 * a rounded square. Fixed SVG around three numbers. */
export function faviconSvg(accent: Rgb): string {
  const [r, g, b] = accent;
  return (
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">' +
    `<rect width="64" height="64" rx="14" fill="#${hex2(r)}${hex2(g)}${hex2(b)}"/>` +
    '<path d="M32 10 51 17v14c0 12-8 20-19 25-11-5-19-13-19-25V17z" fill="none" ' +
    'stroke="#fff" stroke-width="5" stroke-linejoin="round"/>' +
    '<path d="m23 32 6.5 6.5L42 26" fill="none" stroke="#fff" stroke-width="5" ' +
    'stroke-linecap="round" stroke-linejoin="round"/></svg>\n'
  );
}

/** A GitHub repository, `owner/name`, by the same rule as `site.toml`'s `repo`. */
export class Repo {
  readonly name: string;
  private constructor(name: string) {
    this.name = name;
  }

  /** `site.toml`'s rule, and a name that is not `.` or `..` (GitHub refuses those too). */
  static parse(s: string): Repo | null {
    return isRepo(s) && !s.endsWith("/.") && !s.endsWith("/..") ? new Repo(s) : null;
  }
}

/** Where an `Href` came from, which decides where it may be used. */
export type Kind =
  | "asset"
  /** An asset under the site's `--base-url`, for `404.html` only. */
  | "absolute-asset"
  | "internal"
  | "absolute"
  | "github"
  /** An https link from `context.toml`'s `[[links]]`. */
  | "external"
  /** A GitHub avatar image: only `avatar` and `svgAvatar` take one; never a link. */
  | "avatar"
  | "fragment";

const GITHUB = "https://github.com/";
/** Where GitHub serves a user's avatar by login (the one image origin the policy allows). */
export const AVATARS = "https://avatars.githubusercontent.com/";
/** Longest path `internal`, `blob` and `absolute` take, in bytes. */
const MAX_PATH = 512;
/** Deepest page `internal` and `asset` link from. */
const MAX_DEPTH = 16;
/** The kinds of file the generator ships under `assets/`. */
const ASSET_EXTS = [".css", ".js", ".woff2", ".svg"];

/** A relative path made of `ok` bytes, at most `MAX_PATH` long, not starting with `/`, with no
 * empty segment and no segment that ends with `.` (so no `.` or `..`). */
function isPath(path: string, ok: (c: number) => boolean): boolean {
  return (
    path.length >= 1 &&
    path.length <= MAX_PATH &&
    all(path, ok) &&
    path.split("/").every((seg) => seg !== "" && !seg.endsWith("."))
  );
}

const internalByte = (c: number): boolean =>
  isLower(c) || isDigit(c) || c === 0x2e || c === 0x5f || c === 0x2f || c === 0x2d;

const validDepth = (d: number): boolean => Number.isInteger(d) && d >= 0 && d <= MAX_DEPTH;

/** A URL that passed the allowlist. Only the builders below make one. */
export class Href {
  readonly url: string;
  readonly kind: Kind;
  private constructor(url: string, kind: Kind) {
    this.url = url;
    this.kind = kind;
  }

  /** The URL as written into the page (page tests compare it). */
  asStr(): string {
    return this.url;
  }

  isAsset(): boolean {
    return this.kind === "asset" || this.kind === "absolute-asset";
  }

  /** A file the generator ships, named in its source: `assets/<path>` ending in `.css`, `.js`,
   * `.woff2` or `.svg`, by `internal`'s path rule, seen from a page `depth` dirs deep. The only
   * kind `script` and `link` accept. Throws on anything else. */
  static asset(path: string, depth: number): Href {
    if (
      !(
        path.startsWith("assets/") &&
        isPath(path, internalByte) &&
        ASSET_EXTS.some((e) => path.endsWith(e)) &&
        validDepth(depth)
      )
    ) {
      throw new Error(`Href.asset: ${JSON.stringify(path)}`);
    }
    return new Href(`${"../".repeat(depth)}${path}`, "asset");
  }

  /** `asset`'s file under the site's `--base-url` (checked as `absolute` checks it), for
   * `404.html`, which GitHub Pages serves at any depth. Throws on a path `asset` refuses; null
   * when the base URL is refused. */
  static absoluteAsset(baseUrlRaw: string, path: string): Href | null {
    const rel = Href.asset(path, 0);
    const base = baseUrl(baseUrlRaw);
    if (!base.ok || base.value.includes("@")) return null;
    return new Href(`${base.value}/${rel.url}`, "absolute-asset");
  }

  /** A path from the site root ("aiken-lms/s/x.html"), seen from a page `depth` dirs deep. Some
   * only if every char is `[a-z0-9._/-]`, no segment is "" "." or ".." (nor ends with "."), and
   * it doesn't start with "/". */
  static internal(path: string, depth: number): Href | null {
    return validDepth(depth) && isPath(path, internalByte)
      ? new Href(`${"../".repeat(depth)}${path}`, "internal")
      : null;
  }

  static pr(repo: Repo, n: number | bigint): Href {
    return new Href(`${GITHUB}${repo.name}/pull/${n}`, "github");
  }

  /** The repository's form to propose a challenge. */
  static propose(repo: Repo): Href {
    return new Href(`${GITHUB}${repo.name}/issues/new?template=propose-a-challenge.yml`, "github");
  }

  /** 40 lower-case hex digits only (git's own spelling). */
  static commit(repo: Repo, sha: string): Href | null {
    return sha.length === 40 && all(sha, (c) => isDigit(c) || (c >= 0x61 && c <= 0x66))
      ? new Href(`${GITHUB}${repo.name}/commit/${sha}`, "github")
      : null;
  }

  /** `^[A-Za-z0-9-]{1,39}$` */
  static user(login: string): Href | null {
    return login.length >= 1 && login.length <= 39 && all(login, (c) => isAlnum(c) || c === 0x2d)
      ? new Href(`${GITHUB}${login}`, "github")
      : null;
  }

  /** A file on the repository's `main` branch; the path as in `internal`, upper case allowed. */
  static blob(repo: Repo, path: string): Href | null {
    return isPath(path, (c) => internalByte(c) || isUpper(c))
      ? new Href(`${GITHUB}${repo.name}/blob/main/${path}`, "github")
      : null;
  }

  /** A user's GitHub avatar, `AVATARS<login>?s=<px>`, by `user`'s login rule. */
  static avatar(login: string, px: number): Href | null {
    const user = Href.user(login);
    if (user === null) return null;
    return new Href(`${AVATARS}${user.url.slice(GITHUB.length)}?s=${px}`, "avatar");
  }

  /** An https link from `context.toml`'s `[[links]]`. */
  static external(url: string): Href | null {
    return isExternal(url) ? new Href(url, "external") : null;
  }

  /** A `site.toml` link, by the rule `site.toml` is loaded with. */
  static github(url: string): Href | null {
    return isLink(url) ? new Href(url, "github") : null;
  }

  /** `path` (as in `internal`) under the site's `--base-url`, checked again here, with no `@`
   * anywhere in it. */
  static absolute(baseUrlRaw: string, path: string): Href | null {
    const base = baseUrl(baseUrlRaw);
    if (!base.ok || base.value.includes("@") || !isPath(path, internalByte)) return null;
    return new Href(`${base.value}/${path}`, "absolute");
  }

  /** `#id` on the same page, for an id written in the generator's source. Throws if `id` is
   * not `[A-Za-z][A-Za-z0-9-]*`. */
  static fragment(id: string): Href {
    if (nameAt(id) !== id) throw new Error(`Href.fragment: ${JSON.stringify(id)}`);
    return new Href(`#${id}`, "fragment");
  }

  /** `#id` for an id made at run time (e.g. `f3` for the fourth file of a diff): Some only if
   * `id` is `[A-Za-z][A-Za-z0-9_-]*`, at most 100 bytes. */
  static fragmentId(id: string): Href | null {
    return id.length >= 1 &&
      id.length <= 100 &&
      isAlpha(id.charCodeAt(0)) &&
      all(id, (c) => isAlnum(c) || c === 0x5f || c === 0x2d)
      ? new Href(`#${id}`, "fragment")
      : null;
  }
}

// ---- Tables ----
//
// Every table opens with a `<caption>`. A `stack` table is one the style sheet turns into
// labelled blocks on a phone, which makes some browsers stop reading it as a table; so its
// parts carry the ARIA table roles, and only these builders make them. Each cell's `data-label`
// is its column's heading.

/** `<caption>`; `class="vh"` (read, not shown) when the section's heading already says it. */
export function caption(body: Html, shown: boolean): Html {
  return shown ? el("caption", [], body) : el("caption", [["class", "vh"]], body);
}

/** A table too wide for a phone that keeps its layout: `tableWrap` named `name` around
 * `<table class="<class>">`, then `name` as its (read, not shown) caption, then `rest`. */
export function wrappedTable(cls: string, name: string, rest: Html): Html {
  const t = concat([caption(text(name), false), rest]);
  return tableWrap(name, el("table", [["class", cls]], t));
}

/** `<div class="table-wrap">` around a table, so it scrolls sideways inside the column. The box
 * takes keyboard focus, and as a `region` it is named from `name`, fixed text from the
 * generator (the table's caption), never submission text. */
export function tableWrap(name: string, table: Html): Html {
  return el(
    "div",
    [
      ["class", "table-wrap"],
      ["tabindex", "0"],
      ["role", "region"],
      ["aria-label", `${name}, scrolls sideways`],
    ],
    table,
  );
}

/** `<table class="<class> stack" role="table">`: `caption`, a head row of `cols` (from
 * `stackCol`) and `rows` (from `stackRow`). */
export function stackTable(cls: string, caption: Html, cols: Html, rows: Html): Html {
  const t = concat([
    caption,
    el("thead", [["role", "rowgroup"]], el("tr", [["role", "row"]], cols)),
    el("tbody", [["role", "rowgroup"]], rows),
  ]);
  return el("table", [["class", `${cls} stack`], ["role", "table"]], t);
}

/** A column heading of a `stack` table. */
export function stackCol(heading: Html): Html {
  return el("th", [["scope", "col"], ["role", "columnheader"]], heading);
}

/** A row of a `stack` table, with the row's own attributes (`data-status`, …). */
export function stackRow(attrs: readonly (readonly [string, string])[], cells: Html): Html {
  return el("tr", [...attrs, ["role", "row"]], cells);
}

/** The heading cell that starts a row of a `stack` table. */
export function stackRowHead(body: Html): Html {
  return el("th", [["scope", "row"], ["role", "rowheader"]], body);
}

/** A cell of a `stack` table: `label` is its column's heading; `cls` is `""` or `"num"`. */
export function stackCell(label: string, cls: string, body: Html): Html {
  const attrs: [string, string][] = [["role", "cell"], ["data-label", label]];
  if (cls !== "") attrs.unshift(["class", cls]);
  return el("td", attrs, body);
}
