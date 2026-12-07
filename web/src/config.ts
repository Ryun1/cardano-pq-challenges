// `site.toml` at the repo root (cb 0.6.3 pages/config.rs): the site's identity. Its values end up
// in page markup and CSS, so it is parsed strictly. Unlike cb, a missing or broken file fails the
// build and never falls back to defaults.
import { readFileSync } from "node:fs";
import { parseToml } from "./toml.ts";
import { isRepo, isLink, isExternal, parseRgb } from "./config-rules.ts";
import type { Rgb } from "./config-rules.ts";
import { rustFixed } from "./rustfmt.ts";
import { charCount, isInvisible, rustTrim } from "./text.ts";

export { isRepo, isLink, isExternal };
export type { Rgb };

export const FILE = "site.toml";
/** The page backgrounds the accents are checked against, as `style.css` sets them. */
export const PAPER_LIGHT = "#F7F7F5";
export const PAPER_DARK = "#0E1016";
export const SURFACE_LIGHT = "#FFFFFF";
export const SURFACE_DARK = "#161922";
/** The same two backgrounds under `theme = "aero"`. */
export const AERO_PAPER_LIGHT = "#EEF4FA";
export const AERO_PAPER_DARK = "#08121F";
export const AERO_SURFACE_LIGHT = "#FFFFFF";
export const AERO_SURFACE_DARK = "#0E1D33";
/** (light, dark) */
export const DEFAULT_ACCENT: readonly [string, string] = ["#0F6B7A", "#5CC3D1"];
/** WCAG AA for normal text. */
export const MIN_CONTRAST = 4.5;

const MAX_TITLE = 80;
const MAX_INTRO = 600;
const MAX_SETUP = 4;
const MAX_SETUP_LINE = 120;
const MAX_UPCOMING = 8;
const MAX_UPCOMING_TITLE = 120;
const MAX_ONE_LINE = 200;
const MAX_WHEN = 80;
const MAX_LINK = 200;
const LINK_PREFIX = "https://github.com/";
const MAX_HEADLINE = 120;
const WORDMARK = [4, 60] as const; // lines, columns

export type Theme = "plain" | "aero";

export type Upcoming = {
  slug: string;
  title: string;
  oneLine: string;
  /** Free text, e.g. "January 2027"; empty when unknown. */
  when: string;
  /** A `https://github.com/` URL. */
  link: string | null;
};

export type SiteConfig = {
  title: string;
  intro: string;
  /** `owner/name` on GitHub. */
  repo: string | null;
  /** Whether the repo can be linked to. */
  publicRepo: boolean;
  /** `#rrggbb`, lower-case. */
  accent: string;
  accentDark: string;
  /** Commands a participant runs first, one per line. */
  setup: string[];
  upcoming: Upcoming[];
  headline: string | null;
  /** Text art for the footer of every page. */
  wordmark: string | null;
  /** The join script, `scripts/[a-z0-9_-]+.sh`. */
  join: string | null;
  theme: Theme;
};

/** patch.rs `is_id`: `[a-z0-9][a-z0-9-]{2,62}` */
export function isId(s: string): boolean {
  return /^[a-z0-9][a-z0-9-]{2,62}$/.test(s);
}

/** `scripts/[a-z0-9_-]+\.sh` */
function isJoin(s: string): boolean {
  return /^scripts\/[a-z0-9_-]+\.sh$/.test(s);
}

const isControl = (c: number): boolean => c <= 0x1f || (c >= 0x7f && c <= 0x9f);

/** context.rs `display_text`: a display string's problem, if any. */
export function displayText(v: string, max: number, multiline: boolean, required: boolean): string | null {
  for (const ch of v) {
    const c = ch.codePointAt(0)!;
    if (isInvisible(c) && !(multiline && c === 0x0a)) {
      return `U+${c.toString(16).toUpperCase().padStart(4, "0")} is a control or bidi character`;
    }
  }
  if (required && rustTrim(v) === "") return "must not be empty";
  return charCount(v) > max ? `at most ${max} characters` : null;
}

