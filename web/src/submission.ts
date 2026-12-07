// The part of cb 0.6.3 pages/submission.rs that other pages share. Task 14 (the submission page)
// extends this file.
import { Href } from "./html.ts";

/** The page a diff path gets: `diffs/<slug>/<key>.patch` -> `<slug>/s/<key>.html`. null for any
 * other shape, or when the page path would not be an `Href.internal` path. */
export function pagePath(slug: string, diff: string): string | null {
  const pre = `diffs/${slug}/`;
  if (!diff.startsWith(pre) || !diff.endsWith(".patch") || diff.length < pre.length + 6) return null;
  const key = diff.slice(pre.length, diff.length - 6);
  if (key === "" || key.includes("/")) return null;
  const p = `${slug}/s/${key}.html`;
  return Href.internal(p, 0) !== null ? p : null;
}
