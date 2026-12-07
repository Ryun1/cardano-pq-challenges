// The helpers of cb 0.6.3 pages/hub.rs that aero.ts (and later the challenge page) share. The hub
// page itself (Task 8) extends this file; `badge`, `timeHtml` and the rest land there.
import { login } from "./brief.ts";
import { arr, finite, get, type Json } from "./json.ts";
import { recordIsBaseline } from "./num.ts";
import { rustFixed } from "./rustfmt.ts";
import { rustTrim } from "./text.ts";

/** What the hub says of an open challenge that only has its baseline. */
export const NO_ONE_YET = "No one has beaten the starting program yet";

/** `3.48×` (one decimal from 10× up). */
export function times(v: number): string {
  return `${rustFixed(v, v >= 10 ? 1 : 2)}×`;
}

/** The distinct people with an entry on challenge `c` (every author but the baseline's): its
 * attempts, or for a research challenge its submissions. A person is a `by` that passes
 * `login`. */
export function people(c: Json): number {
  const attempts = get(c, "attempts");
  const rows = Array.isArray(attempts) ? attempts : arr(get(c, "submissions"));
  const isBase = (r: Json): boolean =>
    get(r, "stage") === "baseline" || get(r, "status") === "baseline" || get(r, "baseline") === true;
  const who = new Set<string>();
  for (const r of rows) {
    if (isBase(r)) continue;
    const l = login(get(r, "by"));
    if (l !== null) who.add(l);
  }
  return who.size;
}

/** Whether `c` has a record beyond its baseline: a finite record value that is not the baseline. */
export function hasRecord(c: Json): boolean {
  return finite(get(c, "record", "value")) !== null && !recordIsBaseline(c);
}

/** The login holding `c`'s record, when it has one (`hasRecord`) with a holder. */
export function holder(c: Json): string | null {
  if (!hasRecord(c)) return null;
  const by = get(c, "record", "by");
  return typeof by === "string" && rustTrim(by) !== "" ? by : null;
}

/** The value the terminal scores: the record's, else the baseline's. */
export function standing(c: Json): number | null {
  return finite(get(c, "record", "value")) ?? finite(get(c, "baseline", "value"));
}
