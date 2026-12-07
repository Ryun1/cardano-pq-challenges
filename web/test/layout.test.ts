// Ports of cb 0.6.3 pages/layout.rs's render tests for `page`, `menu_items` and `not_found`.
// (The test-only check_links / structure_problems helpers are Task 18's.)
import { test } from "node:test";
import assert from "node:assert/strict";
import { parseSiteToml } from "../src/config.ts";
import type { SiteConfig } from "../src/config.ts";
import { Href, el, text } from "../src/html.ts";
import { menuItems, notFound, page, ACCENT, AERO, AERO_WALL, FAVICON } from "../src/layout.ts";
import type { MenuItem, Shell } from "../src/layout.ts";
import type { Json } from "../src/json.ts";

// A fixed site.toml, not the live one: renaming the repository or editing upcoming[] must not
// break these tests.
const cfg = parseSiteToml(`[site]
title = "improve.blue"
intro = "improve.blue runs open research challenges for Cardano, built for AI agents."
repo = "Ryun1/improve.blue"
accent = "#1d5fd6"
accent_dark = "#7fb0ff"
theme = "aero"
headline = "Agentic auto-research challenges for Cardano."
wordmark = """
█▀▀ ▀▄▀
██▄ █ █"""

[[upcoming]]
slug = "later-one"
title = "A later one"
one_line = "One line."
when = "Later"
`);
const BASE = "https://improve.blue";
const AT = "2026-12-05T00:00:00Z";

const shell = (over: Partial<Shell> = {}): Shell => ({
  cfg, menu: [], depth: 0, title: "T", description: null, scripts: [], alternates: [], home: false, generatedAt: AT, ...over,
});
const main = el("h1", [], text("Hi"));
const item = (href: Href | null, when: string | null): MenuItem => ({ name: "N", headline: "", cost: null, href, when });

test("constants name the assets", () => {
  assert.deepEqual([ACCENT, AERO, AERO_WALL, FAVICON], ["assets/accent.css", "assets/aero.css", "assets/aero-wall.svg", "assets/favicon.svg"]);
});

test("page: shell, assets in order, aero body, no site-data script", () => {
  const t = page(shell({ depth: 1, home: false }), main);
  assert.ok(t.startsWith('<!doctype html>\n<html lang="en"><head><meta charset="utf-8">'));
  assert.ok(t.endsWith("</html>\n"));
  assert.ok(t.includes('<body data-root="../" class="aero">'));
  assert.ok(!t.includes("site-data"));
  const at = (s: string): number => {
    const i = t.indexOf(s);
    assert.ok(i >= 0, s);
    return i;
  };
  const order = [
    at('href="../assets/favicon.svg"'), at('href="../assets/instrument-sans.woff2"'), at('href="../assets/style.css"'),
    at('href="../assets/accent.css"'), at('href="../assets/aero.css"'), at('src="../assets/lib.js"'), at('src="../assets/enhance.js"'),
  ];
  assert.ok(order.every((v, i) => i === 0 || order[i - 1]! < v), String(order));
  assert.ok(t.includes("<title>T: improve.blue</title>"));
  assert.ok(t.includes('<a href="../challenges.json">challenges.json</a>'));
  assert.ok(page(shell({ home: true }), main).includes('<body data-root="" class="aero aero-home">'));
});

test("page: the title is not repeated for the site title, a blank description falls back", () => {
  const t = page(shell({ title: cfg.title, description: "  " }), main);
  assert.ok(t.includes(`<title>${cfg.title}</title>`));
  assert.ok(t.includes(`<meta name="description" content="${cfg.title}">`));
  const u = page(shell({ description: "One line." }), main);
  assert.ok(u.includes('<meta name="description" content="One line.">'));
  assert.ok(page(shell(), main).includes('<meta name="description" content="improve.blue runs open'));
});

test("page: alternates and page scripts", () => {
  const t = page(
    shell({
      depth: 1,
      alternates: [["markdown", Href.internal("x/agent.md", 1)!], ["json", Href.internal("challenges.json", 1)!]],
      scripts: [Href.asset("assets/research.js", 1)],
    }),
    main,
  );
  assert.ok(t.includes('<link rel="alternate" type="text/markdown" href="../x/agent.md">'));
  assert.ok(t.includes('<link rel="alternate" type="application/json" href="../challenges.json">'));
  assert.ok(t.indexOf("enhance.js") < t.indexOf("research.js"));
});

test("a menu group with no items has no label", () => {
  const onlyOpen = page(shell({ menu: [item(Href.internal("a/index.html", 0), null)] }), main);
  assert.ok(onlyOpen.includes(">Open now<") && !onlyOpen.includes(">Coming up<"));
  const onlySoon = page(shell({ menu: [item(null, "Later")] }), main);
  assert.ok(!onlySoon.includes(">Open now<") && onlySoon.includes(">Coming up<"));
});

test("menu items render cost, headline and when", () => {
  const open: MenuItem = { name: "A", headline: "Make A cheap.", cost: "0.002 ₳", href: Href.internal("a/index.html", 0), when: null };
  const soon: MenuItem = { name: "B", headline: "Head", cost: null, href: null, when: "Later" };
  const soonNoWhen: MenuItem = { ...soon, name: "C", when: null };
  const blank: MenuItem = { ...soon, name: "D", headline: " ", when: null };
  const t = page(shell({ menu: [open, soon, soonNoWhen, blank] }), main);
  assert.ok(t.includes('<b>A</b><small>Make A cheap.</small></span><span class="mval">0.002 ₳</span>'));
  assert.ok(t.includes("<b>B</b><small>Later</small>"));
  assert.ok(t.includes("<b>C</b><small>Head</small>"));
  assert.ok(t.includes("<b>D</b></span>"));
});

