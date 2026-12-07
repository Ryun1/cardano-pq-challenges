// The challenge page's record chart (cb 0.6.3 pages/chart.rs), as inline SVG built with html.ts: a
// step line of records over time over its area, hollow dots for the other scored attempts, ticks
// for failed checks, the bar as a dashed line, and the cost per check in ada on the right.
//
// Every coordinate is computed here from numbers and printed with one decimal, so the output is
// deterministic and never holds a data string; text from a submission (ids, logins) reaches only
// `<title>` elements, through `untrustedPlain`. Values that are not finite and times that do not
// parse are left out, never drawn as `NaN`. Better is always down, whatever the direction:
// progress runs down and to the right. The look is `style.css`'s, by class: no presentation
// attribute.
import { ada, adaCost, isCommit } from "./data.ts";
import { concat, EMPTY, el, Href, svgAvatar, text, untrustedPlain, type Html } from "./html.ts";
import { arr, finite, get, strOf, type Json } from "./json.ts";
import { epoch, minus, outcome, recordIsBaseline, targetText, utc, valueText, ymd } from "./num.ts";
import { rustExp, rustFixed } from "./rustfmt.ts";
import { rustTrim, splitWhitespace } from "./text.ts";

/** The chart's two sizes: CSS shows one of them. `wide` is 720×260, `narrow` 360×240. */
export type ChartSize = "wide" | "narrow";

/** One point: seconds since 1970, value, its `<title>`, and whether the value is only a PR claim
 * (patch mode: a submission whose newest scored entry was not measured on main). `by` is who made
 * it (a login), for the avatar drawn at it; empty for the baseline. */
type Pt = { t: number; v: number; title: string; claim: boolean; by: string };

type Series = {
  /** The baseline first, then each record (`promoted`), in time order. */
  records: Pt[];
  /** Patch mode: the newest scored entry of each submission (id, else commit) that never became
   * the record. In place: each scored promotion-stage entry that is not a record. */
  tries: Pt[];
  /** `rejected` entries, PR-stage (patch mode) or promotion-stage (in place): [time, title]. */
  fails: [number, string][];
  toBeat: number | null;
  /** End of the time axis: `generated_at` (open), else the newest point. */
  now: number;
};

/** Said in the chart's text (its accessible description and the note under it) when a point is a
 * value claimed at the pull request: such a point is drawn as a dashed hollow dot (`pt-claim`),
 * and its tooltip says "(claim, not measured on main)". */
export const CLAIM_NOTE = "A dashed dot is a value claimed at the pull request, not measured on main.";

const isPatch = (c: Json): boolean => get(c, "submission_mode") === "patch";

/** `valueText` with U+2212 for minus, as the page prints numbers. */
const vt = (c: Json, v: number | null): string => minus(valueText(c, v));

/** Rust `f64::max`/`min` (a NaN operand loses). */
const fmax = (a: number, b: number): number => (Number.isNaN(a) ? b : Number.isNaN(b) ? a : Math.max(a, b));
const fmin = (a: number, b: number): number => (Number.isNaN(a) ? b : Number.isNaN(b) ? a : Math.min(a, b));

/** `f64::round`: halves away from zero. */
const roundAway = (x: number): number => (x < 0 ? -Math.round(-x) : Math.round(x));

/** `f64::clamp`. */
function clamp(v: number, lo: number, hi: number): number {
  let x = v;
  if (x < lo) x = lo;
  if (x > hi) x = hi;
  return x;
}

const F64_MAX = Number.MAX_VALUE;

/** `f64::is_normal`. */
const isNormal = (v: number): boolean => Number.isFinite(v) && Math.abs(v) >= 2.2250738585072014e-308;

/** How a point names its submitter: the id, a commit's first 7 digits, else the login. */
function who(a: Json): string {
  const id = strOf(get(a, "submission"));
  const commit = strOf(get(a, "commit"));
  if (id !== "") return id;
  if (isCommit(commit)) return commit.slice(0, 7);
  return strOf(get(a, "by"));
}

/** `Record: 1.3418, alice-unrolled, 2026-12-03 11:00 UTC`; a value from a PR-stage entry reads
 * `1.3601 (claim, not measured on main)`, as the lineage marks a claim. */
