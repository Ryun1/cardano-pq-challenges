// Test-only. A port of cb-v0.6.3:crates/cb/src/pages/script_check.rs (the scan the tests ran over
// the shipped scripts), so edits to web/assets/*.js meet the same tripwire. Read that file's module
// doc for what the scan does and does not guarantee. It works on the UTF-8 bytes of the script, as
// the Rust does: offsets are byte offsets, and `plain` is decoded as latin1 (one char per byte) so a
// string index is a byte index.

export const R_BACKSLASH = "backslash";
export const R_TEMPLATE = "template-literal";
export const R_UNTERMINATED = "unterminated-string";
export const R_WORD = "forbidden-word";
export const R_MEMBER = "forbidden-member";
export const R_GLOBAL = "global";
export const R_DECLARE = "declares-global";
export const R_PIN = "pinned";
export const R_GUARD = "guard";
export const R_TIMER = "timer";
export const R_FETCH = "fetch";
export const R_SELECTOR = "selector";
export const R_OPEN = "open";
export const R_CONST = "reassigned";
export const R_BRACKET = "bracket";
export const R_TABLE = "table";
export const R_LITERAL = "literal";
export const R_ESCAPE = "escape";
export const R_PINNED_LINE = "pinned-line";
export const R_SLASH = "slash";
export const R_CHAR = "character";
export const R_HTML_COMMENT = "html-comment";
export const R_HASH = "hash";
export const R_LINE = "line-terminator";

export const FORBIDDEN: [string, string][] = [
  ["innerHTML", "parses a string as markup"],
  ["outerHTML", "parses a string as markup"],
  ["insertAdjacentHTML", "parses a string as markup"],
  ["insertAdjacentElement", "places nodes outside the helpers"],
  ["createContextualFragment", "parses a string as markup"],
  ["DOMParser", "parses a string as markup"],
  ["setHTMLUnsafe", "parses a string as markup"],
  ["parseHTMLUnsafe", "parses a string as markup"],
  ["srcdoc", "parses a string as markup"],
  ["writeln", "parses a string as markup"],
  ["eval", "runs a string as code"],
  ["Function", "compiles a string as code"],
  ["setInterval", "a timer (use setTimeout(function \u2026))"],
  ["setAttributeNS", "sets an attribute outside attr()"],
  ["removeAttributeNode", "edits attributes outside attr()"],
  ["removeAttributeNS", "removes an attribute outside the pinned removeAttribute"],
  ["toggleAttribute", "adds or removes an attribute outside attr() and the pinned removeAttribute"],
  ["setAttributeNode", "sets an attribute outside attr()"],
  ["getAttributeNode", "an attribute node's value can be set outside attr()"],
  ["cssText", "an inline style (the stylesheet is the only style)"],
  ["attributeStyleMap", "an inline style (the stylesheet is the only style)"],
  ["classList", "a class outside el()"],
  ["cookie", "document.cookie"],
  ["domain", "document.domain"],
  ["import", "loads code"],
  ["importScripts", "loads code"],
  ["postMessage", "talks to another window"],
  ["XMLHttpRequest", "a request outside the pinned fetch"],
  ["WebSocket", "a connection to another origin"],
  ["EventSource", "a connection to another origin"],
  ["sendBeacon", "a request outside the pinned fetch"],
  ["Audio", "a request to any URL"],
  ["Worker", "loads code"],
  ["SharedWorker", "loads code"],
  ["globalThis", "reaches the global object by another name"],
  ["self", "reaches the global object by another name"],
  ["constructor", "reaches Function through a prototype"],
  ["__proto__", "rewrites a prototype"],
  ["defineProperty", "rewrites an object's behaviour"],
  ["setPrototypeOf", "rewrites a prototype"],
  ["getOwnPropertyDescriptor", "reaches a function by a string key"],
  ["Reflect", "reaches a property by a string key"],
  ["Proxy", "intercepts property access"],
  ["pushState", "changes the address to any URL"],
  ["navigation", "the Navigation API: goes to any URL"],
  ["navigate", "goes to any URL"],
  ["assign", "location.assign on a location reached another way"],
];

export const FORBIDDEN_MEMBERS: [string, string][] = [
  ["href", "a URL outside attr()"],
  ["src", "a URL outside attr()"],
  ["action", "a URL outside attr()"],
  ["formAction", "a URL outside attr()"],
  ["hostname", "a URL part outside attr()"],
  ["host", "a URL part outside attr()"],
  ["protocol", "a URL part outside attr()"],
  ["ping", "a URL outside attr()"],
  ["attributes", "an attribute's value can be set outside attr()"],
  ["write", "parses a string as markup"],
  ["document", "reaches a document from an object"],
  ["window", "reaches a window from an object"],
  ["ownerDocument", "reaches the document from a node"],
  ["getRootNode", "reaches the document from a node"],
  ["defaultView", "reaches the window from a document"],
  ["contentWindow", "reaches another window"],
  ["contentDocument", "reaches another document"],
  ["opener", "reaches another window"],
  ["top", "reaches another window"],
  ["frames", "reaches another window"],
  ["view", "reaches the window from an event"],
  ["composedPath", "lists the window among an event's targets"],
  ["srcElement", "an event's target, which may be the window"],
  ["source", "a message event's sending window"],
];

export const PIN_WORDS: string[] = ["setAttribute", "createElement", "createElementNS", "className", "ATTRS", "TAGS", "execCommand", "location", "history", "replaceState", "localStorage", "sessionStorage", "removeAttribute", "style", "setProperty"];

