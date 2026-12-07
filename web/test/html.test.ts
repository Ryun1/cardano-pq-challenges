// Port of cb 0.6.3 pages/html.rs `mod tests` (json_script's test and the Rust-source grep test
// are not ported: web/ has no json_script and no `&'static str` to mint).
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  a, aAttrs, accentCss, avatar, blankIcon, caption, concat, cspMeta, droppedAttrs, droppedSoFar, el, EMPTY,
  faviconSvg, Href, htmlStr, ident, isEmpty, isIdent, lit, link, Repo, scan, script, stackCell, stackCol, stackRow,
  stackRowHead, stackTable, svgAvatar, tableWrap, text, untrusted, untrustedPlain, visible, wrappedTable,
} from "../src/html.ts";
import type { Html } from "../src/html.ts";
import { isInvisible } from "../src/text.ts";
import { parseRgb } from "../src/config-rules.ts";

const LONG_TOKEN_LEN = 3000;
const HOSTILE_SUMMARY =
  "<img src=x onerror=alert(1)> **bold** [x](javascript:alert(1)) \u202Eevil\u202C " + "A".repeat(LONG_TOKEN_LEN);
const HOSTILE_NOTES =
  "</pre><script>alert(1)</script>\n[click](javascript:alert(1))\nsee \u202Etxt.exe\u202C\n" +
  "B".repeat(LONG_TOKEN_LEN) +
  "\n";

const s = htmlStr;
const panics = (f: () => unknown): boolean => {
  try {
    f();
    return false;
  } catch {
    return true;
  }
};
const hrefStr = (h: Href | null): string | null => (h === null ? null : h.asStr());

test("html escapes and links only through the allowlist", () => {
  assert.equal(s(text("<a href=\"x\">&'")), "&lt;a href=&quot;x&quot;&gt;&amp;&#39;");
  assert.equal(s(untrusted("a\u202E<b>")), "<bdi>a&lt;b&gt;</bdi>");
  assert.equal(
    s(el("td", [["data-label", "\"><script>"]], text("v"))),
    "<td data-label=\"&quot;&gt;&lt;script&gt;\">v</td>",
  );
  assert.equal(Href.internal("aiken-lms/s/alice-x.html", 2)!.asStr(), "../../aiken-lms/s/alice-x.html");
  assert.equal(Href.internal("index.html", 0)!.asStr(), "index.html");
  for (const bad of ["/etc", "../x", "a/../b", "a//b", "javascript:alert(1)", "A.html", "a b", "a?b", ""]) {
    assert.equal(Href.internal(bad, 1), null, bad);
  }
  const repo = Repo.parse("Ryun1/cardano-pq-challenges")!;
  assert.equal(Href.pr(repo, 7).asStr(), "https://github.com/Ryun1/cardano-pq-challenges/pull/7");
  assert.equal(Href.commit(repo, "HEAD"), null);
  assert.equal(Href.user("alice")!.asStr(), "https://github.com/alice");
  for (const bad of ["a/b", "javascript:x", "", "x\u202E"]) assert.equal(Href.user(bad), null, bad);
  assert.equal(Href.github("javascript:alert(1)"), null);
  assert.equal(Href.github("https://github.com.evil.io/x"), null);
  assert.equal(
    Href.absolute("https://ryun1.github.io/pq/", "aiken-lms/index.html")!.asStr(),
    "https://ryun1.github.io/pq/aiken-lms/index.html",
  );
  assert.equal(Href.absolute("javascript:x", "a"), null);
  assert.equal(s(a(null, text("t"))), "<span>t</span>");
  assert.equal(Repo.parse("a/b/c"), null);
});

/** Undoes `escape`; null if the text holds a raw `< > " '` or an `&` that `escape` did not write. */
function unescape(str: string): string | null {
  let out = "";
  let rest = str;
  while (rest.length > 0) {
    const c = String.fromCodePoint(rest.codePointAt(0)!);
    if (c === "&") {
      const ent = (
        [
          ["&amp;", "&"],
          ["&lt;", "<"],
          ["&gt;", ">"],
          ["&quot;", '"'],
          ["&#39;", "'"],
        ] as const
      ).find(([e]) => rest.startsWith(e));
      if (!ent) return null;
      out += ent[1];
      rest = rest.slice(ent[0].length);
    } else if ("<>\"'".includes(c)) {
      return null;
    } else {
      out += c;
      rest = rest.slice(c.length);
    }
  }
  return out;
}