function pointTitle(c: Json, word: string, v: number | null, a: Json): string {
  let s = word;
  if (v !== null) {
    s += ": " + vt(c, v);
    if (get(a, "stage") !== "promotion") s += " (claim, not measured on main)";
  }
  for (const part of [who(a), utc(strOf(get(a, "at")))]) {
    if (rustTrim(part) !== "") s += ", " + part;
  }
  return s;
}

function keyOf(a: Json): string {
  const id = strOf(get(a, "submission"));
  return id === "" ? strOf(get(a, "commit")) : id;
}

function series(c: Json, generatedAt: string): Series | null {
  const base = finite(get(c, "baseline", "value"));
  if (base === null) return null;
  const attempts = arr(get(c, "attempts"));
  const at = (a: Json): number | null => epoch(strOf(get(a, "at")));

  const records: Pt[] = [];
  const triesK: [string, Pt][] = [];
  const fails: [number, string][] = [];
  const patch = isPatch(c);
  const promoted = attempts.filter((a) => get(a, "status") === "promoted").map(keyOf).filter((k) => k !== "");
  // Attempts are newest first: the first scored entry of an id is its newest.
  attempts.forEach((a, idx) => {
    const status = strOf(get(a, "status"));
    const stage = strOf(get(a, "stage"));
    const t = at(a);
    if (t === null) return;
    const v = finite(get(a, "value"));
    const word = outcome(stage, status)[1];
    const by = strOf(get(a, "by"));
    if (status === "promoted") {
      if (v !== null) records.push({ t, v, title: pointTitle(c, word, v, a), claim: false, by });
    } else if ((status === "valid_claim_better" || status === "valid_not_promoted") && patch) {
      const key = keyOf(a);
      if (v === null) return;
      if (promoted.includes(key) || (key !== "" && triesK.some(([k]) => k === key))) return;
      // A later decision on main (newer, so already seen) names the outcome.
      const later =
        key === ""
          ? undefined
          : attempts.slice(0, idx).find((b) => keyOf(b) === key && get(b, "stage") === "promotion");
      const w = later !== undefined ? outcome("promotion", strOf(get(later, "status")))[1] : word;
      triesK.push([key, { t, v, title: pointTitle(c, w, v, a), claim: stage !== "promotion", by }]);
    } else if (status === "rejected" && (stage === "promotion") !== patch) {
      // Patch mode: failed PR checks; in place: rejections on main.
      fails.push([t, pointTitle(c, word, null, a)]);
    } else if (status === "rejected" || status === "infra_failed") {
      // not drawn
    } else if (!patch && stage === "promotion") {
      // In place: every other scored decision on main (e.g. a merge that did not clear the bar
      // and was reverted), one dot per entry: its main commit is its own.
      if (v !== null) triesK.push(["", { t, v, title: pointTitle(c, word, v, a), claim: false, by }]);
    }
  });
  const times: number[] = [...records.map((p) => p.t), ...triesK.map(([, p]) => p.t), ...fails.map((f) => f[0])];
  const baseEntry = attempts.find((a) => get(a, "status") === "baseline" && at(a) !== null);
  const baseT =
    (baseEntry !== undefined ? at(baseEntry) : null) ??
    epoch(strOf(get(c, "baseline", "at"))) ??
    (times.length > 0 ? Math.min(...times) : null) ??
    epoch(generatedAt) ??
    0;
  times.push(baseT);
  const baseTitle =
    baseEntry !== undefined
      ? `Baseline: ${vt(c, base)}, ${utc(strOf(get(baseEntry, "at")))}`
      : `Baseline: ${vt(c, base)}`;
  records.push({ t: baseT, v: base, title: baseTitle, claim: false, by: "" });
  // The baseline sorts first among records at the same time.
  records.reverse();
  records.sort((a, b) => a.t - b.t);
  const newest = Math.max(...times);
  // A closed challenge's line ends at its last point: nothing more will happen.
  const g = epoch(generatedAt);
  const now = g !== null && get(c, "state") !== "closed" ? Math.max(g, newest) : newest;
  const tries = triesK.map(([, p]) => p);
  tries.sort((a, b) => a.t - b.t);
  fails.sort((a, b) => a[0] - b[0]);
  return { records, tries, fails, toBeat: finite(get(c, "to_beat")), now };
}