export const ALLOWED_TAGS: string[] = ["a", "bdi", "button", "code", "dd", "details", "dialog", "div", "dl", "dt", "em", "h2", "h3", "h4", "input", "label", "li", "ol", "option", "p", "pre", "section", "select", "small", "span", "strong", "summary", "table", "tbody", "td", "th", "thead", "time", "tr", "ul", "svg", "g", "line", "circle", "rect", "path", "polyline", "text", "title"];

export const ALLOWED_ATTRS: string[] = ["class", "id", "type", "role", "tabindex", "for", "value", "href", "rel", "download", "scope", "title", "hidden", "viewBox", "width", "height", "x", "y", "x1", "x2", "y1", "y2", "cx", "cy", "r", "d", "points", "text-anchor", "transform", "visibility"];

export const WINDOW_NAMES: string[] = ["window", "self", "globalThis", "parent", "top", "frames", "opener", "frameElement", "length", "closed", "name", "status", "origin", "event", "external", "navigation", "clientInformation", "chrome", "document", "location", "history", "navigator", "localStorage", "sessionStorage", "indexedDB", "caches", "cookieStore", "crypto", "performance", "screen", "visualViewport", "customElements", "speechSynthesis", "trustedTypes", "scheduler", "launchQueue", "documentPictureInPicture", "sharedStorage", "fence", "styleMedia", "console", "locationbar", "menubar", "personalbar", "scrollbars", "statusbar", "toolbar", "innerWidth", "innerHeight", "outerWidth", "outerHeight", "scrollX", "scrollY", "pageXOffset", "pageYOffset", "screenX", "screenY", "screenLeft", "screenTop", "devicePixelRatio", "isSecureContext", "crossOriginIsolated", "originAgentCluster", "credentialless", "defaultStatus", "offscreenBuffering", "alert", "confirm", "prompt", "print", "open", "close", "stop", "focus", "blur", "postMessage", "requestAnimationFrame", "cancelAnimationFrame", "requestIdleCallback", "cancelIdleCallback", "getComputedStyle", "getSelection", "matchMedia", "moveBy", "moveTo", "resizeBy", "resizeTo", "scroll", "scrollBy", "scrollTo", "find", "queueMicrotask", "setTimeout", "clearTimeout", "setInterval", "clearInterval", "atob", "btoa", "fetch", "createImageBitmap", "structuredClone", "reportError", "showOpenFilePicker", "showSaveFilePicker", "showDirectoryPicker", "getScreenDetails", "queryLocalFonts", "webkitRequestAnimationFrame", "webkitCancelAnimationFrame", "eval", "escape", "unescape", "isFinite", "isNaN", "parseFloat", "parseInt", "decodeURI", "decodeURIComponent", "encodeURI", "encodeURIComponent"];

export const KEYWORDS: string[] = ["break", "case", "catch", "const", "continue", "default", "delete", "do", "else", "false", "finally", "for", "function", "if", "in", "instanceof", "let", "new", "null", "of", "return", "switch", "throw", "true", "try", "typeof", "var", "void", "while", "arguments", "undefined", "NaN", "Infinity"];

/** A global and the member paths a script may reach from it: `""` the global itself (a call,
 * `typeof`, a test), `"a.b"` exactly that path (read or called), `"a.b ="` that path assigned,
 * `"*"` any path. */
export type Global = readonly [string, readonly string[]];

/** Globals every script may use. */
export const BASE: readonly Global[] = [
  ["Object", ["freeze", "create", "keys", "prototype.hasOwnProperty.call"]],
  ["Array", ["isArray", "prototype.forEach.call"]],
  ["JSON", ["parse"]],
  ["Math", ["*"]],
  ["Number", ["", "isInteger"]],
  ["String", [""]],
  ["Date", ["", "now", "parse"]],
  ["Error", [""]],
  ["isFinite", [""]],
  ["isNaN", [""]],
  ["encodeURIComponent", [""]],
  ["decodeURIComponent", [""]],
];

/** Whether `w` names a property of the window: WINDOW_NAMES, an `on…` event handler, or an
 * upper-case name that is not a script's own constant. */
export function isWindowName(w: string): boolean {
  const constant = [...Buffer.from(w)].every((b) => (b >= 65 && b <= 90) || (b >= 48 && b <= 57) || b === 95);
  const handler = Buffer.byteLength(w) > 2 && w.startsWith("on") && [...Buffer.from(w).subarray(2)].every((b) => b >= 97 && b <= 122);
  const first = Buffer.from(w)[0];
  return WINDOW_NAMES.includes(w) || handler || (first !== undefined && first >= 65 && first <= 90 && !constant);
}

/** What one shipped script may do. `pins` is `[word, exact text, count | null]`. */
export type Expect = {
  name: string;
  globals: readonly Global[];
  pins: readonly (readonly [string, string, number | null])[];
  guards: readonly string[];
  lines: readonly (readonly [string, number])[];
  fetches: readonly string[];
  tables: boolean;
  dataMaps: readonly string[];
  consts: readonly string[];
};

/** The pins and guards of the DOM helpers `el`/`attr` (shared by research.js and enhance.js). */
const HELPER_GUARDS: readonly string[] = [
  "var ATTRS = Object.freeze({",
  "var TAGS = Object.freeze({",
  "if (!has(ATTRS, key)) throw",
  'if (key === "href") {',
  "value = safeUrl(value);",
  "if (!has(TAGS, tag)) throw",
  "if (!/^[a-z][a-z0-9 -]*$/.test(cls)) throw",
];