/** What `untrusted` and attribute values keep of `str`. */
function spacedRef(str: string): string {
  let out = "";
  for (const ch of str) {
    const m = "\n\r\t\u2028\u2029\u0085".includes(ch) ? " " : ch;
    if (!isInvisible(m.codePointAt(0)!)) out += m;
  }
  return out;
}

/** Deterministic strings over a hostile alphabet (the Rust LCG, on BigInt). */
function hostileStrings(): string[] {
  const ALPHABET = [
    "<", ">", '"', "'", "&", "/", "=", ";", "#", ":", "a", "Z", "0", " ", "\t", "\n",
    "\r", "\0", "\u202E", "\u200B", "\uFEFF", "\u0085", "\u2028", "\\", "é", "日",
  ];
  let seed = 0x5eedn;
  const next = (): number => {
    seed = BigInt.asUintN(64, seed * 6364136223846793005n + 1442695040888963407n);
    return Number(seed >> 33n);
  };
  const out: string[] = [];
  for (let i = 0; i < 2000; i++) {
    const n = next() % 24;
    let t = "";
    for (let k = 0; k < n; k++) t += ALPHABET[next() % ALPHABET.length];
    out.push(t);
  }
  return out;
}

test("escaped output reparses to its input", () => {
  const inputs = [...hostileStrings(), HOSTILE_SUMMARY, HOSTILE_NOTES, "", "&amp;", "&#x202E;", "\\uD800"];
  for (const str of inputs) {
    assert.equal(unescape(s(text(str))), str, `text ${JSON.stringify(str)}`);
    const u = untrusted(str);
    const us = s(u);
    assert.ok(us.startsWith("<bdi>") && us.endsWith("</bdi>"));
    const inner = us.slice(5, -6);
    assert.equal(unescape(inner), spacedRef(str), `untrusted ${JSON.stringify(str)}`);
    for (const ch of inner) assert.ok(!isInvisible(ch.codePointAt(0)!));
    assert.equal(s(untrustedPlain(str)), inner);
    const e = s(el("td", [["data-label", str], ["title", str]], u));
    assert.ok(e.startsWith('<td data-label="'));
    let rest = e.slice('<td data-label="'.length);
    let i = rest.indexOf('"');
    const label = rest.slice(0, i);
    rest = rest.slice(i + 1);
    assert.ok(rest.startsWith(' title="'));
    rest = rest.slice(' title="'.length);
    i = rest.indexOf('"');
    const title = rest.slice(0, i);
    rest = rest.slice(i + 1);
    assert.equal(unescape(label), spacedRef(str));
    assert.equal(unescape(title), spacedRef(str));
    assert.equal(rest, `>${us}</td>`);
  }
});

test("hostile fixture text stays text", () => {
  for (const h of [untrusted(HOSTILE_SUMMARY), text(HOSTILE_SUMMARY)]) {
    for (const bad of ["<img", "<script", "</pre"]) assert.ok(!s(h).includes(bad), bad);
  }
  assert.ok(!s(untrusted(HOSTILE_SUMMARY)).includes("\u202E"));
  assert.ok(s(untrusted(HOSTILE_SUMMARY)).includes("&lt;img src=x onerror=alert(1)&gt;"));
  assert.ok(s(untrusted(HOSTILE_SUMMARY)).endsWith(`${"A".repeat(LONG_TOKEN_LEN)}</bdi>`));
});

test("untrusted cannot close its bdi", () => {
  assert.equal(s(untrusted("</bdi><script>")), "<bdi>&lt;/bdi&gt;&lt;script&gt;</bdi>");
  assert.equal(s(untrusted("\u2066</bdi>\u2069")), "<bdi>&lt;/bdi&gt;</bdi>");
  assert.equal(s(untrusted("")), "<bdi></bdi>");
  assert.equal(s(untrusted("&#x202E;x")), "<bdi>&amp;#x202E;x</bdi>");
});

