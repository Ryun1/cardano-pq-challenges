// The page shell every page of the site is rendered in, and `404.html` (cb 0.6.3
// pages/layout.rs). Every link a page makes is relative to its own depth and names a file; the
// one exception is `404.html`, which links, and loads its style sheets, with absolute URLs under
// the base URL. The document is built from `html`'s typed builders; `page` and `notFound` turn
// the `Html` into text at the very end. The Rust `data` field (`json_script`) is not ported.
import type { SiteConfig } from "./config.ts";
import { adaCost, ada, displayName } from "./data.ts";
import {
  EMPTY, Href, Repo, a, aAttrs, blankIcon, concat, cspMeta, el, link, lit, script, text, untrustedPlain,
} from "./html.ts";
import type { Html, LinkRel } from "./html.ts";
import type { Json } from "./json.ts";
import { arr, get, strOf } from "./json.ts";
import { rustTrim } from "./text.ts";

const STYLESHEET = "assets/style.css";
/** The site's accent colours, written by the build from `site.toml`; after `style.css`. */
export const ACCENT = "assets/accent.css";
/** The Aero theme's sheet and wallpaper; the sheet after `accent.css`. */
export const AERO = "assets/aero.css";
export const AERO_WALL = "assets/aero-wall.svg";
const FONT = "assets/instrument-sans.woff2";
/** The site's icon, written by the build in the site's accent. */
export const FAVICON = "assets/favicon.svg";
/** The scripts every page (but `404.html`) loads, in this order. */
const LIB_JS = "assets/lib.js";
const ENHANCE_JS = "assets/enhance.js";

/** What a page says about itself; `page` puts its `main` content inside. */
export type Shell = {
  cfg: SiteConfig;
  /** The header's Challenges menu, from `menuItems` at this page's depth. */
  menu: MenuItem[];
  /** Directories below the site root: 0 for `index.html`, 1 for `<slug>/index.html`. */
  depth: number;
  /** The page's own title; the `<title>` adds `: <site title>`. */
  title: string;
  /** `<meta name="description">`; null is the site intro. */
  description: string | null;
  /** Scripts cb ships (`Href.asset(..)`), loaded with `defer` after `lib.js` and `enhance.js`. */
  scripts: Href[];
  /** Other forms of this page's data: a `<link rel="alternate">` each (`.md` is markdown,
   * anything else JSON). */
  alternates: Href[];
  /** The hub (`index.html`): the Aero theme gives its body `aero-home`. */
  home: boolean;
  generatedAt: string;
};

const none: readonly (readonly [string, string])[] = [];

function head(cfg: SiteConfig, title: string, description: string, extra: Html): Html {
  const meta = (attrs: [string, string][]): Html => el("meta", attrs, EMPTY);
  let t = untrustedPlain(title);
  if (title !== cfg.title) t = concat([t, text(": "), text(cfg.title)]);
  const desc = rustTrim(description) === "" ? cfg.title : description;
  return el(
    "head",
    none,
    concat([
      meta([["charset", "utf-8"]]),
      // First after the charset, so it governs everything the head loads.
      cspMeta(),
      meta([["name", "viewport"], ["content", "width=device-width, initial-scale=1"]]),
      meta([["name", "color-scheme"], ["content", "light dark"]]),
      meta([["name", "description"], ["content", desc]]),
      el("title", none, t),
      extra,
    ]),
  );
}

/** One line of the header's Challenges menu: an open challenge (with `href`), or an upcoming one
 * from `site.toml` (no `href`, greyed out, with its `when`). */
export type MenuItem = {
  name: string;
  headline: string;
  /** The cost per check now, in ada, for a `[cost]` in lovelace. */
  cost: string | null;
  href: Href | null;
  when: string | null;
};

/** The menu seen from a page `depth` directories down: the open (and pending) challenges of
 * `challenges.json` in its order, then `site.toml`'s upcoming ones that are not also listed. */