export const RESEARCH_JS: Expect = {
  name: "research.js",
  globals: [
    ["document", ["getElementById", "body.getAttribute", "body.appendChild", "createElement", "createElementNS", "createTextNode"]],
    ["window", ["innerWidth", "addEventListener", "matchMedia"]],
    ["matchMedia", [""]],
    ["setTimeout", [""]],
    ["clearTimeout", [""]],
    ["fetch", [""]],
  ],
  pins: [
    ["setAttribute", "e.setAttribute(key, value)", 1],
    ["createElement", "document.createElement(tag)", 1],
    ["createElementNS", "document.createElementNS(SVG, tag)", 1],
    ["className", "e.className = cls", 1],
    ["ATTRS", "has(ATTRS, key)", 1],
    ["TAGS", "has(TAGS, tag)", 2],
    ["removeAttribute", 'n.removeAttribute("aria-current")', 1],
    ["removeAttribute", 'dialog.removeAttribute("open")', 1],
  ],
  guards: HELPER_GUARDS,
  lines: [
    [String.raw`var ROOT = /^(\.\.\/)*$/.test(root) ? root : "";`, 1],
    [String.raw`if (u.indexOf("https://github.com/") === 0) return /^https:\/\/github\.com\/[A-Za-z0-9._~\/-]*$/.test(u) ? u : null;`, 1],
    [String.raw`var up = /^(\.\.\/)*/.exec(u)[0];`, 1],
    [String.raw`return /^[A-Za-z0-9_-][A-Za-z0-9._-]*(\/[A-Za-z0-9_-][A-Za-z0-9._-]*)*$/.test(rest) ? u : null;`, 1],
    [String.raw`if (!/^[a-z][a-z0-9 -]*$/.test(cls)) throw new Error("class not allowed");`, 1],
    [String.raw`return t.replace(/-/g, "−");`, 1],
    [String.raw`var raw = (hi - lo) / n, mag = Math.pow(10, Math.floor(Math.log(raw) / Math.LN10));`, 1],
    [String.raw`for (var t = Math.ceil(lo / step - 1e-9) * step; t <= hi + step * 1e-9 && out.length < 50; t += step) out.push(Math.abs(t) < step * 1e-9 ? 0 : t);`, 1],
    [String.raw`function X(v) { return m.l + (v - xe[0]) / (xe[1] - xe[0]) * (W - m.l - m.r); }`, 1],
    [String.raw`function Y(v) { return H - m.b - (v - ye[0]) / (ye[1] - ye[0]) * (H - m.t - m.b); }`, 1],
    [String.raw`return /^diffs\/[A-Za-z0-9._-]+\/[A-Za-z0-9._-]+\.patch$/.test(p) && p.indexOf("..") < 0 ? p : null;`, 1],
    [String.raw`text.replace(/\n$/, "").split("\n").forEach(function (line) {`, 1],
    [String.raw`if (/^diff --git /.test(line)) {`, 1],
    [String.raw`var m = /^diff --git a\/(.*) b\/(.*)$/.exec(line);`, 1],
    [String.raw`if (/^(--- |\+\+\+ |index )/.test(line)) return; // the file header says it`, 1],
    [String.raw`if (/^(new file|deleted file|similarity|rename |old mode|new mode|Binary )/.test(line) || line.charAt(0) === "[") cls += " dl-meta";`, 1],
  ],
  fetches: ["fetch(ROOT + diffPath(path))"],
  tables: true,
  dataMaps: ["R", "slots", "out", "kids", "seen"],
  consts: ["ROOT"],
};

/** The one legacy redirect: to the target `CB.legacyTarget` checked, on the same line. */
export const LEGACY_REDIRECT = "var legacy = CB.legacyTarget(location.hash, slugs); if (legacy !== null) location.replace(legacy);";
export const THEME_GET = 'localStorage.getItem("cb-theme")';
export const THEME_SET = 'localStorage.setItem("cb-theme", t)';
export const COPY_FALLBACK = 'document.execCommand("copy")';
/** The system theme: `<html>` loses its `data-theme`. */
export const THEME_SYSTEM = 'html.removeAttribute("data-theme")';
/** A click outside or Escape closes the header's menu: only its `open` goes. */
export const MENU_CLOSE = 'm.removeAttribute("open")';
/** The one inline style: a hub window dragged by its title bar takes its offset as two custom
 * properties (`--wx`, `--wy`), each a whole number of pixels from `CB.winClamp`. */
export const WIN_MOVE =
  'w.style.setProperty("--wx", (wx = CB.winClamp(x, lx, hx)) + "px"); w.style.setProperty("--wy", (wy = CB.winClamp(y, ly, hy)) + "px");';