test("whitespace controls become spaces", () => {
  assert.equal(s(untrusted("line one\nline two")), "<bdi>line one line two</bdi>");
  assert.equal(s(untrusted("a\r\nb\tc\u2028d\u2029e\u0085f\u200Bg")), "<bdi>a  b c d e fg</bdi>");
  assert.equal(s(untrustedPlain("<t>\nx\u202E")), "&lt;t&gt; x");
  assert.equal(s(el("p", [["title", "a\nb\u202E"]], EMPTY)), '<p title="a b"></p>');
  assert.equal(visible("a\nb\u200Bc"), "a bc");
});

test("html values join and display", () => {
  assert.ok(isEmpty(EMPTY));
  const h = concat([lit("<p>"), text("a&b")]);
  assert.ok(!isEmpty(h));
  assert.equal(s(concat([h, lit("</p>")])), "<p>a&amp;b</p>");
  assert.equal(s(h), "<p>a&amp;b");
});

test("lit takes complete markup only", () => {
  for (const ok of [
    "",
    "plain words &amp; &mdash; > ok",
    "<!doctype html>",
    '<!DOCTYPE html><html lang="en">',
    "<p>",
    "</p>",
    '<p class="a b">x</p>',
    "<details open><summary>All</summary>",
    '<button type="button" class="copy" data-copy="enter-cmds" hidden>Copy</button>',
    '<svg viewBox="0 0 10 10" preserveAspectRatio="none" role="img" aria-label="x">',
    '<rect x="1" y="2" width="3" height="4" fill="var(--accent)" stroke="none"/>',
    '<path d="M0 0L1.5 -2" fill="#fff" stroke="currentColor" stroke-width="1"/>',
    "<br/>",
    '<rect x="1"/>',
    '<form class="filters" hidden>',
    '<input type="search" name="q" placeholder="Filter" autocomplete="off">',
    '<label for="q">Find</label>',
    '<select name="by"><optgroup label="People"><option value="x" selected>',
    "<p>aaaaaaaaaaaé</p>",
    "<p>abcdefghijk—</p>",
    '<p title="≥ 1.3553 — ok">−2 …</p>',
    '<meta charset="utf-8">',
    '<th scope="col">',
  ]) {
    assert.ok(!panics(() => lit(ok)), ok);
  }
  for (const bad of [
    '<script>var a="',
    '";</script>',
    "<script>",
    "<style>",
    "</style>",
    "<td class=",
    '<td class="',
    '<a href="',
    '<a href="x">',
    '<p title="',
    "<p",
    '<p class="x"',
    "<!-- ",
    '<p onclick="x">',
    '<p OnClick="x">',
    '<p style="x">',
    "<p class=x>",
    "<p class='x'>",
    '<p class="a"class="b">',
    '<p class="a" class="b">',
    "a < b",
    "<",
    "</",
    "</p",
    '<svg><use href="#x"/></svg>',
    '<rect fill="url(#x)"/>',
    '<meta http-equiv="refresh" content="0">',
    '<link rel="stylesheet">',
    '<img src="x">',
    "<iframe>",
    "<marquee>",
    '<p id="a&quot;b">',
    "<?xml?>",
    "<?xml",
    "<!doctype html",
    "<!--><script>alert(1)</script>-->",
    "<!-- --!><script>alert(1)</script> -->",
    '<!--><p title="-->',
    "<!---->",
    "<!-- a comment --><br>",
    "<![CDATA[",
    "<p><!doctype html>",
    "<!doctype html><!doctype html>",
    " <!doctype html>",
    "<div/>",
    '<p class="x"/>',
    "<title/>",
    "</p >",
    '<p\tclass="x">',
    '<p\rclass="x">',
    '<input type="submit">',
    '<form action="x">',
    '<form method="post">',
  ]) {
    assert.ok(panics(() => lit(bad)), bad);
  }
});

