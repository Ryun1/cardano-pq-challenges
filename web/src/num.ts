// Number formatting shared by the pages and the agent briefs (cb 0.6.3 pages/num.rs). Every Rust
// `format!` goes through rustDisplay/rustFixed/rustExp, never `String(n)` or `toFixed`.
import { type Html, text } from "./html.ts";
import { arr, asF64, asU64, finite, get, type Json } from "./json.ts";
import { rustDisplay, rustExp, rustFixed } from "./rustfmt.ts";

export { rustDisplay, rustFixed };

const isObject = (v: Json): boolean => typeof v === "object" && v !== null && !Array.isArray(v);

/** Rust `powi` (compiler-rt `__powidf2`): repeated squaring, a negative power as a reciprocal. */
function powi(x: number, n: number): number {
  const recip = n < 0;
  let b = Math.abs(n);
  let a = x;
  let r = 1;
  for (;;) {
    if (b & 1) r *= a;
    b = Math.trunc(b / 2);
    if (b === 0) break;
    a *= a;
  }
  return recip ? 1 / r : r;
}

/** `f64::round`: halves away from zero. */
const roundAway = (x: number): number => (x < 0 ? -Math.round(-x) : Math.round(x));
const fract = (x: number): number => x - Math.trunc(x);

/** A maximised metric whose name says `speedup`: shown as `1.607×`. */
function isSpeedup(c: Json): boolean {
  const m = get(c, "metric");
  return get(c, "direction") === "maximise" && typeof m === "string" && m.replace(/[A-Z]/g, (ch) => ch.toLowerCase()).includes("speedup");
}

/** 3 for a maximised "speedup" metric; else 4 if any baseline/record/to_beat/attempt value is not whole; else 0. */
export function decimals(c: Json): number {
  if (isSpeedup(c)) return 3;
  const vals: Json[] = [get(c, "baseline", "value"), get(c, "record", "value"), get(c, "to_beat")];
  for (const a of arr(get(c, "attempts"))) vals.push(get(a, "value"));
  const fractional = vals.some((v) => typeof v === "number" && Number.isFinite(v) && fract(v) !== 0);
  return fractional ? 4 : 0;
}

type Layout = { k: "fixed" | "sig"; d: number } | { k: "whole" } | { k: "sci" };

const SCI_LOW = 1e-9;
const SCI_HIGH = 1e15;
const clamp = (x: number, lo: number, hi: number): number => Math.min(Math.max(x, lo), hi);

function layout(v: number, dec: number): Layout {
  const a = Math.abs(v);
  if (a === 0) return { k: "fixed", d: dec };
  if (!(a >= SCI_LOW && a < SCI_HIGH)) return { k: "sci" };
  if (dec > 0 && a < 1000 && a >= powi(10, -dec)) return { k: "fixed", d: dec };
  if (a >= 1000 || fract(v) === 0) return { k: "whole" };
  return { k: "sig", d: clamp(4 - Math.floor(Math.log10(a)), 0, 13) };
}

/** `n` (whole, >= 0) as its decimal digits. */
const digits = (n: number): string => rustFixed(n, 0);

function fixed(v: number, d: number): string {
  const n = roundAway(Math.abs(v) * powi(10, d));
  let s = digits(n);
  if (d > 0) {
    if (s.length <= d) s = "0".repeat(d + 1 - s.length) + s;
    s = `${s.slice(0, s.length - d)}.${s.slice(s.length - d)}`;
  }
  if (v < 0 && n !== 0) s = "-" + s;
  return s;
}

function grouped(v: number): string {
  const n = roundAway(Math.abs(v));
  return (v < 0 && n !== 0 ? "-" : "") + groupDigits(digits(n));
}

/** A run of digits with `,` between thousands when it has five or more. */
function groupDigits(d: string): string {
  if (d.length < 5) return d;
  let out = "";
  for (let i = 0; i < d.length; i++) {
    if (i > 0 && (d.length - i) % 3 === 0) out += ",";
    out += d[i];
  }
  return out;
}