export const ENHANCE_JS: Expect = {
  name: "enhance.js",
  globals: [
    ["CB", ["", "relTime", "legacyTarget", "safeGithubUrl", "prUrl", "prsFor", "winNext", "winClamp"]],
    ["document", ["getElementById", "body.getAttribute", "documentElement", "querySelector", "querySelectorAll", "createElement", "createTextNode", "createRange", "execCommand", "addEventListener"]],
    ["window", ["addEventListener", "getSelection"]],
    ["matchMedia", [""]],
    ["location", ["hash", "replace"]],
    ["localStorage", ["getItem", "setItem"]],
    ["navigator", ["clipboard", "clipboard.writeText"]],
    ["setTimeout", [""]],
    ["clearTimeout", [""]],
    ["fetch", [""]],
  ],
  pins: [
    ["setAttribute", "e.setAttribute(key, value)", 1],
    ["createElement", "document.createElement(tag)", 1],
    ["className", "e.className = cls", 1],
    ["ATTRS", "has(ATTRS, key)", 1],
    ["TAGS", "has(TAGS, tag)", 1],
    ["location", "location.hash", null],
    ["location", LEGACY_REDIRECT, 1],
    ["localStorage", THEME_GET, 1],
    ["localStorage", THEME_SET, 1],
    ["execCommand", COPY_FALLBACK, 1],
    ["removeAttribute", THEME_SYSTEM, 1],
    ["removeAttribute", MENU_CLOSE, 1],
    ["style", WIN_MOVE, 1],
    ["setProperty", WIN_MOVE, 1],
  ],
  guards: HELPER_GUARDS,
  lines: [
    [String.raw`var ROOT = /^(\.\.\/)*$/.test(root) ? root : "";`, 1],
    [String.raw`if (!/^[a-z][a-z0-9 -]*$/.test(cls)) throw new Error("class not allowed");`, 1],
    [String.raw`var m = /^([a-z0-9-]+)\/index\.html$/.exec(a.getAttribute("href") || "");`, 1],
    [String.raw`if (!/^[a-z0-9-]+$/.test(slug) || typeof fetch !== "function") return;`, 1],
  ],
  fetches: ['fetch(ROOT + "state.json", { cache: "no-store" })'],
  tables: true,
  dataMaps: [],
  consts: ["ROOT"],
};

export const LIB_JS: Expect = {
  name: "lib.js",
  globals: [
    ["module", ["", "exports", "exports ="]],
    ["window", ["CB ="]],
  ],
  pins: [],
  guards: ["var CB = Object.freeze({"],
  lines: [
    [String.raw`var SLUG = /^[a-z0-9](?:[a-z0-9-]{0,62}[a-z0-9])?$/;`, 1],
    [String.raw`var REPO = /^[A-Za-z0-9-]{1,39}\/(?!\.\.?$)[A-Za-z0-9._-]{1,100}$/;`, 1],
    [String.raw`if (typeof iso !== "string" || !/^\d{4}-\d\d-\d\dT/.test(iso)) return "";`, 1],
    [String.raw`var s = (nowMs - t) / 1000;`, 1],
    [String.raw`var min = Math.round(s / 60), hours = Math.round(s / 3600), days = Math.round(s / 86400);`, 1],
    [String.raw`return typeof u === "string" && /^https:\/\/github\.com\/[A-Za-z0-9._~\/-]*$/.test(u) ? u : null;`, 1],
    [String.raw`return /^[1-9][0-9]{0,9}$/.test(String(n)) ? head + n : null;`, 1],
  ],
  fetches: [],
  tables: false,
  dataMaps: [],
  consts: ["CB"],
};

/** Every shipped script with its row, in the Rust's order. */
export const SCRIPTS: readonly Expect[] = [RESEARCH_JS, ENHANCE_JS, LIB_JS];

const WHOLE = -1;
const SVG_NS = "http://www.w3.org/2000/svg";

// ---- Rust-shaped helpers --------------------------------------------------------------------

/** Rust's `{:?}` on a str (the common cases). */
function dbg(s: string): string {
  let o = '"';
  for (const c of s) {
    const n = c.codePointAt(0)!;
    if (c === '"') o += '\\"';
    else if (c === "\\") o += "\\\\";
    else if (c === "\n") o += "\\n";
    else if (c === "\r") o += "\\r";
    else if (c === "\t") o += "\\t";
    else if (c === "\0") o += "\\0";
    else if (n < 0x20 || n === 0x7f || (n >= 0x80 && n < 0xa0) || n === 0x2028 || n === 0x2029) o += `\\u{${n.toString(16)}}`;
    else o += c;
  }
  return o + '"';
}
const dbgList = (l: readonly string[]): string => "[" + l.map(dbg).join(", ") + "]";

const isIdent = (b: number): boolean => (b >= 48 && b <= 57) || (b >= 65 && b <= 90) || (b >= 97 && b <= 122) || b === 95 || b === 36;
const isDigit = (b: number): boolean => b >= 48 && b <= 57;
/** `u8::is_ascii_whitespace`: space, \t, \n, form feed, \r (not VT). */
const isWs = (b: number): boolean => b === 32 || b === 9 || b === 10 || b === 12 || b === 13;
const lat = (v: Uint8Array, a: number, b: number): string => Buffer.from(v.buffer, v.byteOffset + a, Math.max(0, b - a)).toString("latin1");

/** Whether a pinned text found at `at` starts there: not inside a longer name nor as a member of
 * something else. */
function pinStartsAt(plain: string, at: number): boolean {
  if (at === 0) return true;
  const c = plain.charCodeAt(at - 1);
  return !(isIdent(c) || c === 46);
}

/** Non-overlapping match starts, as Rust's `match_indices`. */
function matchIndices(hay: string, pat: string): number[] {
  const out: number[] = [];
  if (pat === "") return out;
  for (let i = hay.indexOf(pat); i >= 0; i = hay.indexOf(pat, i + pat.length)) out.push(i);
  return out;
}