test("el quotes every value and allows svg names", () => {
  assert.equal(s(el("p", [], EMPTY)), "<p></p>");
  assert.equal(s(el("details", [["open", ""]], text("x"))), '<details open="">x</details>');
  assert.equal(
    s(el("svg", [["viewBox", "0 0 1 1"], ["preserveAspectRatio", "none"]], EMPTY)),
    '<svg viewBox="0 0 1 1" preserveAspectRatio="none"></svg>',
  );
  assert.equal(
    s(el("meta", [["name", "description"], ["content", 'a"b\u202E\n']], EMPTY)),
    '<meta name="description" content="a&quot;b ">',
  );
  assert.equal(
    s(el("td", [["data-x", "' onmouseover='x"]], EMPTY)),
    '<td data-x="&#39; onmouseover=&#39;x"></td>',
  );
  assert.equal(s(el("circle", [["fill", "#5b3fd1"], ["r", "2"]], EMPTY)), '<circle fill="#5b3fd1" r="2"></circle>');
  assert.ok(isIdent("alice-x"));
  for (const bad of ["", 'a"b', "a<b", "a\u202E", "a:b", "a.b"]) assert.ok(!isIdent(bad), bad);
  assert.equal(ident("alice-x"), "alice-x");
  assert.equal(ident("a b\n"), null);
});

test("el takes only allowlisted names and values", () => {
  const refused: [string, string, string][] = [
    ["x y", "id", "a"],
    ["", "id", "a"],
    ["P", "id", "a"],
    ["script", "id", "a"],
    ["style", "id", "a"],
    ["iframe", "id", "a"],
    ["link", "id", "a"],
    ["marquee", "id", "a"],
    ["use", "id", "a"],
    ["p", "on click", "a"],
    ["p", "onclick", "a"],
    ["p", "style", "a"],
    ["a", "href", "a"],
    ["p", "src", "a"],
    ["link", "imagesrcset", "a"],
    ["p", "attributionsrc", "a"],
    ["p", "x:y", "a"],
    ["p", "data-", "a"],
    ["p", "viewBox", "0 0 1 1"],
    ["form", "action", "x"],
    ["form", "method", "post"],
    ["form", "target", "_blank"],
    ["input", "src", "x"],
  ];
  assert.equal(refused.length, 23);
  for (const [tag, attr, value] of refused) {
    assert.ok(panics(() => el(tag, [[attr, value]], EMPTY)), `<${tag} ${attr}=${JSON.stringify(value)}>`);
  }
  assert.ok(panics(() => el("p", [["id", "a"], ["id", "b"]], EMPTY)));
  assert.ok(panics(() => el("br", [], text("x"))));
  assert.ok(panics(() => Href.fragment("a b")));
});

