// Port of cb 0.6.3 pages/art.rs `mod tests`, plus `seed("aiken-lms")` (computed with rustc from a
// verbatim copy of `seed`) and a byte comparison of three meshes and a shield against the Rust
// output (SHA-256 digests below, from a standalone rustc build of art.rs).
// Skipped: the `structure_problems` half of `art_never_uses_style_and_passes_the_structure_check`
// (layout's structure_problems is Task 18's; its `style=` / `clipPath` half is ported).
import { test } from "node:test";
import assert from "node:assert/strict";
import { CROWN, mesh, seed, shield, shieldOutline, term } from "../src/art.ts";
import type { Mode } from "../src/art.ts";
import { createHash } from "node:crypto";
import { htmlStr } from "../src/html.ts";
import type { Html } from "../src/html.ts";

type P = [number, number];

/** Every value of `attr="…"` in `s`. */
function values(s: string, attr: string): string[] {
  const pat = ` ${attr}="`;
  const out: string[] = [];
  let i = s.indexOf(pat);
  while (i >= 0) {
    const rest = s.slice(i + pat.length);
    out.push(rest.slice(0, rest.indexOf('"')));
    i = s.indexOf(pat, i + 1);
  }
  return out;
}

/** The vertices of each `<polygon>` in `s`. */
function polygons(s: string): P[][] {
  return values(s, "points").map((p) => p.split(" ").map((xy) => xy.split(",").map(Number) as P));
}

const count = (s: string, pat: string): number => s.split(pat).length - 1;
const sampleTerm = (typed: boolean): Html =>
  term(
    "~/cardano-pq-challenges",
    [
      ["dim", "$ cb score aiken-lms"],
      ["ok", "✓ verify   217/217 fresh cases"],
      ["", "  fee      0.185 ₳ per check"],
    ],
    typed,
  );
const S = htmlStr;

test("seed is FNV-1a 64", () => {
  assert.equal(seed(""), 0xcbf2_9ce4_8422_2325n);
  assert.equal(seed("a"), 0xaf63_dc4c_8601_ec8cn);
  assert.equal(seed("foobar"), 0x8594_4171_f739_67e8n);
  // From rustc, running the Rust `seed` verbatim.
  assert.equal(seed("aiken-lms"), 16466482614814607278n);
  assert.equal(seed("hub"), 3680577898759436588n);
});

test("mesh is deterministic", () => {
  for (const mode of ["wire", "fill"] as Mode[]) {
    const a = S(mesh(800, 520, 12, 8, seed("hub"), mode, "bgmesh"));
    const b = S(mesh(800, 520, 12, 8, seed("hub"), mode, "bgmesh"));
    const c = S(mesh(800, 520, 12, 8, seed("people"), mode, "bgmesh"));
    assert.equal(a, b);
    assert.notEqual(a, c);
  }
  assert.equal(S(shield(5n)), S(shield(5n)));
  assert.notEqual(S(shield(5n)), S(shield(9n)));
  // A zero seed is not xorshift's fixed point.
  assert.notEqual(S(mesh(100, 100, 3, 3, 0n, "wire", "m")), S(mesh(100, 100, 3, 3, 1n, "wire", "m")));
});

test("mesh draws two triangles a cell and some dots", () => {
  const wire = S(mesh(800, 520, 12, 8, seed("hub"), "wire", "bgmesh"));
  assert.ok(wire.startsWith('<svg class="bgmesh" aria-hidden="true" focusable="false" viewBox="0 0 800 520"'));
  assert.equal(polygons(wire).length, 12 * 8 * 2);
  assert.ok(polygons(wire).every((p) => p.length === 3));
  // About 1 in 7 of the 77 inner vertices.
  const dots = count(wire, "<circle");
  assert.ok(dots >= 3 && dots <= 25, `${dots} dots`);
  assert.ok(!wire.includes(' class="f'));

  const fill = S(mesh(230, 258, 5, 6, 5n, "fill", "facets"));
  assert.equal(polygons(fill).length, 5 * 6 * 2);
  assert.equal(count(fill, "<circle"), 0);
  const classes = values(fill, "class");
  assert.ok(classes.slice(1).every((c) => ["f0", "f1", "f2", "f3", "f4", "f5"].includes(c)));
  // Every vertex is inside the box.
  for (const p of [...polygons(wire), ...polygons(fill)]) {
    for (const [x, y] of p) assert.ok(x >= 0 && x <= 800 && y >= 0 && y <= 520);
  }
});