export type Problem = [at: number | null, rule: string, msg: string];
export type Lexed = {
  plain: Uint8Array;
  blank: Uint8Array;
  literals: [number, string][];
  /** How many times each of the row's pinned lines appears. */
  lineCounts: number[];
  problems: Problem[];
};

/** Lexes `src` line by line. A line whose text (leading spaces and tabs trimmed) is one of
 * `pinned` is read as a unit, its regular expressions found by a simple rule that only has to be
 * right for that exact, reviewed text; it must end in code. On every other line a `/` that does not
 * open a comment is refused. */
export function lex(src: string, pinned: readonly (readonly [string, number])[]): Lexed {
  const s = new Uint8Array(Buffer.from(src, "utf8"));
  const lx: Lexed = { plain: s.slice(), blank: s.slice(), literals: [], lineCounts: pinned.map(() => 0), problems: [] };
  let at = 0;
  for (const c of src) {
    if (c === "\u2028" || c === "\u2029" || c === "\r") {
      const shown = c === "\r" ? "'\\r'" : `'\\u{${c.codePointAt(0)!.toString(16)}}'`;
      lx.problems.push([at, R_LINE, `${shown}: a line terminator this lexer does not treat as one`]);
    }
    at += Buffer.byteLength(c);
  }
  const st = { inBlock: false };
  let start = 0;
  for (;;) {
    let end = s.indexOf(10, start);
    const last = end < 0;
    if (last) end = s.length;
    // Only the white space this lexer allows in code.
    let from = start;
    while (from < end && (s[from] === 32 || s[from] === 9)) from++;
    const body = lat(s, from, end);
    const k = st.inBlock ? -1 : pinned.findIndex(([t]) => Buffer.from(t, "utf8").toString("latin1") === body);
    if (k >= 0) {
      lx.lineCounts[k]!++;
      if (lexLine(s, lx, from, end, true, st) || st.inBlock) {
        lx.problems.push([from, R_PINNED_LINE, "a pinned line that does not end in code"]);
        st.inBlock = false;
      }
    } else {
      lexLine(s, lx, start, end, false, st);
    }
    if (last) break;
    start = end + 1;
  }
  if (st.inBlock) lx.problems.push([null, R_UNTERMINATED, "an unterminated comment"]);
  return lx;
}

/** Lexes `s[from..to]`, one line, starting inside a block comment if `st.inBlock` (and leaving it
 * set if the line ends inside one). Returns whether the line ended inside a string or regular
 * expression. */
function lexLine(s: Uint8Array, lx: Lexed, from: number, to: number, pinned: boolean, st: { inBlock: boolean }): boolean {
  const wipe = (v: Uint8Array, a: number, b: number) => v.fill(32, a, Math.min(b, v.length));
  // `<!--` and `-->` open a comment in a classic script (Annex B): refused in code and comments.
  const htmlComment = (a: number, b: number) => {
    for (let n = 0; n < b - a; n++) {
      const t = lat(s, a + n, b);
      if (t.startsWith("<!--") || t.startsWith("-->")) {
        lx.problems.push([a + n, R_HTML_COMMENT, "`<!--` or `-->`, which JavaScript reads as the start of a comment"]);
        return;
      }
    }
  };
  const find = (a: number, pat: string): number | null => {
    for (let n = a; n < to; n++) if (lat(s, n, to).startsWith(pat)) return n;
    return null;
  };
  let i = from;
  if (st.inBlock) {
    const n = find(i, "*/");
    if (n !== null) {
      htmlComment(i, n);
      wipe(lx.plain, i, n + 2);
      wipe(lx.blank, i, n + 2);
      st.inBlock = false;
      i = n + 2;
    } else {
      htmlComment(i, to);
      wipe(lx.plain, i, to);
      wipe(lx.blank, i, to);
      return false;
    }
  }
  while (i < to) {
    const c = s[i]!;
    const next = i + 1 < to ? s[i + 1] : undefined;
    if (c === 47 && next === 47) {
      htmlComment(i, to);
      wipe(lx.plain, i, to);
      wipe(lx.blank, i, to);
      return false;
    } else if (c === 47 && next === 42) {
      const n = find(i + 2, "*/");
      if (n !== null) {
        htmlComment(i, n);
        wipe(lx.plain, i, n + 2);
        wipe(lx.blank, i, n + 2);
        i = n + 2;
      } else {
        htmlComment(i, to);
        wipe(lx.plain, i, to);
        wipe(lx.blank, i, to);
        st.inBlock = true;
        return false;
      }
    } else if (c === 47 && !pinned) {
      lx.problems.push([i, R_SLASH, "a `/` outside a string or comment, on a line that is not one of this script's pinned lines"]);
      i += 1;
    } else if (c === 47) {
      let code = lat(lx.blank, from, i);
      let e0 = code.length;
      while (e0 > 0 && isWs(code.charCodeAt(e0 - 1))) e0--;
      code = code.slice(0, e0);
      const afterWord = (w: string) => code.endsWith(w) && (code.length === w.length || !isIdent(code.charCodeAt(code.length - w.length - 1)));
      const regex = code.length === 0 || "(,=:[!&|?{;".includes(code[code.length - 1]!) || afterWord("return");
      if (!regex) {
        i += 1;
        continue;
      }
      let j = i + 1;
      let cls = false;
      for (;;) {
        const b = j < to ? s[j] : undefined;
        if (b === undefined) return true;
        if (b === 92) j += 1;
        else if (b === 91) cls = true;
        else if (b === 93) cls = false;
        else if (b === 47 && !cls) break;
        j += 1;
      }
      let e = j + 1;
      while (e < to && isIdent(s[e]!)) e++;
      lx.literals.push([i, Buffer.from(s.subarray(i + 1, j)).toString("utf8")]);
      wipe(lx.blank, i + 1, e);
      i = e;
    } else if (c === 34 || c === 39 || c === 96) {
      const q = c;
      if (q === 96) lx.problems.push([i, R_TEMPLATE, "a template literal"]);
      let j = i + 1;
      while (j < to && s[j] !== q) {
        if (s[j] === 92) {
          const nx = j + 1 < to ? s[j + 1] : undefined;
          if (!(nx === undefined || nx === 34 || nx === 39 || nx === 92 || nx === 110)) {
            lx.problems.push([j, R_ESCAPE, 'a string escape other than \\" \\\' \\\\ \\n (the literal checks read the text as written)']);
          }
          j += 2;
        } else {
          j += 1;
        }
      }
      if (j >= to) {
        lx.problems.push([i, R_UNTERMINATED, "a string that does not end on its line (or ends in a line continuation)"]);
        j = to;
      }
      lx.literals.push([i, Buffer.from(s.subarray(i + 1, j)).toString("utf8")]);
      wipe(lx.blank, i + 1, j);
      if (j === to) return true;
      i = j + 1;
    } else if (c === 35) {
      // A hashbang or a private name: neither is in the scripts, and a hashbang would hide its line.
      lx.problems.push([i, R_HASH, "a `#` outside a string or comment (a hashbang or a private name)"]);
      i += 1;
    } else if (c === 9 || (c >= 32 && c <= 126)) {
      if (c === 60 || c === 45) htmlComment(i, Math.min(i + 4, to));
      i += 1;
    } else {
      lx.problems.push([i, R_CHAR, "a character other than printable ASCII or a tab outside a string or comment"]);
      // The rest of a UTF-8 character.
      i += 1;
      while (i < to && (s[i]! & 0xc0) === 0x80) i++;
    }
  }
  return false;
}