test("urls come only from an href of the right kind", () => {
  const gh = Href.github("https://github.com/a/b?x='&y")!;
  assert.equal(s(a(gh, text("t"))), '<a href="https://github.com/a/b?x=&#39;&amp;y" rel="noopener noreferrer">t</a>');
  const local = Href.internal("index.html", 1)!;
  assert.equal(s(a(local, lit("hub"))), '<a href="../index.html">hub</a>');
  assert.equal(
    s(aAttrs(Href.fragment("main"), [["class", "skip"]], text("Skip"))),
    '<a href="#main" class="skip">Skip</a>',
  );
  assert.equal(s(aAttrs(null, [["class", "who"]], text("x"))), '<span class="who">x</span>');
  const js = Href.asset("assets/lib.js", 2);
  assert.equal(js.asStr(), "../../assets/lib.js");
  assert.equal(s(script(js)), '<script src="../../assets/lib.js" defer></script>');
  assert.equal(
    s(link("stylesheet", Href.asset("assets/style.css", 1))),
    '<link rel="stylesheet" href="../assets/style.css">',
  );
  assert.equal(
    s(link("preload-font", Href.asset("assets/instrument-sans.woff2", 0))),
    '<link rel="preload" href="assets/instrument-sans.woff2" as="font" type="font/woff2" crossorigin>',
  );
  assert.equal(
    s(link("icon", Href.asset("assets/favicon.svg", 1))),
    '<link rel="icon" type="image/svg+xml" href="../assets/favicon.svg">',
  );
  assert.equal(
    s(link("alternate-json", Href.internal("challenges.json", 1)!)),
    '<link rel="alternate" type="application/json" href="../challenges.json">',
  );
  assert.equal(
    s(link("alternate-markdown", Href.absolute("https://x.io/pq", "agent.md")!)),
    '<link rel="alternate" type="text/markdown" href="https://x.io/pq/agent.md">',
  );
  assert.equal(s(blankIcon()), '<link rel="icon" href="data:,">');
  const abs = Href.absolute("http://localhost:8001", "index.html")!;
  assert.equal(abs.asStr(), "http://localhost:8001/index.html");
  assert.ok(s(a(abs, EMPTY)).includes('rel="noopener noreferrer"'));
  assert.equal(Href.fragment("attempts").asStr(), "#attempts");

  // A run-time href never loads as a script, a style sheet or a font.
  const diff = Href.internal("diffs/t/mallory-xss.patch", 2)!;
  const user = Href.user("mallory")!;
  for (const h of [diff, user, gh, abs, local]) {
    assert.ok(panics(() => script(h)));
    assert.ok(panics(() => link("stylesheet", h)));
    assert.ok(panics(() => link("preload-font", h)));
  }
  assert.ok(panics(() => link("alternate-json", user)));
  assert.ok(panics(() => link("alternate-json", js)));
  assert.ok(panics(() => script(Href.asset("assets/style.css", 0))));
  assert.ok(panics(() => link("stylesheet", js)));
  // 404.html's assets: absolute under the base URL, by asset's own path rule.
  const css = Href.absoluteAsset("https://x.io/pq/", "assets/style.css")!;
  assert.equal(
    s(link("stylesheet", css)),
    '<link rel="stylesheet" href="https://x.io/pq/assets/style.css">',
  );
  const absJs = Href.absoluteAsset("http://localhost", "assets/lib.js")!;
  assert.equal(s(script(absJs)), '<script src="http://localhost/assets/lib.js" defer></script>');
  assert.ok(panics(() => link("stylesheet", absJs)));
  assert.ok(panics(() => link("alternate-json", css)));
  assert.equal(Href.absoluteAsset("javascript:x", "assets/style.css"), null);
  assert.equal(Href.absoluteAsset("https://u@x.io", "assets/style.css"), null);
  assert.ok(panics(() => Href.absoluteAsset("https://x.io", "diffs/x.js")));
  for (const bad of [
    "diffs/t/x.js",
    "assets/x.patch",
    "assets/x.html",
    "assets/../diffs/x.js",
    "x.js",
    "assets/",
    "/assets/x.js",
    "assets/X.js",
  ]) {
    assert.ok(panics(() => Href.asset(bad, 0)), bad);
  }
  assert.ok(panics(() => aAttrs(local, [["rel", "opener"]], EMPTY)));
});

test("avatars take only an avatar href", () => {
  const av = Href.avatar("alice-x", 40)!;
  assert.equal(av.asStr(), "https://avatars.githubusercontent.com/alice-x?s=40");
  assert.equal(
    s(avatar(av, "av", 20)),
    '<img class="av" src="https://avatars.githubusercontent.com/alice-x?s=40" alt="" width="20" height="20" loading="lazy" decoding="async" referrerpolicy="no-referrer">',
  );
  assert.equal(
    s(svgAvatar(av, "av", 1.25, -0.25, 10)),
    '<image class="av" href="https://avatars.githubusercontent.com/alice-x?s=40" x="1.2" y="-0.2" width="10.0" height="10.0"/>',
  );
  assert.equal(s(svgAvatar(av, "av", NaN, Infinity, 0.35)), '<image class="av" href="https://avatars.githubusercontent.com/alice-x?s=40" x="0.0" y="0.0" width="0.3" height="0.3"/>');
  assert.equal(Href.avatar("a/b", 40), null);
  assert.ok(panics(() => avatar(Href.user("alice")!, "av", 20)));
  assert.ok(panics(() => svgAvatar(Href.user("alice")!, "av", 0, 0, 1)));
  assert.ok(panics(() => avatar(av, 'a"b', 20)));
  assert.ok(panics(() => a(av, EMPTY)));
});