test("art never uses style or clipPath", () => {
  const arts = [
    mesh(800, 520, 12, 8, 11n, "wire", "bgmesh"),
    mesh(500, 360, 9, 6, 23n, "fill", "meshwrap"),
    shield(5n),
    sampleTerm(true),
    sampleTerm(false),
  ];
  for (const a of arts) {
    const s = S(a);
    assert.ok(!s.includes("style="), s);
    assert.ok(!s.includes("clipPath") && !s.includes("clip-path"), s);
  }
});

test("coordinates have at most one decimal", () => {
  const arts = [
    S(mesh(800, 520, 12, 8, 11n, "wire", "bgmesh")),
    S(mesh(333, 217, 7, 5, 3n, "fill", "m")),
    S(shield(9n)),
  ];
  for (const s of arts) {
    const numbers: string[] = [];
    for (const attr of ["points", "cx", "cy", "r", "x", "y"]) {
      for (const v of values(s, attr)) numbers.push(...v.split(/[ ,]/));
    }
    assert.ok(numbers.length > 50);
    for (const n of numbers) {
      const dot = n.indexOf(".");
      assert.ok((dot < 0 ? 0 : n.length - dot - 1) <= 1, n);
      assert.ok(Number.isFinite(Number(n)), n);
    }
  }
});

/** Whether (x, y) is inside the shield (even-odd ray casting on the outline). */
function inShield(x: number, y: number): boolean {
  const o = shieldOutline();
  let inside = false;
  o.forEach(([xi, yi], k) => {
    const [xj, yj] = o[(k + o.length - 1) % o.length]!;
    if (yi > y !== yj > y && x < ((xj - xi) * (y - yi)) / (yj - yi) + xi) inside = !inside;
  });
  return inside;
}

test("inShield reads the outline", () => {
  assert.ok(inShield(115, 130));
  assert.ok(inShield(20, 45));
  assert.ok(inShield(115, 248));
  assert.ok(!inShield(5, 5));
  assert.ok(!inShield(225, 250));
  assert.ok(!inShield(115, 3));
  assert.ok(!inShield(40, 240));
});

test("shield facets lie inside the shield and fill it", () => {
  const outline = shieldOutline() as P[];
  // Distance from p to the outline's nearest edge.
  const toEdge = (p: P): number => {
    let best = Infinity;
    for (let k = 0; k < outline.length; k++) {
      const a = outline[k]!;
      const b = outline[(k + 1) % outline.length]!;
      const [dx, dy] = [b[0] - a[0], b[1] - a[1]];
      let t = ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy);
      t = Math.min(Math.max(t, 0), 1);
      best = Math.min(best, Math.hypot(p[0] - a[0] - t * dx, p[1] - a[1] - t * dy));
    }
    return best;
  };
  const area = (p: P[]): number => {
    let sum = 0;
    for (let k = 0; k < p.length; k++) {
      const a = p[k]!;
      const b = p[(k + 1) % p.length]!;
      sum += a[0] * b[1] - b[0] * a[1];
    }
    return Math.abs(sum) / 2;
  };
  for (const sd of [1n, 5n, 9n, seed("how"), seed("people")]) {
    const svg = S(shield(sd));
    const facets = polygons(svg);
    assert.ok(facets.length >= 40 && facets.length <= 60, `${facets.length} kept`);
    for (const f of facets) {
      // A triangle, plus at most one vertex for each outline vertex it takes in.
      assert.ok(f.length >= 3 && f.length <= 3 + outline.length, JSON.stringify(f));
      for (const [x, y] of f) assert.ok(inShield(x, y) || toEdge([x, y]) <= 0.1, `(${x}, ${y}) outside by ${toEdge([x, y])}`);
    }
    // No gaps and no overlap: the facets cover the shield.
    const covered = facets.reduce((n, f) => n + area(f), 0);
    assert.ok(Math.abs(covered / area(outline) - 1) < 0.005, String(covered));
    assert.equal(count(svg, '<path class="rim"'), 1);
    assert.ok(svg.includes('<text class="shieldtext"'));
    assert.ok(svg.includes(">pq</text></svg>"));
  }
});