/** The time axis: monotone, but not linear. Each gap between consecutive events (the baseline,
 * records, other attempts, failures, the end of the axis) gets a width in proportion to the cube
 * root of its length, so a long quiet stretch is squeezed and a burst of records is spread out,
 * and progress shows through time. A small margin comes before the first event. */
export class TimeScale {
  /** [time, position from 0], strictly increasing in both. */
  readonly knots: [number, number][];
  /** The position of the end of the axis, after the margin: positive. */
  readonly total: number;

  constructor(t0: number, t1: number, events: readonly number[]) {
    const ts = [...new Set([...events.filter((t) => t >= t0 && t <= t1), t0, t1])].sort((a, b) => a - b);
    let span = 0;
    for (let i = 0; i + 1 < ts.length; i++) span += Math.cbrt(ts[i + 1]! - ts[i]!);
    if (!(span > 0)) span = 1;
    let at = span * 0.03;
    const knots: [number, number][] = [[ts[0]!, at]];
    for (let i = 0; i + 1 < ts.length; i++) {
      at += Math.cbrt(ts[i + 1]! - ts[i]!);
      knots.push([ts[i + 1]!, at]);
    }
    this.knots = knots;
    this.total = fmax(at, span * 0.03 + 1);
  }

  /** Where `t` lies on the axis, 0 (its start) to 1 (its end); outside the events, clamped. */
  frac(t: number): number {
    const k = this.knots;
    let i = 0;
    while (i < k.length && k[i]![0] <= t) i++;
    let at: number;
    if (i === 0) at = k[0]![1];
    else if (i === k.length) at = k[k.length - 1]![1];
    else {
      const [ta, ua] = k[i - 1]!;
      const [tb, ub] = k[i]!;
      at = ua + (ub - ua) * ((t - ta) / (tb - ta));
    }
    return at / this.total;
  }
}

/** A value scale with round ticks: a step of 1, 2 or 5 times a power of ten, about four of them
 * (today's `drawChart`). Bounds and step are finite and `lo < hi` for any finite input. */
export class Scale {
  readonly lo: number;
  readonly hi: number;
  readonly step: number;

  constructor(lo: number, hi: number, step: number) {
    this.lo = lo;
    this.hi = hi;
    this.step = step;
  }

  static new(vals: readonly number[], padLo: number, padHi: number): Scale {
    let lo0 = Infinity;
    let hi0 = -Infinity;
    for (const v of vals) {
      lo0 = fmin(lo0, v);
      hi0 = fmax(hi0, v);
    }
    if (!(Number.isFinite(lo0) && Number.isFinite(hi0))) {
      lo0 = 0;
      hi0 = 0;
    }
    const d = hi0 - lo0;
    let span: number;
    if (d > 0 && Number.isFinite(d)) span = d;
    else if (d > 0) span = F64_MAX;
    else if (isNormal(Math.abs(hi0) * 0.02)) span = Math.abs(hi0) * 0.02;
    else span = 1;
    const s = Scale.rounded(lo0, hi0, span, padLo, padHi);
    if (s.ok()) return s;
    // Subnormal ranges: a unit span keeps the arithmetic normal.
    const u = Scale.rounded(lo0, hi0, 1, padLo, padHi);
    return u.ok() ? u : new Scale(-1, 1, 0.5);
  }

  static rounded(lo0: number, hi0: number, span: number, padLo: number, padHi: number): Scale {
    // The axis starts at 0 when nothing is below it: the padding never makes a negative tick
    // that no score can reach.
    const floor = lo0 >= 0 ? 0 : -F64_MAX;
    const lo = fmax(lo0 - span * padLo, floor);
    const hi = fmin(hi0 + span * padHi, F64_MAX);
    const raw = hi / 4 - lo / 4;
    const mag = Math.pow(10, Math.floor(Math.log10(raw)));
    const f = raw / mag;
    const k = f <= 1 ? 1 : f <= 2 ? 2 : f <= 5 ? 5 : 10;
    const step = Number.isFinite(k * mag) ? k * mag : raw;
    const [rlo, rhi] = [Math.floor(lo / step) * step, Math.ceil(hi / step) * step];
    if (Number.isFinite(rlo) && Number.isFinite(rhi) && rlo < rhi) return new Scale(rlo, rhi, step);
    return new Scale(lo, hi, step);
  }