test("style data comes from typed builders", () => {
  const accent = (x: string) => parseRgb(x)!;
  assert.equal(
    accentCss(accent("#5b3fd1"), accent("#B4A6FF")),
    ":root{--accent:#5b3fd1}\n" +
      "@media screen and (prefers-color-scheme: dark){:root:not([data-theme=light]){--accent:#b4a6ff}}\n" +
      "@media screen{:root[data-theme=dark]{--accent:#b4a6ff}}\n",
  );
  assert.equal(
    s(cspMeta()),
    "<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; " +
      "script-src 'self'; style-src 'self'; img-src 'self' data: " +
      "https://avatars.githubusercontent.com; font-src 'self'; connect-src 'self'; " +
      "base-uri 'none'; form-action 'none'\">",
  );
  assert.equal(parseRgb("red"), null);
  assert.equal(parseRgb("#5b3fd1;}"), null);
  assert.equal(
    faviconSvg(accent("#0F6B7A")),
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><rect width="64" height="64" rx="14" fill="#0f6b7a"/><path d="M32 10 51 17v14c0 12-8 20-19 25-11-5-19-13-19-25V17z" fill="none" stroke="#fff" stroke-width="5" stroke-linejoin="round"/><path d="m23 32 6.5 6.5L42 26" fill="none" stroke="#fff" stroke-width="5" stroke-linecap="round" stroke-linejoin="round"/></svg>\n',
  );
});

test("site.toml links and pages share one rule", () => {
  for (const l of ["https://github.com/x\u200B", "https://github.com/x\u202E"]) {
    assert.equal(Href.github(l), null);
  }
});

test("a bad attribute value is left out, not a panic", () => {
  droppedAttrs();
  const hostile = '"><script>alert(1)</script>';
  const cases: [string, string, string][] = [
    ["p", "id", hostile],
    ["p", "class", "a<b"],
    ["p", "role", 'x"y'],
    ["rect", "fill", "url(#x)"],
    ["rect", "stroke", "var(--a);x"],
    ["label", "for", ""],
    ["button", "type", "submit"],
    ["p", "tabindex", "5"],
    ["input", "type", "file"],
  ];
  for (const [tag, attr, value] of cases) {
    const isVoid = ["meta", "hr", "br", "wbr", "col", "input"].includes(tag);
    const [body, expected] = isVoid
      ? [EMPTY, `<${tag} data-k="v">`]
      : [text("x"), `<${tag} data-k="v">x</${tag}>`];
    assert.equal(s(el(tag, [[attr, value], ["data-k", "v"]], body)), expected, `${tag} ${attr}`);
  }
  assert.equal(droppedAttrs(), 9);
  assert.equal(droppedAttrs(), 0);
  const local = Href.internal("index.html", 0)!;
  assert.equal(s(aAttrs(local, [["class", hostile]], text("t"))), '<a href="index.html">t</a>');
  assert.equal(droppedAttrs(), 1);
  assert.equal(
    s(el("p", [["id", "alice-x"], ["class", "who me"]], EMPTY)),
    '<p id="alice-x" class="who me"></p>',
  );
  assert.equal(droppedAttrs(), 0);
  const before = droppedSoFar();
  el("p", [["id", "a b!"]], EMPTY);
  assert.equal(droppedSoFar(), before + 1);
  droppedAttrs();
});

test("the scanner never trips on a multi-byte character", () => {
  for (const ch of ["—", "é", "≥", "−", "…", "🦀"]) {
    for (let n = 0; n < 40; n++) {
      const pad = "a".repeat(n);
      for (const str of [
        `<p>${pad}${ch}</p>`,
        `${pad}${ch}<p>`,
        `<p title="${pad}${ch}">x</p>`,
        `<p title="${pad}${ch}`,
        `<p data-x="${pad}${ch}"${pad}>`,
        `<!doctype html>${pad}${ch}<br>`,
        `<!doctyp${pad}${ch}`,
        `<${pad}${ch}>`,
        `</${pad}${ch}`,
        `<p${ch}>`,
        `<p ${ch}="x">`,
        `<rect fill="var(--${pad}${ch})"/>`,
        `<rect fill="#${pad}${ch}"/>`,
      ]) {
        assert.doesNotThrow(() => scan(str), str);
      }
    }
  }
  assert.equal(scan("<p>aaaaaaaaaaaé</p>"), null);
  assert.equal(scan("<p>abcdefghijk—</p>"), null);
});