/** Whether `c` may be drawn in text art. */
function artChar(c: number): boolean {
  return (c >= 0x20 && c <= 0x7e) || c === 0xb7 || c === 0xd7 || (c >= 0x2190 && c <= 0x21ff) || (c >= 0x2500 && c <= 0x25ff);
}

/** context.rs `art`: text art's problem, if any. */
export function art(v: string, lines: number, cols: number): string | null {
  if (rustTrim(v) === "") return "must not be empty";
  for (const ch of v) {
    const c = ch.codePointAt(0)!;
    if (!(c === 0x0a || artChar(c))) {
      return `U+${c.toString(16).toUpperCase().padStart(4, "0")} is not printable ASCII, ·, ×, an arrow, box drawing, a block or a geometric shape`;
    }
  }
  const ls = v.split("\n");
  if (ls[ls.length - 1] === "") ls.pop(); // Rust `lines()`
  if (ls.length > lines) return `at most ${lines} lines`;
  if (ls.some((l) => charCount(l) > cols)) return `at most ${cols} columns`;
  return null;
}

function text(p: string[], field: string, v: string, max: number, required: boolean): void {
  if (required && rustTrim(v) === "") p.push(`${field}: must not be empty`);
  if (charCount(v) > max) p.push(`${field}: at most ${max} characters`);
}

/** (light, dark) accents as colours. */
export function accents(cfg: SiteConfig): [Rgb, Rgb] {
  const or = (v: string, d: string): Rgb => parseRgb(v) ?? parseRgb(d) ?? [0, 0, 0];
  return [or(cfg.accent, DEFAULT_ACCENT[0]), or(cfg.accentDark, DEFAULT_ACCENT[1])];
}