  ok(): boolean {
    return (
      Number.isFinite(this.lo) &&
      Number.isFinite(this.hi) &&
      this.lo < this.hi &&
      isNormal(this.step) &&
      this.step > 0 &&
      isNormal(this.hi / 2 - this.lo / 2)
    );
  }

  /** Where `v` lies between `lo` (0) and `hi` (1), without overflowing. */
  frac(v: number): number {
    return (v / 2 - this.lo / 2) / (this.hi / 2 - this.lo / 2);
  }

  /** The tick values, at most 24. */
  ticks(): number[] {
    const out: number[] = [];
    for (let k = 0; k < 24; k++) {
      const v = this.lo + k * this.step;
      if (!(v <= this.hi + this.step / 2)) break;
      if (!Number.isFinite(v)) continue;
      out.push(Math.abs(v) < this.step * 1e-9 ? 0 : v);
    }
    return out;
  }

  /** A tick's label: decimals from the step, scientific when that would be long. */
  label(v: number): string {
    const raw = fmax(-Math.floor(Math.log10(this.step) + 1e-9), 0);
    const dec = Number.isNaN(raw) ? 0 : Math.trunc(raw);
    if (dec > 9 || Math.abs(v) >= 1e15) return rustExp(v, 2);
    return rustFixed(v, dec);
  }
}

let clamped = 0;

/** Test hook (a Rust test-only counter): the coordinates `coord` had to change since the last
 * call; resets to 0. */
export function takeClamped(): number {
  const n = clamped;
  clamped = 0;
  return n;
}

/** A coordinate: clamped into `0..=max` and printed with one decimal. The scales keep every
 * coordinate inside; the clamp is a last guard, and tests count when it had to act. */
function coord(v: number, max: number): string {
  const c = Number.isFinite(v) ? clamp(v, 0, max) : 0;
  if (c !== v) clamped++;
  return rustFixed(roundAway(c * 10) / 10, 1);
}

/** The `[[targets]]` the chart draws as lines: comparable ones (scored as a program is) with a
 * label and a value above 0, within ten times the baseline either way so that one far target
 * does not flatten the records. Each as [label, value], at most three. */
function goals(c: Json): [string, number][] {
  const base = finite(get(c, "baseline", "value"));
  if (base === null || !(base > 0)) return [];
  const out: [string, number][] = [];
  for (const t of arr(get(c, "targets"))) {
    if (get(t, "comparable") !== "comparable") continue;
    const label = splitWhitespace(strOf(get(t, "label"))).join(" ");
    const v = finite(get(t, "value"));
    if (v === null) continue;
    if (label !== "" && v > 0 && v / base <= 10 && base / v <= 10) out.push([label, v]);
    if (out.length === 3) break;
  }
  return out;
}

/** The plain words the chart and its note say: baseline, record, the bar, how many records. */
export function summary(c: Json): string | null {
  const base = finite(get(c, "baseline", "value"));
  if (base === null) return null;
  // The records the chart draws: a value and a time it can place.
  const records = arr(get(c, "attempts")).filter(
    (a) => get(a, "status") === "promoted" && finite(get(a, "value")) !== null && epoch(strOf(get(a, "at"))) !== null,
  ).length;
  let s = `Baseline ${vt(c, base)}`;
  const closed = get(c, "state") === "closed";
  if (recordIsBaseline(c)) s += "; no record yet";
  else {
    const r = finite(get(c, "record", "value"));
    if (r !== null) s += `; ${closed ? "final record" : "record"} ${vt(c, r)}`;
  }
  if (!closed) {
    const t = targetText(c);
    if (t !== null) s += `; to set a record: ${minus(t)}`;
  }
  for (const [label, v] of goals(c)) s += `; ${label}: ${minus(vt(c, v))}`;
  const better = get(c, "direction") === "maximise" ? "higher" : "lower";
  const n = records === 1 ? "1 record" : `${records} records`;
  s += `. ${n} since the baseline; ${better} is better, drawn down.`;
  if (!isPatch(c)) s += " PR checks are not shown: only decisions on main.";
  else {
    const sr = series(c, "");
    if (sr !== null && sr.tries.some((p) => p.claim)) s += " " + CLAIM_NOTE;
  }
  return s;
}