/** Each identifier in `code`: [start, end]. */
function identifiers(code: Uint8Array): [number, number][] {
  const out: [number, number][] = [];
  let i = 0;
  while (i < code.length) {
    if (isIdent(code[i]!) && (i === 0 || !isIdent(code[i - 1]!))) {
      let end = i;
      while (end < code.length && isIdent(code[end]!)) end++;
      if (!isDigit(code[i]!)) out.push([i, end]);
      i = end;
    } else {
      i += 1;
    }
  }
  return out;
}

/** The next non-space byte at or after `i`, and its index. */
function nextByte(code: Uint8Array, i: number): [number, number] | null {
  for (let n = Math.min(i, code.length); n < code.length; n++) if (!isWs(code[n]!)) return [n, code[n]!];
  return null;
}

/** The last non-space byte before `i`. */
function prevByte(code: Uint8Array, i: number): number | null {
  for (let n = i - 1; n >= 0; n--) if (!isWs(code[n]!)) return code[n]!;
  return null;
}

/** The identifier ending just before `i` (spaces skipped), if any. */
function prevWord(code: Uint8Array, i: number): string {
  let end = 0;
  for (let n = i - 1; n >= 0; n--)
    if (!isWs(code[n]!)) {
      end = n + 1;
      break;
    }
  let start = 0;
  for (let n = end - 1; n >= 0; n--)
    if (!isIdent(code[n]!)) {
      start = n + 1;
      break;
    }
  return lat(code, start, end);
}

/** Whether the code at `i` (spaces skipped) assigns: `=` (not `==`/`=>`), `op=`, `++`, `--`. */
function assignsAt(code: Uint8Array, i: number): boolean {
  const nb = nextByte(code, i);
  if (nb === null) return false;
  const [j, c] = nb;
  const d = code[j + 1];
  if (c === 61) return !(d === 61 || d === 62);
  if ((c === 43 || c === 45) && d === c) return true;
  if (c === 43 || c === 45 || c === 42 || c === 47 || c === 37 || c === 38 || c === 124 || c === 94) {
    return d === 61 || (d === c && code[j + 2] === 61);
  }
  return false;
}

/** The member path after an identifier ending at `b` (`.a.b`, spaces allowed), and where it ends. */
function memberPath(code: Uint8Array, b: number): [string, number] {
  let path = "";
  let at = b;
  for (;;) {
    const dot = nextByte(code, at);
    if (dot === null || dot[1] !== 46) break;
    const nx = nextByte(code, dot[0] + 1);
    if (nx === null) break;
    const [s, c] = nx;
    if (!isIdent(c) || isDigit(c)) break;
    let e = s;
    while (e < code.length && isIdent(code[e]!)) e++;
    if (path !== "") path += ".";
    path += lat(code, s, e);
    at = e;
  }
  return [path, at];
}

/** Every name the script declares (`var`/`let`/`const`, function names and parameters, `catch`
 * bindings), with where. Scope is ignored. */