/** A byte count as (Rust `>>` is `/` here: `n` is a multiple of the unit, so the division is exact and, unlike JS `>>`, safe past 2^31.) A byte count as `262,144 bytes (256 KiB)`; the KiB or MiB part only for an exact multiple. */
export function bytesText(n: number): string {
  let unit = "";
  if (n >= 1 << 20 && n % (1 << 20) === 0) unit = ` (${rustDisplay(n / (1 << 20))} MiB)`;
  else if (n >= 1 << 10 && n % (1 << 10) === 0) unit = ` (${rustDisplay(n / (1 << 10))} KiB)`;
  return `${groupDigits(rustDisplay(n))} bytes${unit}`;
}

const trimEnd = (s: string, chars: string): string => {
  let e = s.length;
  while (e > 0 && chars.includes(s[e - 1]!)) e--;
  return s.slice(0, e);
};

function render(v: number, l: Layout): string {
  switch (l.k) {
    case "fixed":
      return fixed(v, l.d);
    case "sig": {
      const s = fixed(v, l.d);
      return s.includes(".") ? trimEnd(trimEnd(s, "0"), ".") : s;
    }
    case "whole":
      return grouped(v);
    case "sci":
      return rustExp(v, 3);
  }
}

/** The number a rendering stands for (separators dropped); null when Rust's `parse::<f64>` would fail. */
function parse(s: string): number | null {
  const t = s.replaceAll(",", "");
  if (/^[+-]?(\d+\.?\d*|\.\d+)([eE][+-]?\d+)?$/.test(t)) return Number(t);
  if (/^[+-]?(inf|infinity)$/i.test(t)) return t.startsWith("-") ? -Infinity : Infinity;
  if (/^[+-]?nan$/i.test(t)) return NaN;
  return null;
}

/** One step of the last printed digit of `s`, laid out as `l`. */
function unit(s: string, l: Layout): number {
  switch (l.k) {
    case "fixed":
    case "sig":
      return powi(10, -l.d);
    case "whole":
      return 1;
    case "sci": {
      const i = s.indexOf("e");
      const t = i < 0 ? "" : s.slice(i + 1);
      const exp = /^[+-]?\d+$/.test(t) ? Number(t) : 0;
      return powi(10, exp - 3);
    }
  }
}

/** A finite value as printed: `1.3418`, `41`, `3,383,000,000`, `1.000e300`. */
function fmt(v: number, dec: number): string {
  return render(v, layout(v, dec));
}

/** "1.3418", "1.607×" (speedup), "41" (whole). "–" for null, NaN or an infinity. */
export function valueText(c: Json, v: number | null): string {
  if (v === null || !Number.isFinite(v)) return "–";
  const t = fmt(v, decimals(c));
  return isSpeedup(c) ? t + "×" : t;
}

/** `t` as printed in `t`'s layout, rounded away from the record: up when `up`, else down. */
function bar(t: number, dec: number, up: boolean): string | null {
  const l = layout(t, dec);
  const s = render(t, l);
  const p = parse(s);
  if (p === null) return s;
  const wrong = up ? p < t : p > t;
  if (!wrong) return s;
  const step = unit(s, l);
  const next = up ? p + step : p - step;
  const s2 = render(next, l);
  const q = parse(s2);
  const right = q !== null && (up ? q >= t : q <= t);
  return Number.isFinite(next) && right ? s2 : null;
}

/** `valueText` of `v`, with more decimals when the usual ones would print it on the other side of the bar. */
export function valueByBar(c: Json, v: number | null): string {
  const s = valueText(c, v);
  const b = challengeBar(c);
  if (v === null || !Number.isFinite(v) || b === null) return s;
  const maxi = get(c, "direction") === "maximise";
  const side = clears(maxi, v, b);
  const x = isSpeedup(c) ? "×" : "";
  const printed = (t: string): number | null => parse(t.replace(/×+$/, ""));
  const p0 = printed(s);
  if (p0 === null || clears(maxi, p0, b) === side) return s;
  for (let d = Math.max(decimals(c), 1) + 1; d <= 17; d++) {
    const t = fixed(v, d);
    const p = printed(t);
    if (p !== null && clears(maxi, p, b) === side) return t + x;
  }
  return rustExp(v) + x;
}

/** The step `bips` as a fraction (bips / 10 000), uncapped. */
export function stepFrac(bips: number): number {
  return bips / 10_000;
}

/** pipeline::unpaired_bar: the bar an unpaired value must clear against `rec` with step `m`. */
export function unpairedBar(rec: number, m: number, maximise: boolean): [number, boolean] | null {
  const t = maximise ? rec * (1 + m) : rec * (1 - m);
  if (!Number.isFinite(rec) || !Number.isFinite(t)) return null;
  const past = maximise ? t > rec : t < rec;
  return past ? [t, false] : [rec, true];
}

