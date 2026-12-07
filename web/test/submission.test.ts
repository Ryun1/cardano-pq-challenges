// Ports of cb 0.6.3 pages/submission.rs's tests, plus Rust `lines()` and char-count edge cases.
import { test } from "node:test";
import assert from "node:assert/strict";
import { htmlStr } from "../src/html.ts";
import { fileHtml, lineClass, pagePath, rustLines, split, submissionPage } from "../src/submission.ts";
import { loadSiteConfig } from "../src/config.ts";
import type { Json } from "../src/json.ts";

const LONG_LINE = 2000;

test("page paths follow the diff path", () => {
  assert.equal(pagePath("aiken-lms", "diffs/aiken-lms/ryun1-x.patch"), "aiken-lms/s/ryun1-x.html");
  for (const bad of ["diffs/other/x.patch", "diffs/aiken-lms/x.diff", "diffs/aiken-lms/a/b.patch", "diffs/aiken-lms/.patch", "diffs/aiken-lms/X.patch"]) {
    assert.equal(pagePath("aiken-lms", bad), null, bad);
  }
});

test("a patch splits into its words and files", () => {
  const p = "Challenge: a\nModel: m\nSummary: s\n\nWhy it works.\n\nMore.\ndiff --git a/x.ak b/x.ak\n--- a/x.ak\n+++ b/x.ak\n@@ -1 +1 @@\n-old\n+new\n same\ndiff --git a/y b/y\nnew file mode 100644\n";
  const [desc, files] = split(p);
  assert.equal(desc, "Why it works.\n\nMore.");
  assert.equal(files.length, 2);
  assert.equal(files[0]!.name, "x.ak");
  assert.equal(files[1]!.name, "y");
  assert.deepEqual(files[0]!.lines.map(lineClass), ["dl dl-meta", "dl dl-meta", "dl dl-hunk", "dl dl-del", "dl dl-add", "dl"]);
  const h = htmlStr(fileHtml(0, files[0]!));
  assert.ok(h.includes("+1 −1") && h.includes(" open") && h.includes('id="f0"'), h);
});

test("hostile lines stay text", () => {
  const [, files] = split("diff --git a/<b>x b/<img src=x onerror=alert(1)>\n+<script>alert(1)</script>\n");
  const h = htmlStr(fileHtml(0, files[0]!));
  assert.ok(!h.includes("<script") && !h.includes("<img"), h);
  assert.ok(h.includes("&lt;script&gt;"), h);
});

test("rust lines semantics", () => {
  assert.deepEqual(rustLines("a\r\nb\n"), ["a", "b"]);
  assert.deepEqual(rustLines("a\n\nb\r"), ["a", "", "b\r"]);
  assert.deepEqual(rustLines(""), []);
  assert.deepEqual(rustLines("\n"), [""]);
});

test("long lines count characters, not code units", () => {
  const emoji = "😀".repeat(LONG_LINE); // 4000 UTF-16 units, 2000 chars: not compiled
  const h = htmlStr(fileHtml(0, { name: "a.txt", lines: [emoji] }));
  assert.ok(h.includes(" open") && !h.includes("compiled output"));
  const h2 = htmlStr(fileHtml(0, { name: "a.txt", lines: ["a".repeat(LONG_LINE + 1)] }));
  assert.ok(!h2.includes(" open") && h2.includes("compiled output, folded"));
  const many = htmlStr(fileHtml(0, { name: "a.txt", lines: Array(401).fill("+x") as string[] }));
  assert.ok(!many.includes(" open"));
});

test("a login that is no GitHub user is the person alone, not wrapped (submission.rs)", () => {
  // Found by the hostile fixture (Task 13): Rust pushes `person` itself when `Href::user` is
  // None; `a(None, …)` would wrap it in a <span>.
  const cfg = loadSiteConfig(new URL("../../site.toml", import.meta.url).pathname);
  const c: Json = { slug: "t", name: "T", record: null };
  const page = (by: string) =>
    htmlStr(submissionPage(c, { submission: "x-y", stage: "pr", status: "rejected", at: "", by }, "", cfg));
  const bad = page("not a login <b>");
  assert.ok(bad.includes('<p class="sub-who"><bdi>not a login &lt;b&gt;</bdi></p>'), bad);
  const good = page("alice");
  assert.ok(good.includes('<p class="sub-who"><a href="https://github.com/alice"'), good);
});