function declared(code: Uint8Array): [number, string][] {
  const ids = identifiers(code);
  const out: [number, string][] = [];
  ids.forEach(([a, b], n) => {
    const w = lat(code, a, b);
    if (w === "var" || w === "let" || w === "const") {
      // Names at depth 0 after the keyword or a comma, up to `;` or a closing bracket.
      let depth = 0;
      let expect = true;
      let i = b;
      while (i < code.length) {
        const c = code[i]!;
        if (c === 40 || c === 91 || c === 123) depth += 1;
        else if (c === 41 || c === 93 || c === 125) {
          depth -= 1;
          if (depth < 0) break;
        } else if (c === 59 && depth === 0) break;
        else if (c === 44 && depth === 0) expect = true;
        else if (isIdent(c) && expect && depth === 0) {
          let e = i;
          while (e < code.length && isIdent(code[e]!)) e++;
          out.push([i, lat(code, i, e)]);
          expect = false;
          i = e;
          continue;
        } else if (!isWs(c) && depth === 0) expect = false;
        i += 1;
      }
    } else if ((w === "function" || w === "catch") && prevByte(code, a) !== 46) {
      const nx = ids[n + 1];
      if (nx !== undefined && w === "function") {
        const [s, e] = nx;
        let allWs = true;
        for (let k = b; k < s; k++) if (!isWs(code[k]!)) allWs = false;
        if (allWs) out.push([s, lat(code, s, e)]);
      }
      const open = code.indexOf(40, b);
      if (open < 0) return;
      const c0 = code.indexOf(41, open);
      const close = c0 < 0 ? code.length : c0;
      for (const [s, e] of ids) {
        if (s > open && s < close) {
          const p = prevByte(code, s);
          if (p === 40 || p === 44) out.push([s, lat(code, s, e)]);
        }
      }
    }
  });
  return out;
}

/** The names in `var <table> = Object.freeze({ … });`, unquoted. */
export function tableNames(plain: string, table: string): string[] | null {
  const head = `var ${table} = Object.freeze({`;
  const at = plain.indexOf(head);
  if (at < 0) return null;
  const start = at + head.length;
  const e = plain.slice(start).indexOf("})");
  if (e < 0) return null;
  const end = start + e;
  return plain
    .slice(start, end)
    .split(",")
    .map((kv) => kv.split(":")[0]!.trim().replace(/^"+|"+$/g, ""))
    .filter((k) => k !== "");
}