function luminance([r, g, b]: Rgb): number {
  const lin = (c: number): number => {
    const x = c / 255;
    return x <= 0.03928 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
}

/** WCAG 2 contrast ratio of two #rrggbb colours (>= 1.0); null if either is not #rrggbb. */
export function contrast(a: string, b: string): number | null {
  const [ca, cb] = [parseRgb(a), parseRgb(b)];
  if (!ca || !cb) return null;
  const [la, lb] = [luminance(ca), luminance(cb)];
  const [hi, lo] = la >= lb ? [la, lb] : [lb, la];
  return (hi + 0.05) / (lo + 0.05);
}

/** An accent given in `site.toml`, lower-cased, or the default. */
function accent(p: string[], field: string, v: string | undefined, backgrounds: string[], dflt: string): string {
  if (v === undefined) return dflt.toLowerCase();
  for (const bg of backgrounds) {
    const r = contrast(v, bg);
    if (r === null) {
      p.push(`${field}: #rrggbb`);
      break;
    }
    if (r < MIN_CONTRAST) p.push(`${field}: contrast ${rustFixed(r, 2)}:1 on ${bg}, at least ${MIN_CONTRAST}:1`);
  }
  return v.toLowerCase();
}

// ---- the raw shape (serde `deny_unknown_fields`: unknown keys and wrong types are errors) ----

type Obj = Record<string, unknown>;
const SITE_KEYS = ["title", "intro", "repo", "public_repo", "accent", "accent_dark", "setup", "headline", "wordmark", "join", "theme"];
const UPCOMING_KEYS = ["slug", "title", "one_line", "when", "link"];

const typeName = (v: unknown): string =>
  Array.isArray(v) ? "sequence" : typeof v === "string" ? "string" : typeof v === "boolean" ? "boolean" : typeof v === "number" ? "integer" : "table";
const list = (names: string[]): string => names.map((n) => `\`${n}\``).join(", ");

class Shape extends Error {}

function checkKeys(o: Obj, allowed: string[], where: string): void {
  for (const k of Object.keys(o)) {
    if (!allowed.includes(k)) throw new Shape(`${where}unknown field \`${k}\`, expected one of ${list(allowed)}`);
  }
}

function str(o: Obj, k: string, where: string, required: true): string;
function str(o: Obj, k: string, where: string, required: false): string | undefined;
function str(o: Obj, k: string, where: string, required: boolean): string | undefined {
  const v = o[k];
  if (v === undefined) {
    if (required) throw new Shape(`${where}missing field \`${k}\``);
    return undefined;
  }
  if (typeof v !== "string") throw new Shape(`${where}${k}: invalid type: ${typeName(v)}, expected a string`);
  return v;
}

function isObj(v: unknown): v is Obj {
  return typeof v === "object" && v !== null && !Array.isArray(v);
}

type RawSite = {
  title: string;
  intro?: string;
  repo?: string;
  publicRepo?: boolean;
  accent?: string;
  accentDark?: string;
  setup?: string[];
  headline?: string;
  wordmark?: string;
  join?: string;
  theme?: string;
};
type RawUpcoming = { slug: string; title: string; oneLine: string; when?: string; link?: string };

function readShape(src: string): { site: RawSite; upcoming: RawUpcoming[] } {
  let root: Obj;
  try {
    root = parseToml(src);
  } catch (e) {
    throw new Shape((e as Error).message);
  }
  checkKeys(root, ["site", "upcoming"], "");
  if (root.site === undefined) throw new Shape("missing field `site`");
  if (!isObj(root.site)) throw new Shape(`site: invalid type: ${typeName(root.site)}, expected a table`);
  const o = root.site;
  checkKeys(o, SITE_KEYS, "site: ");
  const site: RawSite = { title: str(o, "title", "site: ", true) };
  for (const [k, f] of [
    ["intro", "intro"],
    ["repo", "repo"],
    ["accent", "accent"],
    ["accent_dark", "accentDark"],
    ["headline", "headline"],
    ["wordmark", "wordmark"],
    ["join", "join"],
    ["theme", "theme"],
  ] as const) {
    const v = str(o, k, "site: ", false);
    if (v !== undefined) site[f] = v;
  }
  if (o.public_repo !== undefined) {
    if (typeof o.public_repo !== "boolean") throw new Shape(`site: public_repo: invalid type: ${typeName(o.public_repo)}, expected a boolean`);
    site.publicRepo = o.public_repo;
  }
  if (o.setup !== undefined) {
    if (!Array.isArray(o.setup)) throw new Shape(`site: setup: invalid type: ${typeName(o.setup)}, expected a sequence`);
    site.setup = o.setup.map((x, i) => {
      if (typeof x !== "string") throw new Shape(`site: setup[${i}]: invalid type: ${typeName(x)}, expected a string`);
      return x;
    });
  }
  let rawUp: unknown = root.upcoming ?? [];
  if (!Array.isArray(rawUp)) throw new Shape(`upcoming: invalid type: ${typeName(rawUp)}, expected a sequence`);
  const upcoming = rawUp.map((u: unknown, i): RawUpcoming => {
    const w = `upcoming[${i}]: `;
    if (!isObj(u)) throw new Shape(`${w}invalid type: ${typeName(u)}, expected a table`);
    checkKeys(u, UPCOMING_KEYS, w);
    const r: RawUpcoming = {
      slug: str(u, "slug", w, true),
      title: str(u, "title", w, true),
      oneLine: str(u, "one_line", w, true),
    };
    const when = str(u, "when", w, false);
    if (when !== undefined) r.when = when;
    const link = str(u, "link", w, false);
    if (link !== undefined) r.link = link;
    return r;
  });
  return { site, upcoming };
}

/** Strict parse: throws an `Error` with every problem joined by `\n`, or returns the config. */
export function parseSiteToml(src: string): SiteConfig {
  let raw: { site: RawSite; upcoming: RawUpcoming[] };
  try {
    raw = readShape(src);
  } catch (e) {
    if (e instanceof Shape) throw new Error(e.message);
    throw e;
  }
  const p: string[] = [];
  const s = raw.site;
  text(p, "title", s.title, MAX_TITLE, true);
  const intro = s.intro ?? "";
  text(p, "intro", intro, MAX_INTRO, false);
  if (s.repo !== undefined && !isRepo(s.repo)) {
    p.push("repo: owner/name, [A-Za-z0-9-]{1,39}/[A-Za-z0-9._-]{1,100}");
  }
  let theme: Theme = "plain";
  if (s.theme === "aero") theme = "aero";
  else if (s.theme !== undefined && s.theme !== "plain") p.push('theme: "plain" or "aero"');
  const aero = theme === "aero";
  const accentLight = accent(p, "accent", s.accent, aero ? [PAPER_LIGHT, SURFACE_LIGHT, AERO_PAPER_LIGHT, AERO_SURFACE_LIGHT] : [PAPER_LIGHT, SURFACE_LIGHT], DEFAULT_ACCENT[0]);
  const accentDark = accent(p, "accent_dark", s.accentDark, aero ? [PAPER_DARK, SURFACE_DARK, AERO_PAPER_DARK, AERO_SURFACE_DARK] : [PAPER_DARK, SURFACE_DARK], DEFAULT_ACCENT[1]);
  const setup = s.setup ?? [];
  if (setup.length > MAX_SETUP) p.push(`setup: at most ${MAX_SETUP} items`);
  setup.forEach((l, i) => {
    const f = `setup[${i}]`;
    text(p, f, l, MAX_SETUP_LINE, true);
    if ([...l].some((ch) => isControl(ch.codePointAt(0)!))) p.push(`${f}: no control characters`);
    // Pasted into a shell as it is: `#` is not a comment in an interactive zsh, and `<` or `>` would redirect.
    if (/[#<>]/.test(l)) p.push(`${f}: no #, < or > (the line is pasted into a shell)`);
  });
  if (s.headline !== undefined) {
    const e = displayText(s.headline, MAX_HEADLINE, false, true);
    if (e !== null) p.push(`headline: ${e}`);
  }
  if (s.wordmark !== undefined) {
    const e = art(s.wordmark, WORDMARK[0], WORDMARK[1]);
    if (e !== null) p.push(`wordmark: ${e}`);
  }
  if (s.join !== undefined && !isJoin(s.join)) p.push("join: a path scripts/<name>.sh, the name of a-z 0-9 _ -");
  if (raw.upcoming.length > MAX_UPCOMING) p.push(`upcoming: at most ${MAX_UPCOMING} items`);
  const upcoming = raw.upcoming.map((u, i): Upcoming => {
    const f = (k: string): string => `upcoming[${i}].${k}`;
    if (!isId(u.slug)) p.push(`${f("slug")}: [a-z0-9][a-z0-9-]{2,62}`);
    text(p, f("title"), u.title, MAX_UPCOMING_TITLE, true);
    text(p, f("one_line"), u.oneLine, MAX_ONE_LINE, true);
    const when = u.when ?? "";
    text(p, f("when"), when, MAX_WHEN, false);
    if (u.link !== undefined && !isLink(u.link)) {
      p.push(`${f("link")}: a ${LINK_PREFIX} URL of at most ${MAX_LINK} characters, with no whitespace, invisible characters, ", <, > or \\`);
    }
    return { slug: u.slug, title: u.title, oneLine: u.oneLine, when, link: u.link ?? null };
  });
  if (p.length > 0) throw new Error(p.join("\n"));
  return {
    title: s.title,
    intro,
    repo: s.repo ?? null,
    publicRepo: s.publicRepo ?? true,
    accent: accentLight,
    accentDark,
    setup,
    upcoming,
    headline: s.headline ?? null,
    wordmark: s.wordmark ?? null,
    join: s.join ?? null,
    theme,
  };
}

/** Reads and parses `path`; a missing, unreadable or invalid file throws, each line prefixed `site.toml: `. */
export function loadSiteConfig(path: string): SiteConfig {
  let src: string;
  try {
    src = readFileSync(path, "utf8");
  } catch (e) {
    throw new Error(`${FILE}: ${(e as Error).message}`);
  }
  try {
    return parseSiteToml(src);
  } catch (e) {
    throw new Error((e as Error).message.split("\n").map((l) => `${FILE}: ${l}`).join("\n"));
  }
}