test("shield clipping never shifts the draws", () => {
  // Every facet has its class whether or not it is kept, so the shield's classes are the fill
  // mesh's for the same seed, in order, less the facets clipped away.
  const full = S(mesh(230, 258, 5, 6, 5n, "fill", "m"));
  const fullClasses = values(full, "class").slice(1);
  const kept = values(S(shield(5n)), "class").filter((c) => c.startsWith("f"));
  let i = 0;
  assert.ok(
    kept.every((k) => {
      while (i < fullClasses.length) if (fullClasses[i++] === k) return true;
      return false;
    }),
  );
});

test("term is a figure with a title bar", () => {
  const s = S(sampleTerm(false));
  assert.ok(s.startsWith('<figure class="term"><div class="bar">'), s);
  assert.ok(s.includes("<span>~/cardano-pq-challenges</span>"));
  assert.ok(!s.includes("cursor") && !s.includes("ln1"));
  assert.ok(s.includes('<span class="dim">$ cb score aiken-lms</span>\n'));
  // A line without a class is bare text.
  assert.ok(s.includes("\n  fee      0.185 ₳ per check</pre>"), s);

  const t = S(sampleTerm(true));
  assert.ok(t.includes('<span class="ln ln1 dim">$ cb score aiken-lms\n</span>'));
  assert.ok(t.includes('<span class="ln ln2 ok">'));
  assert.ok(t.includes('<span class="ln ln3">  fee'));
  assert.ok(t.includes('</span><span class="cursor"></span></pre></figure>'), t);
});

test("a typed term has at most eight lines", () => {
  const lines: [string, string][] = Array.from({ length: 9 }, (_, i) => ["dim", String(i)]);
  assert.throws(() => term("t", lines, true), /at most 8/);
});

test("term escapes its lines", () => {
  for (const typed of [false, true]) {
    const s = S(term("<i>", [["ok", "<b>"], ["", "&"]], typed));
    assert.ok(s.includes("&lt;b&gt;") && s.includes("&amp;"), s);
    assert.ok(s.includes("<span>&lt;i&gt;</span>"), s);
    assert.ok(!s.includes("<b>"));
  }
});

test("the ASCII art is the spike's", () => {
  assert.equal(CROWN.split("\n").length, 6);
  assert.ok(CROWN.includes("◆"));
  assert.ok(!/[<>&]/.test(CROWN));
});

test("meshes and the shield match the Rust bytes", () => {
  const sha = (h: Html): string => createHash("sha256").update(S(h)).digest("hex");
  assert.equal(sha(mesh(800, 520, 12, 8, seed("hub"), "fill", "m")), "d56b93b2c27e8daffe42196d8f70bf13c5e6ad556d9634c9e4a3c3b0a3199858");
  assert.equal(sha(mesh(800, 520, 12, 8, seed("hub"), "wire", "m")), "9a7544da534a6a3a4ec6fa5cc0d4b23c371517758e1b4ea0463ad19a2c5fea31");
  assert.equal(sha(mesh(333, 217, 7, 5, 3n, "fill", "m")), "4b4f25e2aac5477b2fea223d5defbeb75663401b8a62f94d9c5dde191c1a7ef6");
  assert.equal(sha(shield(seed("how"))), "821097a86074bb7aa0caea18232614fcf0a50bdced871505ec48707be4d1e1b3");
  assert.equal(sha(shield(9n)), "71fd80a9be19de730a45014d9ce0a1b39c7b440598bf3ab42ea4c8dce8ef545d");
  assert.equal(sha(mesh(100, 100, 3, 3, 0n, "wire", "m")), "b4e10f905e52d2232404bbfcef57a92473e28f182fa0b3b5c4fe825533eb7635");
});