/** The bar a value must clear against `record` with step `bips`: `[threshold, strict]`. */
export function barFor(maximise: boolean, record: number, bips: number): [number, boolean] | null {
  return unpairedBar(record, stepFrac(bips), maximise);
}

/** The step in percent: `1%`, `2.5%`; null when it is 0. */
export function stepPct(bips: number): string | null {
  if (bips === 0) return null;
  const pct = rustFixed(bips / 100, 2);
  return `${trimEnd(trimEnd(pct, "0"), ".")}%`;
}

/** `Minimum step`: `1% past the record`, or `… past the baseline`; `any improvement` otherwise. */
export function minStep(c: Json): string {
  const b = challengeBar(c);
  if (b !== null && b[1]) return "any improvement";
  const past = recordIsBaseline(c) ? "the baseline" : "the record";
  const pct = stepPct(asU64(get(c, "min_improvement_bips")) ?? 0);
  return pct !== null ? `${pct} past ${past}` : "any improvement";
}

/** What a paired promotion's runs had to measure against the record, with step `bips`. */
export function ratioNeeded(maximise: boolean, bips: number): string {
  const [t0, strict] = barFor(maximise, 1.0, bips) ?? [1.0, true];
  const t = t0 === 1.0 ? "1" : minus(rustFixed(t0, 4));
  if (maximise) return strict ? `more than ${t}×` : `at least ${t}×`;
  return strict ? `less than ${t}×` : `at most ${t}×`;
}

/** Whether the challenge's promotions are decided against the record on the same samples. */
export function pairedPromotions(c: Json): boolean {
  const e = arr(get(c, "attempts")).find((e) => {
    const st = get(e, "status");
    return get(e, "stage") === "promotion" && (st === "promoted" || st === "valid_not_promoted");
  });
  if (e === undefined) return false;
  const runs = get(e, "runs");
  return Array.isArray(runs) && runs.length > 0 && runs.every((r) => asF64(get(r, "paired_ratio")) !== null);
}

/** Said under the bar when promotions are paired and there is a bar. */
export function pairedBarNote(c: Json): string | null {
  if (get(c, "state") === "closed" || challengeBar(c) === null || !pairedPromotions(c)) return null;
  const bips = asU64(get(c, "min_improvement_bips")) ?? 0;
  return `At the pull request a claim must reach this; on main both runs must measure ${ratioNeeded(get(c, "direction") === "maximise", bips)} the record on the same samples.`;
}

/** Whether `x` clears the bar `[t, strict]` in the challenge's direction. */
export function clears(maximise: boolean, x: number, [t, strict]: [number, boolean]): boolean {
  if (maximise) return strict ? x > t : x >= t;
  return strict ? x < t : x <= t;
}

/** The challenge's own bar: `to_beat` with `to_beat_strict`. */
export function challengeBar(c: Json): [number, boolean] | null {
  const t = finite(get(c, "to_beat"));
  if (t === null) return null;
  const s = get(c, "to_beat_strict");
  const strict = typeof s === "boolean" ? s : stepFrac(asU64(get(c, "min_improvement_bips")) ?? 0) === 0;
  return [t, strict];
}

/** "≥ 1.3553" / "> …" / "≤ …" / "< …": the challenge's bar rounded away from the record. */
export function targetText(c: Json): string | null {
  const b = challengeBar(c);
  return b === null ? null : barText(c, b);
}

/** `targetText` for the bar `[t, strict]`; null when `t` is not finite. */
export function barText(c: Json, [t, strict]: [number, boolean]): string | null {
  if (!Number.isFinite(t)) return null;
  const maxi = get(c, "direction") === "maximise";
  const op = maxi ? (strict ? ">" : "≥") : strict ? "<" : "≤";
  const b = bar(t, decimals(c), maxi);
  if (b === null) return null;
  return `${op} ${b}${isSpeedup(c) ? "×" : ""}`;
}

/** "+34.18%" / "−2.00%" / "±0.00%" (better-signed). */
export function gainText(c: Json, v: number, base: number): string {
  return changeText(v, base, get(c, "direction") === "maximise");
}