export function menuItems(data: Json, cfg: SiteConfig, depth: number): MenuItem[] {
  const challenges = arr(get(data, "challenges"));
  const items: MenuItem[] = [];
  for (const c of challenges) {
    const st = get(c, "state");
    if (st !== "open" && st !== "pending") continue;
    const page = get(c, "page");
    // No page to link (none written, or not a path): left out, never shown as upcoming.
    const href = typeof page === "string" ? Href.internal(page, depth) : null;
    if (href === null) continue;
    const cost = adaCost(c);
    items.push({
      name: displayName(c),
      headline: strOf(get(c, "display", "headline")),
      cost: cost === null ? null : ada(cost[0]),
      href,
      when: null,
    });
  }
  const listed = (slug: string): boolean => challenges.some((c) => get(c, "slug") === slug);
  for (const u of cfg.upcoming) {
    if (listed(u.slug)) continue;
    items.push({ name: u.title, headline: u.oneLine, cost: null, href: null, when: rustTrim(u.when) === "" ? null : u.when });
  }
  return items;
}

/** The links of the header, by where the page is served from. */
type Nav = { home: Href | null; people: Href | null; how: Href | null; join: Href | null };

function navAt(depth: number): Nav {
  const h = (p: string): Href | null => Href.internal(p, depth);
  return { home: h("index.html"), people: h("people/index.html"), how: h("how/index.html"), join: h("join/index.html") };
}

function navAbsolute(base: string): Nav {
  const h = (p: string): Href | null => Href.absolute(base, p);
  return { home: h("index.html"), people: h("people/index.html"), how: h("how/index.html"), join: h("join/index.html") };
}

/** One of the theme button's icons: a 24-unit stroked SVG of `shapes`, each a tag and its
 * attributes as `name=value` words (no value holds a space but a path's `d`, which is last). */
function themeIcon(cls: string, shapes: [string, string][]): Html {
  const body: Html[] = [];
  for (const [tag, attrs] of shapes) {
    const pairs: [string, string][] = attrs.startsWith("d=")
      ? [["d", attrs.slice(2)]]
      : attrs.split(" ").flatMap((w): [string, string][] => {
          const i = w.indexOf("=");
          return i < 0 ? [] : [[w.slice(0, i), w.slice(i + 1)]];
        });
    body.push(el(tag, pairs, EMPTY));
  }
  return el(
    "svg",
    [["class", cls], ["aria-hidden", "true"], ["focusable", "false"], ["viewBox", "0 0 24 24"], ["width", "18"], ["height", "18"]],
    concat(body),
  );
}

/** The `<details>` Challenges menu: works with keyboard and touch without a script. */
function menu(items: MenuItem[], home: Href | null): Html {
  const chevron = el(
    "svg",
    [["class", "chev"], ["aria-hidden", "true"], ["focusable", "false"], ["viewBox", "0 0 10 10"], ["width", "10"], ["height", "10"]],
    el("path", [["d", "M2 3.5 L5 6.5 L8 3.5"]], EMPTY),
  );
  const panel: Html[] = [];
  const group = (label: string): Html => el("p", [["class", "mgroup"]], text(label));
  if (items.some((it) => it.href !== null)) panel.push(group("Open now"));
  let soonLabelled = false;
  for (const it of items) {
    if (it.href === null && !soonLabelled) {
      panel.push(group("Coming up"));
      soonLabelled = true;
    }
    // An open challenge: its headline, and its cost at the side. An upcoming one: when it
    // opens (its headline when that is not known).
    const under = it.href === null && it.when !== null ? it.when : it.headline;
    const words: Html[] = [el("b", none, untrustedPlain(it.name))];
    if (rustTrim(under) !== "") words.push(el("small", none, untrustedPlain(under)));
    const body = concat([
      el("span", [["class", "dot"], ["aria-hidden", "true"]], EMPTY),
      el("span", none, concat(words)),
      it.cost === null ? EMPTY : el("span", [["class", "mval"]], untrustedPlain(it.cost)),
    ]);
    panel.push(it.href !== null ? aAttrs(it.href, [["class", "mi"]], body) : el("div", [["class", "mi soon"]], body));
  }
  panel.push(aAttrs(home, [["class", "all"]], text("All challenges →")));
  return el(
    "details",
    [["class", "menu"]],
    concat([
      el("summary", none, concat([text("Challenges "), chevron])),
      el("div", [["class", "menupanel"]], concat(panel)),
    ]),
  );
}

/** The header: the brand, the menu (a plain Challenges link where there is none), People, How it
 * works, the "Bring your agent" button and the theme toggle. */
