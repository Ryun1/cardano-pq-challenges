// The site's decorative art (cb 0.6.3 pages/art.rs): a low-poly triangle mesh (a wire background
// or faceted fill), the "pq" shield, a terminal window, and the ASCII crown.
//
// Everything is markup built with html.ts and classes styled in `style.css`: no `style` attribute
// and no `clipPath` (neither is allowed). Rendering is deterministic: a mesh is seeded with
// `seed` (FNV-1a of the page and slug) through an xorshift64* generator, and every coordinate is
// rounded to one decimal, so the same input always writes the same bytes. Each SVG is
// `aria-hidden`: it is decoration only.
import { concat, EMPTY, el, text, type Html } from "./html.ts";
import { rustFixed } from "./rustfmt.ts";
import { rustTrimEnd } from "./text.ts";

/** How `mesh` draws its triangles: `wire` is outlines with a dot on about 1 in 7 inner vertices;
 * `fill` is facets, each with a class `f0`…`f5` (two tones per third of the height). */
export type Mode = "wire" | "fill";

const MASK = 0xffff_ffff_ffff_ffffn;

/** FNV-1a, 64-bit, over the UTF-8 bytes: the same on every platform. */
export function seed(s: string): bigint {
  let h = 0xcbf2_9ce4_8422_2325n;
  for (const b of new TextEncoder().encode(s)) {
    h = ((h ^ BigInt(b)) * 0x0000_0100_0000_01b3n) & MASK;
  }
  return h;
}

/** xorshift64*: uniform numbers in `[0, 1)` from a 64-bit seed. */
class Rng {
  private s: bigint;
  constructor(seed: bigint) {
    // Zero is xorshift's fixed point; any other start will do.
    const v = seed & MASK;
    this.s = v === 0n ? 0x9e37_79b9_7f4a_7c15n : v;
  }

  next(): number {
    let x = this.s;
    x ^= x >> 12n;
    x ^= (x << 25n) & MASK;
    x ^= x >> 27n;
    this.s = x;
    // The top 53 bits, as a fraction.
    return Number(((x * 0x2545_f491_4f6c_dd1dn) & MASK) >> 11n) / 9007199254740992;
  }
}

/** `f64::round`: halves away from zero. */
const roundAway = (x: number): number => (x < 0 ? -Math.round(-x) : Math.round(x));

/** `f64::clamp` (comparisons, so NaN and -0 pass through as in Rust). */
function clamp(v: number, lo: number, hi: number): number {
  let x = v;
  if (x < lo) x = lo;
  if (x > hi) x = hi;
  return x;
}

/** `v` rounded to one decimal. */
function round1(v: number): number {
  return roundAway(v * 10) / 10;
}

type Pt = readonly [number, number];

function points(t: readonly Pt[]): string {
  return t.map(([x, y]) => `${rustFixed(x, 1)},${rustFixed(y, 1)}`).join(" ");
}

/** `f64::signum`. */
function signum(v: number): number {
  if (Number.isNaN(v)) return NaN;
  return v < 0 || Object.is(v, -0) ? -1 : 1;
}

/** `poly` clipped to the convex polygon `clip` (Sutherland–Hodgman), its vertices rounded to one
 * decimal with repeats dropped; empty when fewer than three distinct vertices remain. */