test("run-time fragments are plain ids", () => {
  assert.equal(Href.fragmentId("f3")!.asStr(), "#f3");
  assert.equal(Href.fragmentId("a_b-C9")!.asStr(), "#a_b-C9");
  assert.ok(Href.fragmentId("a".repeat(100)) !== null);
  for (const bad of [
    "", "3f", "-a", "a b", 'a"b', "a#b", "a/b", "a.b", "javascript:x", "a\n", "a\u202E", "é", "a".repeat(101),
  ]) {
    assert.equal(Href.fragmentId(bad), null, JSON.stringify(bad));
  }
  assert.equal(s(a(Href.fragmentId("f0")!, text("x"))), '<a href="#f0">x</a>');
});

const HOSTILE_PATHS = [
  "", "/", "/etc", "//evil.io/x", "../x", "./x", "a/./b", "a/../b", "a/..", "a/.", "...", "a/b.", "a//b", "a/",
  "%2e%2e/x", "..%2fx", "%252e%252e/x", "a\\b", "..\\x", "javascript:alert(1)", "a/javascript:x",
  "data:text/html,x", "a/data:x", "a\rb", "a\nb", "a\tb", "a\0b", "a b", "a ", "a∕b", "a⁄b",
  "．．/x", "a․html", "a?b", "a#b", "a;b", "a\u202Eb", 'a"b',
];

test("internal and blob paths refuse hostile input", () => {
  assert.equal(HOSTILE_PATHS.length, 38);
  const repo = Repo.parse("Ryun1/cardano-pq-challenges")!;
  for (const bad of HOSTILE_PATHS) {
    assert.equal(Href.internal(bad, 1), null, JSON.stringify(bad));
    assert.equal(Href.blob(repo, bad), null, JSON.stringify(bad));
    assert.equal(Href.absolute("https://x.io", bad), null, JSON.stringify(bad));
  }
  const long = "a".repeat(513);
  assert.equal(Href.internal(long, 0), null);
  assert.equal(Href.blob(repo, long), null);
  assert.ok(Href.internal(long.slice(1), 0) !== null);
  assert.equal(Href.internal("a", 17), null);
  assert.equal(Href.internal("A.html", 0), null);
  assert.equal(Href.internal("feeds/x.json", 0)!.asStr(), "feeds/x.json");
  assert.equal(Href.internal("diffs/t/a_b.patch", 2)!.asStr(), "../../diffs/t/a_b.patch");
  assert.equal(
    Href.blob(repo, "THREAT_MODEL.md")!.asStr(),
    "https://github.com/Ryun1/cardano-pq-challenges/blob/main/THREAT_MODEL.md",
  );
  assert.ok(Href.blob(repo, ".github/workflows/x.yml") !== null);
  assert.equal(
    Href.propose(repo).asStr(),
    "https://github.com/Ryun1/cardano-pq-challenges/issues/new?template=propose-a-challenge.yml",
  );
});

test("github builders refuse hostile input", () => {
  const repo = Repo.parse("Ryun1/x")!;
  assert.equal(Href.pr(repo, 18446744073709551615n).asStr(), "https://github.com/Ryun1/x/pull/18446744073709551615");
  for (const bad of [
    "", "a", "/x", "x/", "a/b/c", "a/.", "a/..", "../b", "a b/c", "a/b c", "a/b\n", "a\\b/c", "a/b%2fc",
    "javascript:alert(1)/x", "a/javascript:x", "a/data:x", "a/b?c", "a/b#c", "a/b\u202E", "a∕b", "-.-/x\0",
  ]) {
    assert.equal(Repo.parse(bad), null, JSON.stringify(bad));
  }
  assert.equal(Repo.parse(`${"a".repeat(40)}/x`), null);
  assert.ok(Repo.parse(`${"a".repeat(39)}/x`) !== null);

  const sha = "0123456789abcdef0123456789abcdef01234567";
  assert.equal(Href.commit(repo, sha)!.asStr(), `https://github.com/Ryun1/x/commit/${sha}`);
  for (const bad of [
    "", "HEAD", sha.slice(1), `${sha}0`, sha.toUpperCase(), `${sha.slice(1)}g`, `${sha.slice(1)}\n`,
    `${sha.slice(1)}/`, `..${sha.slice(2)}`,
  ]) {
    assert.equal(Href.commit(repo, bad), null, JSON.stringify(bad));
  }

  assert.equal(Href.user("Alice-1")!.asStr(), "https://github.com/Alice-1");
  assert.ok(Href.user("a".repeat(39)) !== null);
  for (const bad of [
    "", "a".repeat(40), "a/b", "..", ".", "a.b", "a_b", "a b", "alice\n", "alice\r", "a\tb", "a\0", "%2e%2e",
    "аlice", "javascript:x", "data:x", "a?b", "a#b", "a\\b", "//x", "x\u202E", "alice ",
  ]) {
    assert.equal(Href.user(bad), null, JSON.stringify(bad));
  }

  assert.ok(Href.github("https://github.com/Ryun1/x") !== null);
  for (const bad of [
    "", "javascript:alert(1)", "data:text/html,x", "http://github.com/x", "HTTPS://github.com/x", "//github.com/x",
    "https://github.com", "https://github.com.evil.io/x", "https://github.com@evil.io/x", " https://github.com/x",
    "https://github.com/x y", "https://github.com/x\ny", "https://github.com/x\r", "https://github.com/x\t",
    "https://github.com/x\0", "https://github.com/\\evil.io", "https://github.com/x\u202E",
    "https://github.com/x\u200B", 'https://github.com/x"><script>', `https://github.com/${"a".repeat(200)}`,
  ]) {
    assert.equal(Href.github(bad), null, JSON.stringify(bad));
  }
});

