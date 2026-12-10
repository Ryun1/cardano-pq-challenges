// The ported checkers must find what cb's own tests make them find, or `[]` on every page means nothing.
import test from "node:test";
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { checkLinks, rawMarkupProblems, resolveFrom, scanPage, structureProblems } from "./links.ts";

const PAGE = (body: string, title = "Site"): string =>
  `<!doctype html><html lang="en"><head><title>${title}</title></head><body><a href="#main">Skip</a><a class="brand">Site</a><main id="main">${body}</main></body></html>`;

test("a minimal page has no structure problems", () => {
  assert.deepEqual(structureProblems(PAGE("<h1>x</h1>")), []);
  assert.deepEqual(structureProblems(PAGE("<h1>x</h1>", "A page: Site")), []);
});

test("structure_problems reads each rule", () => {
  const has = (html: string, needle: string): void => assert.ok(structureProblems(html).some((p) => p.includes(needle)), `${needle}: ${structureProblems(html).join(" | ")}`);
  has(PAGE("<h1>a</h1><h1>b</h1>"), "2 <h1> elements");
  has(PAGE("<h1>a</h1><h3>b</h3>"), "a level skipped");
  has(PAGE("<h1>a</h1><table><tr><th>x</th></tr></table>"), "without a caption");
  has(PAGE("<h1>a</h1><table><caption>c</caption><tr><th>x</th></tr></table>"), "without scope");
  has(PAGE("<h1>a</h1><svg></svg>"), "neither named nor hidden");
  has(PAGE("<h1>a</h1><button>go</button>"), "shown without a script");
  has(PAGE('<h1>a</h1><input id="i" hidden>'), "without a <label for>");
  has(PAGE('<h1>a</h1><span class="out">◆ won</span>'), "read aloud");
  has(PAGE("<h1>a</h1><noscript>x</noscript>"), "<noscript>");
  has(PAGE("<h1>a</h1>", "Other"), "does not end");
  has(PAGE('<h1>a</h1><div role="region"></div>'), "region without a name");
  has("<p>&lt;table</p><", "starts no tag");
});

test("scan_page and resolve", () => {
  const s = scanPage('<h1 id="a">x</h1><a href="#a" data="1">y</a><script>if (a<b) {}</script><img src="data:,">');
  assert.deepEqual([s.ids, s.urls, s.h1, s.problems], [["a"], [["href", "#a"], ["src", "data:,"]], 1, []]);
  assert.equal(scanPage("<a href=x>").problems.length, 1);
  assert.equal(resolveFrom(["a", "b"], "../c.html"), "a/c.html");
  assert.equal(resolveFrom([], "../c.html"), null);
  assert.equal(resolveFrom([], "a//b"), null);
});

test("check_links finds broken links", () => {
  const out = mkdtempSync(join(tmpdir(), "web-links-"));
  mkdirSync(join(out, "d"));
  writeFileSync(join(out, "index.html"), PAGE('<h1>a</h1><a href="d/p.html#x">p</a><a href="gone.html">g</a><a href="https://example.com/">e</a>'));
  writeFileSync(join(out, "d/p.html"), PAGE("<h1>p</h1>"));
  writeFileSync(join(out, "d/orphan.html"), PAGE("<h1>o</h1>"));
  const p = checkLinks(out, "https://improve.blue");
  assert.ok(p.some((x) => x.includes("not relative, nor under the base URL")));
  assert.ok(p.some((x) => x.includes("no such id on the target page")));
  assert.ok(p.some((x) => x.includes("no such file")));
  assert.ok(p.some((x) => x.includes("not reachable")));
});

test("raw markup check reads tags, not text", () => {
  const bad = (h: string): void => assert.notDeepEqual(rawMarkupProblems(h), [], h);
  bad('<img src="a" ONERROR="x">');
  bad('<img/onerror="x">');
  bad("<script>x</script>");
  bad('<p onclick="x">');
  assert.deepEqual(rawMarkupProblems('<a title="x onfoo=y">t</a><script src="a.js"></script><p>&lt;img src=x onerror=1&gt;</p>'), []);
});