const pad = (n: number, w: number): string => String(n).padStart(w, "0");

/** The record chart, an image labelled with `summary`: an area under a step line through the
 * baseline and each record (a dot per record), hollow dots for other scored attempts, ticks for
 * failures, and the bar to beat as a dashed line while open. With a `[cost]` in lovelace a
 * right-hand axis gives each tick's cost per check in ada (the baseline's cost divided by the
 * score). Styled by classes only (`style.css`): no presentation attribute. Null without a
 * baseline. */
export function recordChart(c: Json, generatedAt: string, size: ChartSize): Html | null {
  const s = series(c, generatedAt);
  if (s === null) return null;
  const label = summary(c);
  if (label === null) return null;
  // The baseline's cost per check, when the chart has an ada axis.
  const ac = adaCost(c);
  const was = ac === null ? null : ac[1];
  const [w, h, l, r, top] =
    size === "wide"
      ? was === null
        ? [720, 260, 64, 24, 16]
        : [720, 260, 64, 76, 16]
      : was === null
        ? [360, 240, 48, 12, 14]
        : [360, 240, 48, 58, 14];
  const bottom = h - 62; // the plot's floor; dates, then the failure band, below it
  const maxi = get(c, "direction") === "maximise";
  const speedup = vt(c, 1).endsWith("×");
  const closed = get(c, "state") === "closed";

  const vals: number[] = [...s.records.map((p) => p.v), ...s.tries.map((p) => p.v)];
  if (s.toBeat !== null && !closed) vals.push(s.toBeat);
  const gs = goals(c);
  vals.push(...gs.map((g) => g[1]));
  const ys = Scale.new(vals, 0.18, 0.22);
  const y = (v: number): number => {
    const f = ys.frac(v);
    return top + (maxi ? f : 1 - f) * (bottom - top);
  };
  const allT = [...s.records.map((p) => p.t), ...s.tries.map((p) => p.t), ...s.fails.map((f) => f[0])];
  const t0 = allT.length > 0 ? Math.min(...allT) : s.now;
  const t1 = s.now > t0 ? s.now : t0 + 86_400;
  const ts = new TimeScale(t0, t1, allT);
  const x = (t: number): number => l + ts.frac(t) * (w - l - r);
  const cx = (v: number): string => coord(v, w);
  const cy = (v: number): string => coord(v, h);
  const line = (cls: string, x1: number, x2: number, y1: number, y2: number, body: Html): Html => {
    const attrs: [string, string][] = [["x1", cx(x1)], ["x2", cx(x2)], ["y1", cy(y1)], ["y2", cy(y2)]];
    if (cls !== "") attrs.unshift(["class", cls]);
    return el("line", attrs, body);
  };
  const labelAt = (cls: string, xx: number, yy: number, anchor: string, words: string): Html => {
    const attrs: [string, string][] = [["x", cx(xx)], ["y", cy(yy)], ["text-anchor", anchor]];
    if (cls !== "") attrs.unshift(["class", cls]);
    return el("text", attrs, text(words));
  };

  const body: Html[] = [el("title", [], text(label))];
  // Better is down for both directions (a maximised metric's axis is inverted), so the records
  // step down from the baseline and progress runs down and to the right. Top right: the
  // baseline's label has the top left (the axis starts at 0, so the baseline is often near the
  // top).
  body.push(labelAt("better", w - r, top - 4, "end", "better ↓"));
  // y grid and labels, and their cost in ada on the right
  const grid: Html[] = [];
  const labels: Html[] = [];
  const adaLabels: Html[] = [];
  for (const v of ys.ticks()) {
    const yy = y(v);
    if (!(yy >= top - 0.5 && yy <= bottom + 0.5)) continue;
    grid.push(line("", l, w - r, yy, yy, EMPTY));
    const t = minus(ys.label(v)) + (speedup ? "×" : "");
    labels.push(labelAt("", l - 8, yy + 4, "end", t));
    if (was !== null && v > 0) adaLabels.push(labelAt("", w - r + 8, yy + 4, "start", ada(was / v)));
  }
  // x: a date every so many days, and the end of the axis
  const DAY = 86_400;
  const withYear = ymd(t0)[0] !== ymd(t1)[0];
  // The time scale is not linear, so dates are spaced unevenly: every day (every so many over a
  // long span) is a candidate, and one is drawn only this far from the last drawn.
  const gap = withYear ? 96 : 70;
  const every = Math.max(Math.trunc((t1 - t0) / DAY / 400), 1);
  const dayText = (t: number): string => {
    const [yy, m, d] = ymd(t);
    return withYear ? `${pad(yy, 4)}-${pad(m, 2)}-${pad(d, 2)}` : `${pad(m, 2)}-${pad(d, 2)}`;
  };
  const first = Math.floor(t0 / DAY) * DAY + DAY;
  // A date label needs this much of the axis left before the end label: its own half width, the
  // end label's whole width and a gap, at the largest size style.css sets the chart's text in
  // (13 px wide, 12 px narrow).
  const room = withYear ? 120 : 64;
  let lastX = -Infinity;
  for (let i = 0; i < 400; i++) {
    const dt = first + i * every * DAY;
    if (dt >= t1) break;
    const xx = x(dt);
    if (xx < l || xx > w - r - room || xx - lastX < gap) continue;
    lastX = xx;
    grid.push(line("", xx, xx, bottom, bottom + 4, EMPTY));
    labels.push(labelAt("", xx, bottom + 16, "middle", dayText(dt)));
  }
  labels.push(labelAt("", w - r, bottom + 16, "end", dayText(t1)));
  grid.push(line("", l, w - r, bottom, bottom, EMPTY));
  body.push(el("g", [["class", "grid"]], concat(grid)));
  body.push(el("g", [["class", "axis"]], concat(labels)));
  if (adaLabels.length > 0) body.push(el("g", [["class", "axis-ada"]], concat(adaLabels)));

  // the record step line, extended to the end of the axis, and its area: the ground gained,
  // between the line and the baseline's level
  let d = "";
  s.records.forEach((p, i) => {
    const [px, py] = [cx(x(p.t)), cy(y(p.v))];
    d += i === 0 ? `M${px} ${py}` : ` H${px} V${py}`;
  });
  const last = s.records.length > 0 ? s.records[s.records.length - 1]!.v : 0;
  d += ` H${cx(x(t1))}`;
  const firstX = s.records.length > 0 ? x(s.records[0]!.t) : l;
  const baseY = s.records.length > 0 ? y(s.records[0]!.v) : top;
  const area = `${d} V${cy(baseY)} H${cx(firstX)} Z`;
  body.push(el("path", [["class", "area"], ["d", area]], EMPTY));
  body.push(
    el(
      "path",
      [
        ["class", "rec-line"],
        ["d", d],
        // The draw animation's dash is the whole line, however long it is.
        ["pathLength", "1"],
      ],
      EMPTY,
    ),
  );

  // the bar to beat
  if (s.toBeat !== null && !closed) {
    const ty = y(s.toBeat);
    const parts: Html[] = [line("", l, w - r, ty, ty, EMPTY)];
    const tt = targetText(c);
    if (tt !== null) {
      // Under the line (the bar is always better than the record, so below it) and at its start,
      // where the line is still up at the baseline and the newest faces are not.
      parts.push(labelAt("", l + 6, ty + 14, "start", `bar ${minus(tt)}`));
    }
    body.push(el("g", [["class", "bar-line"]], concat(parts)));
  }

  // the comparable reference points: a dotted line each, its label at the start
  const gl: Html[] = [];
  for (const [lbl, v] of gs) {
    const gy = y(v);
    gl.push(line("", l, w - r, gy, gy, EMPTY));
    // With an ada axis, what one check would cost at that score.
    let value = minus(vt(c, v));
    if (was !== null) value += ` · ${ada(was / v)}`;
    gl.push(labelAt("", l + 6, gy - 6, "start", size === "wide" ? `${lbl} ${value}` : value));
  }
  if (gl.length > 0) body.push(el("g", [["class", "goal-line"]], concat(gl)));

  // labels: the baseline and the standing record at the end of the line, both above it (the
  // line steps down from the baseline; the bar's label is under the bar)
  const [endX, endY] = [x(t1), y(last)];
  const onlyBase = s.records.length === 1;
  const firstPt = s.records[0]!;
  const above = (yy: number): number => (yy - 18 >= top ? yy - 8 : yy + 16);
  if (!onlyBase) {
    const words = `Baseline ${vt(c, firstPt.v)}`;
    const [bx, by] = [x(firstPt.t), y(firstPt.v)];
    // Above (the line steps down from it), unless that would cut its text off at the picture's
    // top edge (a baseline at the axis's start): then under the line.
    const ly = by - 8 >= 13 ? by - 8 : by + 16;
    body.push(labelAt("rec-label", bx, ly, "start", words));
  }
  const endWord = onlyBase ? "Baseline" : closed ? "Final record" : "Record";
  body.push(labelAt("rec-label rec-now", endX, above(endY), "end", `${endWord} ${vt(c, last)}`));

  // points
  const pts: Html[] = [];
  const dot = (cls: string, p: Pt, rr: string): Html =>
    el(
      "circle",
      [["class", cls], ["cx", cx(x(p.t))], ["cy", cy(y(p.v))], ["r", rr]],
      el("title", [], untrustedPlain(p.title)),
    );
  for (const p of s.tries) pts.push(dot(p.claim ? "pt pt-try pt-claim" : "pt pt-try", p, "3.5"));
  s.records.forEach((p, i) => pts.push(dot(i === 0 ? "pt pt-base" : "pt pt-rec", p, "4")));
  body.push(el("g", [["class", "pts"]], concat(pts)));

  // Who: each person's GitHub avatar, in a ring, under each record (clear of the step down into
  // it) and on each other scored attempt's dot. A login that fails `Href.user`'s rule gets none.
  // The `<title>` is the point's own.
  const faces: Html[] = [];
  const face = (p: Pt, sz: number, lift: number, ring: string): Html | null => {
    const src = Href.avatar(p.by, 64);
    if (src === null) return null;
    // Under the point, unless that would reach below the plot onto the dates: then above it. A
    // face on its dot (lift 0) stays there.
    const yv = y(p.v);
    const rr = sz / 2 + 2;
    const py0 = yv + lift + rr <= bottom ? yv + lift : yv - lift;
    const px = x(p.t);
    const py = clamp(py0, rr, h - rr);
    return el(
      "g",
      [],
      concat([
        el("circle", [["class", ring], ["cx", cx(px)], ["cy", cy(py)], ["r", rustFixed(sz / 2 + 1.5, 1)]], EMPTY),
        svgAvatar(src, "av-img", px - sz / 2, py - sz / 2, sz),
        el("title", [], untrustedPlain(p.title)),
      ]),
    );
  };
  for (const p of s.tries) {
    const f = face(p, 14, 0, "av-ring av-try");
    if (f !== null) faces.push(f);
  }
  for (const p of s.records.slice(1)) {
    const f = face(p, 22, 20, "av-ring");
    if (f !== null) faces.push(f);
  }
  if (faces.length > 0) body.push(el("g", [], concat(faces)));

  // failed checks: ticks in a band under the x axis
  if (s.fails.length > 0) {
    const g: Html[] = [];
    for (const [t, title] of s.fails) {
      const xx = x(t);
      g.push(line("", xx, xx, bottom + 26, bottom + 38, el("title", [], untrustedPlain(title))));
    }
    g.push(labelAt("", l, h - 6, "start", isPatch(c) ? "failed checks" : "rejected on main"));
    body.push(el("g", [["class", "fails"]], concat(g)));
  }

  return el(
    "svg",
    [
      ["class", size === "wide" ? "chart chart-wide" : "chart chart-narrow"],
      ["viewBox", `0 0 ${rustFixed(w, 0)} ${rustFixed(h, 0)}`],
      ["role", "img"],
      ["aria-label", label],
    ],
    concat(body),
  );
}