/** Every problem with shipped script `src` against its row `x`; empty when clean. */
export function scan(src: string, x: Expect): string[] {
  const lexed = lex(src, x.lines);
  const code = lexed.blank;
  const plain = Buffer.from(lexed.plain).toString("latin1");
  const srcBytes = Buffer.from(src, "utf8");
  const lineOf = (at: number): number => {
    let n = 0;
    for (let k = 0; k < Math.min(at, srcBytes.length); k++) if (srcBytes[k] === 10) n++;
    return n + 1;
  };
  const out: string[] = [];
  const bad = (at: number, rule: string, msg: string) => {
    const place = at === WHOLE ? "" : `${lineOf(at)}:`;
    out.push(`${x.name}:${place} [${rule}] ${msg}`);
  };
  for (const [at, rule, msg] of lexed.problems) bad(at ?? WHOLE, rule, msg);
  x.lines.forEach(([text, n], k) => {
    if (lexed.lineCounts[k] !== n) bad(WHOLE, R_PINNED_LINE, `the pinned line ${dbg(text)} appears ${lexed.lineCounts[k]} times, not ${n}`);
  });
  for (let i = 0; i < code.length; i++) {
    if (code[i] === 92) bad(i, R_BACKSLASH, "a backslash outside a literal (an escaped identifier hides from the scan)");
  }

  const globals: readonly Global[] = [...BASE, ...x.globals];
  const decl = declared(code);
  // A window name is a global wherever it appears, declared or not.
  const local = (w: string) => !isWindowName(w) && decl.some(([, d]) => d === w);
  for (const [at, name] of decl) {
    if (isWindowName(name) || globals.some(([g]) => g === name)) {
      bad(at, R_DECLARE, `declares ${dbg(name)}, the name of a global: a local may not stand in for it`);
    }
  }

  for (const [a, b] of identifiers(code)) {
    const word = lat(code, a, b);
    const dot = prevByte(code, a) === 46;
    const next = nextByte(code, b);
    const f = FORBIDDEN.find(([w]) => w === word);
    if (f) bad(a, R_WORD, `${dbg(word)} is refused as an identifier anywhere (variable, member or key): ${f[1]}`);
    if (dot) {
      const m = FORBIDDEN_MEMBERS.find(([w]) => w === word);
      if (m) bad(a, R_MEMBER, `.${word} is refused as a member of any object: ${m[1]}`);
      if (word.length > 2 && word.startsWith("on") && [...Buffer.from(word).subarray(2)].every((c) => c >= 97 && c <= 122)) {
        bad(a, R_MEMBER, `.${word} is an event handler property`);
      }
    }
    if (word === "open" && next !== null && next[1] === 40) bad(a, R_OPEN, "open( opens a window");
    if (word === "setTimeout" && !plain.slice(b).replace(/^[ \t\n\v\f\r]+/, "").startsWith("(function")) {
      bad(a, R_TIMER, "setTimeout's first argument must be a function");
    }
    if (word === "fetch") {
      const ok = x.fetches.some((fe) => plain.startsWith(fe, a)) || plain.slice(0, a).endsWith("typeof ");
      if (!ok) bad(a, R_FETCH, `fetch only as ${dbgList(x.fetches)}`);
    }
    if (word === "querySelector" || word === "querySelectorAll") {
      const rest = plain.slice(b);
      let literal: string | null = null;
      if (rest.startsWith('("')) {
        const r = rest.slice(2);
        const q = r.indexOf('"');
        if (q >= 0) literal = r.slice(q + 1);
      }
      if (!(literal !== null && literal.startsWith(")"))) bad(a, R_SELECTOR, `${word} takes one string literal`);
    }
    if (PIN_WORDS.includes(word)) {
      // Inside one of the word's pinned texts, at any of the places the text holds it.
      const atPin = x.pins
        .filter(([w]) => w === word)
        .some(([, pin]) =>
          matchIndices(pin, word).some((i) => {
            const k = i + word.length;
            return plain.slice(0, b).endsWith(pin.slice(0, k)) && plain.slice(b).startsWith(pin.slice(k)) && pinStartsAt(plain, b - k);
          }),
        );
      const isDefinition = x.tables && (word === "ATTRS" || word === "TAGS") && plain.slice(0, a).endsWith("var ");
      if (!atPin && !isDefinition) {
        const pins = x.pins.filter(([w]) => w === word).map((p) => p[1]);
        bad(a, R_PIN, `${word} only as ${dbgList(pins)}`);
      }
    }
    if (x.consts.includes(word) && !dot && assignsAt(code, b) && !plain.slice(0, a).endsWith("var ")) {
      bad(a, R_CONST, `${word} is assigned only by its var`);
    }
    // The global allow-list.
    const key = next !== null && next[1] === 58 && (prevByte(code, a) === 123 || prevByte(code, a) === 44);
    if (dot || key || KEYWORDS.includes(word) || local(word)) continue;
    const [path, end] = memberPath(code, b);
    const g = globals.find(([n]) => n === word);
    if (!g) {
      bad(a, R_GLOBAL, `the global ${dbg(word)} is not on this script's list`);
      continue;
    }
    const paths = g[1];
    const assigned = assignsAt(code, end);
    const ok = paths.some((p) => (p.endsWith(" =") ? assigned && p.slice(0, -2) === path : !assigned && (p === "*" || p === path)));
    if (!ok) {
      const what = path === "" ? word : `${word}.${path}`;
      bad(a, R_GLOBAL, `${what} ${assigned ? "assigned" : "used"}: only ${dbgList(paths)}`);
    }
  }
  for (const [word, pin, n] of x.pins) {
    const found = matchIndices(plain, pin).filter((i) => pinStartsAt(plain, i)).length;
    if (n !== null && found !== n) bad(WHOLE, R_PIN, `${dbg(pin)} appears ${found} times, not ${n}: ${word} is pinned`);
  }
  for (const g of x.guards) {
    if (!plain.includes(g)) bad(WHOLE, R_GUARD, `a helper lacks its guard ${dbg(g)}`);
  }
  // Brackets: no quoted key, no call through a computed member, no assignment to a computed member
  // of anything but the plain maps.
  for (let i = 0; i < code.length; i++) {
    const c = code[i]!;
    if (c === 91) {
      const p = prevByte(code, i);
      const member = p !== null && (isIdent(p) || p === 41 || p === 93);
      const keyword = ["return", "typeof", "case", "in", "of"].includes(prevWord(code, i));
      const nx = nextByte(code, i + 1);
      if (member && !keyword && nx !== null && (nx[1] === 34 || nx[1] === 39)) bad(i, R_BRACKET, "a member read with a quoted key");
    }
    if (c === 93) {
      const after = nextByte(code, i + 1);
      if (after !== null && after[1] === 40) bad(i, R_BRACKET, "a call through a computed member");
      if (assignsAt(code, i + 1)) {
        // The object: the identifier before the matching '['.
        let depth = 0;
        let k = i;
        while (k > 0) {
          k -= 1;
          if (code[k] === 93) depth += 1;
          else if (code[k] === 91 && depth === 0) break;
          else if (code[k] === 91) depth -= 1;
        }
        const obj = prevWord(code, k);
        let end = 0;
        for (let n = k - 1; n >= 0; n--)
          if (!isWs(code[n]!)) {
            end = n + 1;
            break;
          }
        const start = end - obj.length;
        const plainObject = start === 0 || code[start - 1] !== 46;
        if (!(plainObject && x.dataMaps.includes(obj))) bad(i, R_BRACKET, `an assignment to ${obj}[…]`);
      }
    }
  }
  if (x.tables) {
    for (const [table, allowed] of [["ATTRS", ALLOWED_ATTRS], ["TAGS", ALLOWED_TAGS]] as const) {
      const names = tableNames(plain, table);
      if (names === null) {
        bad(WHOLE, R_TABLE, `no \`var ${table} = Object.freeze({ … });\` table`);
      } else {
        for (const n of names) {
          const prefixed = table === "ATTRS" && (n.startsWith("aria-") || n.startsWith("data-"));
          if (!prefixed && !allowed.includes(n)) bad(WHOLE, R_TABLE, `${table} lists ${dbg(n)}`);
        }
      }
    }
  }
  for (const [at, lit] of lexed.literals) {
    const lower = lit.replace(/[A-Z]/g, (c) => c.toLowerCase());
    if (lower.includes("javascript:")) bad(at, R_LITERAL, `a javascript: literal ${dbg(lit)}`);
    if (lit.includes("http://") && lit !== SVG_NS) bad(at, R_LITERAL, `an http:// literal ${dbg(lit)}`);
    if (lit.includes("https://") && !lit.startsWith("https://github.com/")) {
      bad(at, R_LITERAL, `an https:// literal other than github.com: ${dbg(lit)}`);
    }
  }
  return out;
}
