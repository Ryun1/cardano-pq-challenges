// Helpers that read parsed JSON the way serde_json's `Value` indexing does: missing is null.
import { rustTrim } from "./text.ts";

export type Json = null | boolean | number | string | Json[] | { [k: string]: Json };

const has = (o: object, k: string): boolean => Object.prototype.hasOwnProperty.call(o, k);

export function get(v: Json, ...path: (string | number)[]): Json {
  let cur: Json = v;
  for (const k of path) {
    if (typeof k === "number") {
      if (!Array.isArray(cur)) return null;
      cur = cur[k] ?? null;
    } else {
      if (cur === null || typeof cur !== "object" || Array.isArray(cur) || !has(cur, k)) return null;
      cur = cur[k] ?? null;
    }
  }
  return cur;
}

export function strOf(v: Json): string {
  return typeof v === "string" ? v : "";
}

export function asF64(v: Json): number | null {
  return typeof v === "number" ? v : null;
}

/** serde's `as_u64`: a non-negative integer. */
export function asU64(v: Json): number | null {
  return typeof v === "number" && Number.isInteger(v) && v >= 0 ? v : null;
}

export function arr(v: Json): Json[] {
  return Array.isArray(v) ? v : [];
}

/** A string that is non-empty after `rustTrim`, as itself. */
export function set(v: Json): string | null {
  return typeof v === "string" && rustTrim(v) !== "" ? v : null;
}

export function finite(v: Json): number | null {
  return typeof v === "number" && Number.isFinite(v) ? v : null;
}