/** The change from `base` to `v` in percent of `|base|`, signed so that `+` is better. */
export function changeText(v: number, base: number, higherBetter: boolean): string {
  if (!Number.isFinite(v) || !Number.isFinite(base) || base === 0) return "–";
  const diff = higherBetter ? v - base : base - v;
  const p = (diff / Math.abs(base)) * 100;
  if (!Number.isFinite(p)) return "–";
  const d = Math.abs(p) < 1e6 ? fixed(Math.abs(p), 2) : rustExp(Math.abs(p), 2);
  const sign = /^[0.]*$/.test(d) ? "±" : p > 0 ? "+" : "−";
  return `${sign}${d}%`;
}

/** A measured value (`runs[].metrics`), as the rules in num.rs say. */
export function measureText(v: number): string {
  if (!Number.isFinite(v)) return "–";
  const a = Math.abs(v);
  if (a !== 0 && !(a >= SCI_LOW && a < SCI_HIGH)) return minus(rustExp(v, 3));
  if (a >= 1e6) return minus(grouped(v));
  const d = a > 0 && a < 1 ? clamp(4 - Math.floor(Math.log10(a)), 4, 13) : 4;
  const s = render(v, { k: "sig", d });
  const sign = s.startsWith("-") ? "-" : "";
  const rest = s.slice(sign.length);
  const dot = rest.indexOf(".");
  const whole = dot < 0 ? rest : rest.slice(0, dot);
  const frac = dot < 0 ? "" : rest.slice(dot);
  return minus(`${sign}${groupDigits(whole)}${frac}`);
}

/** `measureText` for a page, as text. */
export function measureHtml(v: number): Html {
  return text(measureText(v));
}

/** A printed number with U+2212 for each ASCII minus. */
export function minus(s: string): string {
  return s.replaceAll("-", "−");
}

/** Seconds since 1970-01-01T00:00:00Z of an ISO time `utc` understands (years 0000-9999), or null. */
export function epoch(s: string): number | null {
  if (utcParts(s) === null) return null;
  return epochSeconds(s);
}

/** The UTC (year, month, day) of `t` seconds since 1970-01-01. */
export function ymd(t: number): [number, number, number] {
  return civilFromDays(Math.floor(t / 86_400));
}

/** How an attempt's (stage, status) reads everywhere on the site: [glyph, word, class]. */
export function outcome(stage: string, status: string): [string, string, string] {
  switch (status) {
    case "baseline":
      return ["◆", "Baseline", "base"];
    case "promoted":
      return ["▲", "Record", "good"];
    case "valid_claim_better":
      return ["◌", "Claims a record", "wait"];
    case "valid_not_promoted":
      return ["●", "Valid, not a record", "plain"];
    case "rejected":
      return stage === "promotion" ? ["✕", "Rejected on main", "bad"] : ["✕", "Failed checks", "bad"];
    case "infra_failed":
      return ["!", "Run failed", "warn"];
    default:
      return ["?", "Unrecognised", "plain"];
  }
}

/** Whether `attempts[i]` of `c` is the current record. */
export function holdsRecord(c: Json, i: number): boolean {
  const promoted = (e: Json): boolean => get(e, "stage") === "promotion" && get(e, "status") === "promoted";
  const attempts = arr(get(c, "attempts"));
  const e = attempts[i];
  if (e === undefined) return false;
  const at = get(c, "record", "at");
  return (
    promoted(e) &&
    !recordIsBaseline(c) &&
    typeof at === "string" &&
    at !== "" &&
    get(e, "at") === at &&
    !attempts.slice(0, i).some(promoted)
  );
}

/** Whether the challenge's standing value is its baseline, not a record someone holds. */
export function recordIsBaseline(c: Json): boolean {
  const rec = get(c, "record");
  return get(rec, "status") === "baseline" || (!isObject(rec) && isObject(get(c, "baseline")));
}

function daysFromCivil(y0: number, m: number, d: number): number {
  const y = m <= 2 ? y0 - 1 : y0;
  const era = Math.floor(y / 400);
  const yoe = y - era * 400;
  const mp = (m + 9) % 12;
  const doy = Math.floor((153 * mp + 2) / 5) + d - 1;
  const doe = yoe * 365 + Math.floor(yoe / 4) - Math.floor(yoe / 100) + doy;
  return era * 146_097 + doe - 719_468;
}

