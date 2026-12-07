// The page-side helpers of cb 0.6.3 pages/data.rs: names, costs and submission ids. (The
// build-side half of data.rs reads results.jsonl and candidates, which web/ never does.)
import { isId } from "./config.ts";
import { get, type Json } from "./json.ts";
import { rustExp, rustFixed } from "./rustfmt.ts";
import { rustTrim } from "./text.ts";

/** A positive finite number, else null. */
function positive(v: Json): number | null {
  return typeof v === "number" && Number.isFinite(v) && v > 0 ? v : null;
}

/** A challenge's cost `[now, was]` from its `cost`, when it has one with both. */
export function costOf(c: Json): [number, number] | null {
  const now = positive(get(c, "cost", "now"));
  const was = positive(get(c, "cost", "was"));
  return now !== null && was !== null ? [now, was] : null;
}

/** `costOf` for a `[cost]` in lovelace, the only unit the site shows in ada. */
export function adaCost(c: Json): [number, number] | null {
  return get(c, "cost", "unit") === "lovelace" ? costOf(c) : null;
}

/** The challenge's name: `display.name` when it is not blank, else its slug. */
export function displayName(c: Json): string {
  for (const v of [get(c, "display", "name"), get(c, "slug")]) {
    if (typeof v === "string" && rustTrim(v) !== "") return v;
  }
  return "";
}

/** Lovelace as ada: three decimals unless that rounds a cost above zero to `0.000`; then three
 * significant figures; below one lovelace, `< 0.000001 ₳`. */
export function ada(lovelace: number): string {
  const v = lovelace / 1e6;
  const three = rustFixed(v, 3);
  if (three !== "0.000" || Number.isNaN(v) || v <= 0) return `${three} ₳`;
  if (lovelace < 1) return "< 0.000001 ₳";
  const r = Number(rustExp(v, 2));
  const d = Math.min(Math.max(2 - Math.floor(Math.log10(r)), 3), 8);
  return `${rustFixed(v, d)} ₳`;
}

/** A submission id from results.jsonl that may name something: well-formed, not `baseline`. */
export function submissionId(v: Json): string | null {
  const s = typeof v === "string" ? v : null;
  return s !== null && isId(s) && s !== "baseline" ? s : null;
}

/** Exactly 40 lower-case hex characters: a full git object id. */
export function isCommit(s: string): boolean {
  return /^[0-9a-f]{40}$/.test(s);
}