function header(cfg: SiteConfig, nav: Nav, items: MenuItem[] | null): Html {
  const challenges = items !== null ? menu(items, nav.home) : a(nav.home, text("Challenges"));
  return el(
    "header",
    [["class", "site-header"]],
    concat([
      brand(cfg, nav.home),
      el(
        "nav",
        [["class", "top"], ["aria-label", "Site"]],
        concat([challenges, a(nav.people, text("People")), a(nav.how, text("How it works"))]),
      ),
      aAttrs(nav.join, [["class", "button small"]], text("Bring your agent")),
      // Shown by the page script once it can switch themes.
      el(
        "button",
        [
          ["type", "button"],
          ["class", "theme"],
          ["hidden", ""],
          ["aria-label", "Theme: switch light or dark"],
          ["title", "Theme"],
        ],
        concat([
          themeIcon("ti ti-system", [
            ["rect", "x=3 y=4 width=18 height=12 rx=2"],
            ["path", "d=M8 20h8M12 16v4"],
          ]),
          themeIcon("ti ti-light", [
            ["circle", "cx=12 cy=12 r=4"],
            ["path", "d=M12 2v2M12 20v2M2 12h2M20 12h2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4"],
          ]),
          themeIcon("ti ti-dark", [["path", "d=M20 14.5A8 8 0 0 1 9.5 4 8 8 0 1 0 20 14.5z"]]),
        ]),
      ),
    ]),
  );
}

/** The Aero brand's orb: a glossy blue ball, its rim, a white shield and a green tick. */
function orb(): Html {
  const shape = (tag: string, cls: string, attrs: [string, string][]): Html => el(tag, [["class", cls], ...attrs], EMPTY);
  return el(
    "svg",
    [["class", "orb"], ["aria-hidden", "true"], ["focusable", "false"], ["viewBox", "0 0 40 40"], ["width", "34"], ["height", "34"]],
    concat([
      shape("circle", "o-edge", [["cx", "20"], ["cy", "20"], ["r", "19.5"]]),
      shape("circle", "o-rim", [["cx", "20"], ["cy", "20"], ["r", "18.3"]]),
      shape("path", "o-shield", [["d", "M20 10.5 l7.5 3 v5.5 c0 5.2-3.2 8.4-7.5 10.5 c-4.3-2.1-7.5-5.3-7.5-10.5 v-5.5z"]]),
      shape("path", "o-tick", [["d", "M16.5 19.5 l2.6 2.6 l4.6-5"]]),
    ]),
  );
}

/** The header's link home. Under Aero: the orb and the site title. Otherwise `site.toml`'s
 * wordmark as small text art, else the site title. */
function brand(cfg: SiteConfig, home: Href | null): Html {
  if (cfg.theme === "aero") {
    return aAttrs(
      home,
      [["class", "brand brand-orb"], ["aria-label", cfg.title]],
      concat([orb(), el("span", [["class", "brandtitle"]], text(cfg.title))]),
    );
  }
  if (cfg.wordmark !== null) {
    return aAttrs(
      home,
      [["class", "brand brand-art"], ["aria-label", cfg.title]],
      el("span", [["class", "brandart"], ["aria-hidden", "true"]], text(cfg.wordmark)),
    );
  }
  return aAttrs(home, [["class", "brand"]], text(cfg.title));
}

/** `site.toml`'s wordmark (art, hidden from screen readers), else the site title as plain text;
 * then the licence and the repository (when `site.toml` says it is public), the data and the
 * build time. */
function footer(cfg: SiteConfig, data: Href | null, generatedAt: string): Html {
  const mark =
    cfg.wordmark !== null
      ? el("pre", [["class", "footart"], ["aria-hidden", "true"]], text(cfg.wordmark))
      : el("p", [["class", "foottitle"]], text(cfg.title));
  const p: Html[] = [];
  const repo = cfg.repo !== null && cfg.publicRepo ? Repo.parse(cfg.repo) : null;
  if (repo !== null) {
    const home = Href.github(`https://github.com/${cfg.repo}`);
    for (const [h, label] of [[Href.blob(repo, "LICENSE"), "Licence"], [home, "Repository"]] as const) {
      if (h !== null) p.push(a(h, text(label)), text(" · "));
    }
  }
  if (data !== null) p.push(text("Data: "), a(data, text("challenges.json")), text(" · "));
  p.push(text("Generated "), el("time", [["datetime", generatedAt]], text(generatedAt)));
  return el("footer", [["class", "site-footer"]], concat([mark, el("p", none, concat(p))]));
}