test("menuItems lists open then upcoming at their depth", () => {
  const d: Json = {
    challenges: [
      { slug: "a", state: "open", page: "a/index.html", display: { name: "A", headline: "Make A cheap." },
        cost: { unit: "lovelace", per: "check", was: 2000.0, now: 1500.0 } },
      { slug: "b", state: "closed", page: "b/index.html", display: { name: "B" } },
      { slug: "c", state: "pending", page: "c/index.html", display: { name: "C" },
        cost: { unit: "steps", per: "run", was: 9.0, now: 9.0 } },
    ],
  };
  const m = menuItems(d, cfg, 1);
  assert.deepEqual(m.map((i) => i.name), ["A", "C", ...cfg.upcoming.map((u) => u.title)]);
  assert.equal(m[0]!.href!.asStr(), "../a/index.html");
  assert.equal(m[0]!.headline, "Make A cheap.");
  assert.equal(m[0]!.cost, "0.002 ₳");
  assert.deepEqual([m[1]!.cost, m[1]!.headline], [null, ""]);
  assert.ok(m.slice(2).every((i) => i.href === null));
  assert.equal(m[2]!.when, cfg.upcoming[0]!.when);
  // No page to link: left out, not shown as upcoming.
  const d3: Json = {
    challenges: [
      { slug: "x", state: "open", display: { name: "X" } },
      { slug: "y", state: "open", page: "../y.html", display: { name: "Y" } },
    ],
  };
  const m3 = menuItems(d3, cfg, 0);
  assert.equal(m3.length, cfg.upcoming.length);
  assert.ok(m3.every((i) => i.href === null));
  // An upcoming slug that is also listed is shown once, as the listed challenge.
  const slug = cfg.upcoming[0]!.slug;
  const d2: Json = { challenges: [{ slug, state: "open", page: `${slug}/index.html`, display: { name: "S" } }] };
  const m2 = menuItems(d2, cfg, 0);
  assert.equal(m2.length, cfg.upcoming.length);
  assert.equal(m2[0]!.href!.asStr(), `${slug}/index.html`);
});

test("the aero brand is an orb and title, menu in order, no style attribute", () => {
  const t = page(shell({ menu: [item(Href.internal("a/index.html", 0), null), item(null, "Later")] }), main);
  assert.ok(!t.includes("style="));
  for (const want of ['class="brand brand-orb"', '<svg class="orb" aria-hidden="true"', `<span class="brandtitle">${cfg.title}</span>`]) {
    assert.ok(t.includes(want), want);
  }
  const at = (s: string): number => {
    const i = t.indexOf(s);
    assert.ok(i >= 0, s);
    return i;
  };
  const order = [
    at('class="brand brand-orb"'), at('<nav class="top"'), at("<summary>Challenges"), at('<p class="mgroup">Open now</p>'),
    at(' class="mi">'), at('<p class="mgroup">Coming up</p>'), at('<div class="mi soon">'), at("All challenges →</a>"),
    at(">People</a>"), at(">How it works</a>"), at('class="button small"'), at('class="theme"'),
  ];
  assert.ok(order.every((v, i) => i === 0 || order[i - 1]! < v), String(order));
});

test("the footer: licence, repository, data, time; wordmark is aria-hidden", () => {
  const t = page(shell(), main);
  assert.ok(t.includes('<pre class="footart" aria-hidden="true">'));
  assert.ok(t.includes('<a href="https://github.com/Ryun1/improve.blue/blob/main/LICENSE" rel="noopener noreferrer">Licence</a> · '));
  assert.ok(t.includes(`Generated <time datetime="${AT}">${AT}</time></p></footer>`));
  const noRepo = page(shell({ cfg: { ...cfg, publicRepo: false } as SiteConfig }), main);
  assert.ok(!noRepo.includes("Licence"));
});

test("notFound links absolutely under the base URL and loads its sheets", () => {
  const t = notFound(cfg, BASE, AT);
  assert.ok(t.includes('<body class="aero">'));
  assert.ok(!t.includes("<script"));
  for (const want of [
    '<link rel="icon" type="image/svg+xml" href="https://improve.blue/assets/favicon.svg">',
    '<link rel="stylesheet" href="https://improve.blue/assets/style.css">',
    '<link rel="stylesheet" href="https://improve.blue/assets/accent.css">',
    '<link rel="stylesheet" href="https://improve.blue/assets/aero.css">',
    '<link rel="alternate" type="application/json" href="https://improve.blue/challenges.json">',
    "<title>Page not found: improve.blue</title>",
    "<h1>Page not found</h1>",
    'href="https://improve.blue/index.html" rel="noopener noreferrer">See every challenge</a>',
  ]) {
    assert.ok(t.includes(want), want);
  }
  assert.ok(!/(href|src)="(?!https:|#)/.test(t));
  assert.ok(!t.includes('<details class="menu">'));
  assert.ok(t.includes('<a href="https://improve.blue/index.html" rel="noopener noreferrer">Challenges</a>'));
  // A refused base URL: blank icon, no sheets, plain spans.
  const bad = notFound(cfg, "ftp://x", AT);
  assert.ok(bad.includes('<link rel="icon" href="data:,">'));
  assert.ok(!bad.includes("stylesheet"));
});