function civilFromDays(days: number): [number, number, number] {
  const z = days + 719_468;
  const era = Math.floor(z / 146_097);
  const doe = z - era * 146_097;
  const yoe = Math.floor((doe - Math.floor(doe / 1460) + Math.floor(doe / 36_524) - Math.floor(doe / 146_096)) / 365);
  const doy = doe - (365 * yoe + Math.floor(yoe / 4) - Math.floor(yoe / 100));
  const mp = Math.floor((5 * doy + 2) / 153);
  const d = doy - Math.floor((153 * mp + 2) / 5) + 1;
  const m = mp < 10 ? mp + 3 : mp - 9;
  return [yoe + era * 400 + (m <= 2 ? 1 : 0), m, d];
}

function daysInMonth(y: number, m: number): number {
  if (m === 2) return (y % 4 === 0 && y % 100 !== 0) || y % 400 === 0 ? 29 : 28;
  return m === 4 || m === 6 || m === 9 || m === 11 ? 30 : 31;
}

/** Seconds since the epoch of `YYYY-MM-DDTHH:MM:SS[.fraction](Z|+HH:MM|-HH:MM)`, or null. */
function epochSeconds(s: string): number | null {
  const b = new TextEncoder().encode(s);
  const num = (from: number, len: number): number | null => {
    if (from + len > b.length) return null;
    let n = 0;
    for (let i = from; i < from + len; i++) {
      const c = b[i]!;
      if (c < 48 || c > 57) return null;
      n = n * 10 + (c - 48);
    }
    return n;
  };
  const at = (i: number, c: string): boolean => b[i] === c.charCodeAt(0);
  if (!(at(4, "-") && at(7, "-") && at(10, "T") && at(13, ":") && at(16, ":"))) return null;
  const y = num(0, 4), mo = num(5, 2), d = num(8, 2), h = num(11, 2), mi = num(14, 2), se = num(17, 2);
  if (y === null || mo === null || d === null || h === null || mi === null || se === null) return null;
  if (mo < 1 || mo > 12 || d < 1 || d > daysInMonth(y, mo) || h > 23 || mi > 59 || se > 59) return null;
  let i = 19;
  if (at(i, ".")) {
    i++;
    const start = i;
    while (i < b.length && b[i]! >= 48 && b[i]! <= 57) i++;
    if (i === start || i - start > 9) return null;
  }
  let offset: number;
  const ch = b[i];
  if (ch === 90 && b.length === i + 1) offset = 0;
  else if ((ch === 43 || ch === 45) && b.length === i + 6 && at(i + 3, ":")) {
    const oh = num(i + 1, 2), om = num(i + 4, 2);
    if (oh === null || om === null || oh > 23 || om > 59) return null;
    const o = oh * 3600 + om * 60;
    offset = ch === 45 ? -o : o;
  } else return null;
  return daysFromCivil(y, mo, d) * 86_400 + h * 3600 + mi * 60 + se - offset;
}

function utcParts(s: string): [number, number, number, number, number, number] | null {
  const t = epochSeconds(s);
  if (t === null) return null;
  const days = Math.floor(t / 86_400);
  const secs = t - days * 86_400;
  const [y, m, d] = civilFromDays(days);
  if (y < 0 || y > 9999) return null;
  return [y, m, d, Math.floor(secs / 3600), Math.floor((secs % 3600) / 60), secs % 60];
}

const pad = (n: number, w: number): string => rustDisplay(n).padStart(w, "0");

/** `s` as `YYYY-MM-DDTHH:MM:SSZ` in UTC, or null. */
export function utcIso(s: string): string | null {
  const p = utcParts(s);
  if (p === null) return null;
  const [y, m, d, h, mi, se] = p;
  return `${pad(y, 4)}-${pad(m, 2)}-${pad(d, 2)}T${pad(h, 2)}:${pad(mi, 2)}:${pad(se, 2)}Z`;
}

/** `2026-12-04T13:00:00Z` -> `2026-12-04 13:00 UTC`; anything else is returned unchanged. */
export function utc(s: string): string {
  const p = utcParts(s);
  if (p === null) return s;
  const [y, m, d, h, mi] = p;
  return `${pad(y, 4)}-${pad(m, 2)}-${pad(d, 2)} ${pad(h, 2)}:${pad(mi, 2)} UTC`;
}
