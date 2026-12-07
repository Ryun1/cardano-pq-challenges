// The part of cb 0.6.3 pages/brief.rs that other pages share. Task 15 (briefs) extends this file.
import type { Json } from "./json.ts";

/** A GitHub login: `^[A-Za-z0-9-]{1,39}$`. Returns it, or null for anything else. */
export function login(v: Json): string | null {
  if (typeof v !== "string") return null;
  return /^[A-Za-z0-9-]{1,39}$/.test(v) ? v : null;
}
