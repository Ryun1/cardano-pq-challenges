// The part of cb 0.6.3 pages/brief.rs that other pages share. Task 15 (briefs) extends this file.
import { arr, asU64, get, strOf, type Json } from "./json.ts";
import { bytesText } from "./num.ts";
import { splitWhitespace } from "./text.ts";

/** A GitHub login: `^[A-Za-z0-9-]{1,39}$`. Returns it, or null for anything else. */
export function login(v: Json): string | null {
  if (typeof v !== "string") return null;
  return /^[A-Za-z0-9-]{1,39}$/.test(v) ? v : null;
}

/** Maintainer text on one line: runs of whitespace (newlines included) become one space. */
export function oneLine(s: string): string {
  return splitWhitespace(s).join(" ");
}

const BUILDS_ON = "`baseline` or a landed submission's id; attribution only";

/** The limits a submission must stay within, as `[term, value]`; code is in backticks. The agent
 * brief prints them as list items, the page as a `<dl>`. */
export function limitRows(c: Json): [string, string][] {
  const out: [string, string][] = [];
  const editable = arr(get(c, "editable"))
    .filter((e): e is string => typeof e === "string")
    .map((p) => `\`${oneLine(p)}\``);
  if (editable.length > 0) out.push(["Editable", editable.join(", ")]);
  const patch = get(c, "submission_mode") === "patch";
  const maxPatch = asU64(get(c, "max_patch_bytes"));
  if (maxPatch !== null && patch) {
    out.push(["Patch file", `one file, \`challenges/${strOf(get(c, "slug"))}/submissions/<id>.patch\`, at most ${bytesText(maxPatch)}`]);
  }
  const maxBytes = asU64(get(c, "max_bytes"));
  if (maxBytes !== null) out.push([patch ? "Patched tree" : "Tree", `at most ${bytesText(maxBytes)}`]);
  if (patch) {
    out.push(
      ["Ids", "your GitHub login, a hyphen and a short name (`alice-unrolled`): lower-case letters, digits and hyphens, 3 to 63 characters"],
      ["Applies to", "the frozen baseline, never to another submission"],
      ["Builds-on", BUILDS_ON],
    );
  }
  return out;
}