function bodyParts(hdr: Html, main: Html, ftr: Html): Html {
  return concat([
    aAttrs(Href.fragment("main"), [["class", "skip"]], text("Skip to content")),
    hdr,
    el("main", [["id", "main"], ["tabindex", "-1"]], main),
    ftr,
  ]);
}

/** `<!doctype html>` and the document, as text: the one place `Html` becomes a string. */
function document(hd: Html, bodyAttrs: [string, string][], body: Html): string {
  const doc = concat([lit("<!doctype html>\n"), el("html", [["lang", "en"]], concat([hd, el("body", bodyAttrs, body)]))]);
  return doc.__html + "\n";
}

/** A page `shell.depth` directories down, with `main` as its content. `main` holds the page's
 * one `<h1>`. */
export function page(shell: Shell, main: Html): string {
  const d = shell.depth;
  const extra: Html[] = [
    link("icon", Href.asset(FAVICON, d)),
    link("preload-font", Href.asset(FONT, d)),
    link("stylesheet", Href.asset(STYLESHEET, d)),
    link("stylesheet", Href.asset(ACCENT, d)),
  ];
  const aero = shell.cfg.theme === "aero";
  if (aero) extra.push(link("stylesheet", Href.asset(AERO, d)));
  for (const h of shell.alternates) {
    const rel: LinkRel = h.url.endsWith(".md") ? "alternate-markdown" : "alternate-json";
    extra.push(link(rel, h));
  }
  // lib.js (the shared pure functions) before enhance.js, then the page's own scripts.
  extra.push(script(Href.asset(LIB_JS, d)), script(Href.asset(ENHANCE_JS, d)));
  for (const s of shell.scripts) extra.push(script(s));
  const description = shell.description ?? shell.cfg.intro;
  const data = Href.internal("challenges.json", d);
  const body = bodyParts(
    header(shell.cfg, navAt(d), shell.menu),
    main,
    footer(shell.cfg, data, shell.generatedAt),
  );
  // Where the site root is, for scripts that fetch files (`state.json`, `diffs/`).
  const attrs: [string, string][] = [["data-root", "../".repeat(d)]];
  if (aero) attrs.push(["class", shell.home ? "aero aero-home" : "aero"]);
  return document(head(shell.cfg, shell.title, description, concat(extra)), attrs, body);
}

/** `404.html`. GitHub Pages serves it for a missing path at any depth, so it links only with
 * absolute URLs under `baseUrl`, its style sheets included. */
export function notFound(cfg: SiteConfig, baseUrl: string, generatedAt: string): string {
  const nav = navAbsolute(baseUrl);
  const data = Href.absolute(baseUrl, "challenges.json");
  const icon = Href.absoluteAsset(baseUrl, FAVICON);
  const extra: Html[] = [icon !== null ? link("icon", icon) : blankIcon()];
  const aero = cfg.theme === "aero";
  for (const sheet of aero ? [STYLESHEET, ACCENT, AERO] : [STYLESHEET, ACCENT]) {
    const css = Href.absoluteAsset(baseUrl, sheet);
    if (css !== null) extra.push(link("stylesheet", css));
  }
  if (data !== null) extra.push(link("alternate-json", data));
  const title = "Page not found";
  const main = concat([
    el("h1", none, text(title)),
    el("p", none, concat([text("Nothing is published at this address. "), a(nav.home, text("See every challenge")), text(".")])),
  ]);
  return document(
    head(cfg, title, cfg.intro, concat(extra)),
    aero ? [["class", "aero"]] : [],
    bodyParts(header(cfg, nav, null), main, footer(cfg, data, generatedAt)),
  );
}

/** `404.html`, for the registry. */
export function notFoundPage(data: Json, cfg: SiteConfig, base: string): { path: string; body: string }[] {
  return [{ path: "404.html", body: notFound(cfg, base, strOf(get(data, "generated_at"))) }];
}