function clipConvex(poly: readonly Pt[], clip: readonly Pt[]): Pt[] {
  const cross = (a: Pt, b: Pt, p: Pt): number => (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
  // Twice the signed area: which side of each edge is inside.
  let sum = -0;
  for (let k = 0; k < clip.length; k++) {
    const a = clip[k]!;
    const b = clip[(k + 1) % clip.length]!;
    sum += a[0] * b[1] - b[0] * a[1];
  }
  const turn = signum(sum);
  let out: Pt[] = poly.slice();
  for (let k = 0; k < clip.length; k++) {
    const a = clip[k]!;
    const b = clip[(k + 1) % clip.length]!;
    const input = out;
    out = [];
    input.forEach((p, n) => {
      const prev = input[(n + input.length - 1) % input.length]!;
      const sp = turn * cross(a, b, p);
      const sq = turn * cross(a, b, prev);
      if (sp >= 0 !== sq >= 0) {
        const t = sq / (sq - sp);
        out.push([prev[0] + t * (p[0] - prev[0]), prev[1] + t * (p[1] - prev[1])]);
      }
      if (sp >= 0) out.push(p);
    });
    if (out.length === 0) return out;
  }
  const kept: Pt[] = [];
  for (const [x, y] of out) {
    const p: Pt = [round1(x), round1(y)];
    const last = kept[kept.length - 1];
    if (last === undefined || last[0] !== p[0] || last[1] !== p[1]) kept.push(p);
  }
  if (kept.length > 1) {
    const f = kept[0]!;
    const l = kept[kept.length - 1]!;
    if (f[0] === l[0] && f[1] === l[1]) kept.pop();
  }
  if (kept.length < 3) kept.length = 0;
  return kept;
}

const CLASSES = ["f0", "f1", "f2", "f3", "f4", "f5"] as const;

/** The spike's `mesh()`: a `cols` × `rows` grid over `w` × `h` whose inner vertices are jittered
 * by up to 40% of a cell, each cell cut into two triangles along a diagonal the generator picks.
 * With `clip` (a convex polygon), each triangle is clipped to it and dropped when nothing is
 * left; the generator's draws do not depend on what is kept. */
function facets([w, h, cols, rows]: readonly [number, number, number, number], sd: bigint, mode: Mode, clip: readonly Pt[] | null): Html {
  const r = new Rng(sd);
  const cw = w / cols;
  const ch = h / rows;
  const grid: Pt[][] = [];
  for (let j = 0; j <= rows; j++) {
    const row: Pt[] = [];
    for (let i = 0; i <= cols; i++) {
      const dx = i === 0 || i === cols ? 0 : (r.next() - 0.5) * cw * 0.8;
      const dy = j === 0 || j === rows ? 0 : (r.next() - 0.5) * ch * 0.8;
      row.push([clamp(round1(i * cw + dx), 0, w), clamp(round1(j * ch + dy), 0, h)]);
    }
    grid.push(row);
  }
  const out: Html[] = [];
  const tri = (t: [Pt, Pt, Pt]): void => {
    const cy = (t[0][1] + t[1][1] + t[2][1]) / 3;
    // Drawn before clipping, so the sequence never depends on what is kept.
    let cls: string | null = null;
    if (mode === "fill") {
      const band = Math.min(satUsize((3 * cy) / h), 2);
      cls = CLASSES[2 * band + (r.next() < 0.5 ? 1 : 0)]!;
    }
    const poly = clip !== null ? clipConvex(t, clip) : t;
    if (poly.length === 0) return;
    const pts = points(poly);
    out.push(el("polygon", cls !== null ? [["class", cls], ["points", pts]] : [["points", pts]], EMPTY));
  };
  for (let j = 0; j < rows; j++) {
    for (let i = 0; i < cols; i++) {
      const p = grid[j]![i]!;
      const q = grid[j]![i + 1]!;
      const u = grid[j + 1]![i]!;
      const v = grid[j + 1]![i + 1]!;
      if (r.next() < 0.5) {
        tri([p, q, v]);
        tri([p, v, u]);
      } else {
        tri([p, q, u]);
        tri([q, v, u]);
      }
    }
  }
  if (mode === "wire") {
    for (const row of grid.slice(1, rows)) {
      for (const [x, y] of row.slice(1, cols)) {
        if (r.next() < 1 / 7) {
          const rad = round1(1.5 + r.next() * 1.5);
          out.push(el("circle", [["cx", rustFixed(x, 1)], ["cy", rustFixed(y, 1)], ["r", rustFixed(rad, 1)]], EMPTY));
        }
      }
    }
  }
  return concat(out);
}

/** Rust's `as usize` on an f64: truncates, saturates, and maps NaN to 0. */
function satUsize(v: number): number {
  if (Number.isNaN(v) || v <= 0) return 0;
  return Math.trunc(v);
}

/** A `w` × `h` SVG of class `cls` (`viewBox="0 0 w h"`, covering its box: `xMidYMid slice`)
 * holding a mesh of `cols` × `rows` cells, each two triangles. See `Mode`. */
export function mesh(w: number, h: number, cols: number, rows: number, sd: bigint, mode: Mode, cls: string): Html {
  return el(
    "svg",
    [
      ["class", cls],
      ["aria-hidden", "true"],
      ["focusable", "false"],
      ["viewBox", `0 0 ${w} ${h}`],
      ["preserveAspectRatio", "xMidYMid slice"],
    ],
    facets([w, h, cols, rows], sd, mode, null),
  );
}

/** The shield's outline in its 230 × 258 box. */
const SHIELD = "M115 6 L214 40 L206 142 C198 196 152 232 115 252 C78 232 32 196 24 142 L16 40 Z";

/** `SHIELD` as a convex polygon, its two curves cut into 16 segments each (chords, so the polygon
 * lies just inside the curved rim). */
export function shieldOutline(): Pt[] {
  const cubic = (p0: Pt, p1: Pt, p2: Pt, p3: Pt): Pt[] => {
    const res: Pt[] = [];
    for (let k = 1; k <= 16; k++) {
      const t = k / 16;
      const s = 1 - t;
      const [a, b, c, d] = [s * s * s, 3 * s * s * t, 3 * s * t * t, t * t * t];
      res.push([a * p0[0] + b * p1[0] + c * p2[0] + d * p3[0], a * p0[1] + b * p1[1] + c * p2[1] + d * p3[1]]);
    }
    return res;
  };
  return [
    [115, 6],
    [214, 40],
    [206, 142],
    ...cubic([206, 142], [198, 196], [152, 232], [115, 252]),
    ...cubic([115, 252], [78, 232], [32, 196], [24, 142]),
    [16, 40],
  ];
}

/** The "pq" shield: a 5 × 6 fill mesh, each facet clipped to `shieldOutline` here, in place of a
 * `clipPath`, which is not allowed (a polygon of at least 3 vertices, more where it meets the
 * curves), then the rim (`path.rim`) and the text (`text.shieldtext`). */
export function shield(sd: bigint): Html {
  const body = concat([
    facets([230, 258, 5, 6], sd, "fill", shieldOutline()),
    el("path", [["class", "rim"], ["d", SHIELD]], EMPTY),
    el("text", [["class", "shieldtext"], ["x", "115"], ["y", "140"], ["text-anchor", "middle"]], text("pq")),
  ]);
  return el(
    "svg",
    [
      ["class", "shield"],
      ["aria-hidden", "true"],
      ["focusable", "false"],
      ["viewBox", "0 0 230 258"],
    ],
    body,
  );
}

/** A terminal window, `figure.term`: a title bar (three dots and `title`), then `lines` in a
 * `<pre>`, each `[class, text]` (an empty class: bare text). With `typed`, line *i* (from 1; at
 * most 8) is `span.ln.ln{i}`, which `style.css` shows one after another, and a blinking
 * `span.cursor` follows the last; without, the lines are joined by newlines. Each typed line
 * ends in a newline inside its span, so copied text, the page without CSS and a screen reader
 * keep the lines apart.
 *
 * `title` and the lines are site-authored text, escaped with `text`: participant text (a login,
 * a summary) must go through `untrusted` first and is not for this window as it is. */
export function term(title: string, lines: readonly (readonly [string, string])[], typed: boolean): Html {
  if (typed && lines.length > 8) throw new Error("term: a typed window has at most 8 lines");
  const pre: Html[] = [];
  lines.forEach(([cls, line], i) => {
    if (typed) {
      pre.push(el("span", [["class", rustTrimEnd(`ln ln${i + 1} ${cls}`)]], text(`${line}\n`)));
    } else {
      if (i > 0) pre.push(text("\n"));
      pre.push(cls === "" ? text(line) : el("span", [["class", cls]], text(line)));
    }
  });
  if (typed) pre.push(el("span", [["class", "cursor"]], EMPTY));
  const dot = (): Html => el("i", [], EMPTY);
  const bar = el("div", [["class", "bar"]], concat([dot(), dot(), dot(), el("span", [], text(title))]));
  return el("figure", [["class", "term"]], concat([bar, el("pre", [["tabindex", "0"]], concat(pre))]));
}

/** The People page's crown. */
export const CROWN = String.raw`    ·      ✦      ·
   /\     /\     /\
  /  \   /  \   /  \
 /    \_/    \_/    \
 |  ◆      ◆      ◆  |
 |___________________|`;