test("external links keep to the https allowlist", () => {
  assert.equal(hrefStr(Href.external("https://example.org/a?b=c#d")), "https://example.org/a?b=c#d");
  for (const bad of [
    "http://example.org", "https://example", "https://.example.org", "https://example.org.", "https://u@example.org",
    "https://example.org/é", 'https://example.org/"', `https://example.org/${"a".repeat(300)}`,
  ]) {
    assert.equal(Href.external(bad), null, JSON.stringify(bad));
  }
});

test("absolute links need a plain http base", () => {
  assert.equal(Href.absolute("https://x.io/pq//", "a.html")!.asStr(), "https://x.io/pq/a.html");
  for (const bad of [
    "", "javascript:x", "data:text/html,x", "ftp://x.io", "//x.io", "x.io", "HTTPS://x.io", "https://", "https:///x",
    "https://user:pw@x.io", "https://user@x.io/pq", "https://x.io/a@b", "https://x.io/?q=1", "https://x.io/#f",
    "https://x.io/a b", "https://x.io/\n", "https://x.io\t", "https://x.io\0", "https://x.io\u202E/",
    "https://x.io\\y", 'https://x.io/"><script>',
  ]) {
    assert.equal(Href.absolute(bad, "a.html"), null, JSON.stringify(bad));
  }
});

test("tables", () => {
  assert.equal(s(caption(text("C"), true)), "<caption>C</caption>");
  assert.equal(s(caption(text("C"), false)), '<caption class="vh">C</caption>');
  const wrapped = s(tableWrap("Attempts", lit("<table></table>")));
  assert.equal(
    wrapped,
    '<div class="table-wrap" tabindex="0" role="region" aria-label="Attempts, scrolls sideways"><table></table></div>',
  );
  assert.equal(
    s(wrappedTable("grid", "Scores", lit("<tbody></tbody>"))),
    '<div class="table-wrap" tabindex="0" role="region" aria-label="Scores, scrolls sideways"><table class="grid"><caption class="vh">Scores</caption><tbody></tbody></table></div>',
  );
  const t = stackTable(
    "runs",
    caption(text("Runs"), true),
    stackCol(text("Who")),
    stackRow([["data-status", "ok"]], concat([stackRowHead(text("a")), stackCell("Score", "num", text("1")), stackCell("Note", "", text("n"))])),
  );
  assert.equal(
    s(t),
    '<table class="runs stack" role="table"><caption>Runs</caption><thead role="rowgroup"><tr role="row"><th scope="col" role="columnheader">Who</th></tr></thead><tbody role="rowgroup"><tr data-status="ok" role="row"><th scope="row" role="rowheader">a</th><td class="num" role="cell" data-label="Score">1</td><td role="cell" data-label="Note">n</td></tr></tbody></table>',
  );
});

// A forged value of the Html type cannot be made without html.ts (compile-time check).
test("Html is branded", () => {
  // @ts-expect-error a plain object is not Html
  const forged: Html = { __html: "<script>" };
  assert.ok(forged);
});
