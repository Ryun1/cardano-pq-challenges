// Slugs (cb 0.6.3 challenge.rs `is_slug`) and the pages the site writes for them. A leaf module: page
// modules import it, never site.ts, so there is no import cycle.
import { arr, get, strOf, type Json } from "./json.ts";

/** Top-level names the site writes itself: a challenge with one of these slugs gets no page. */
export const RESERVED = ["assets", "feeds", "diffs", "people", "how", "join"];

/** challenge.rs `is_slug`. */
export function isSlug(s: string): boolean {
  return /^[a-z0-9]([a-z0-9-]{0,62}[a-z0-9])?$/.test(s);
}

/** The slugs whose pages the site writes: listed challenges whose `page` is set. */
export function pageSlugs(data: Json): string[] {
  const out: string[] = [];
  for (const c of arr(get(data, "challenges"))) {
    const slug = strOf(get(c, "slug"));
    if (isSlug(slug) && !RESERVED.includes(slug) && get(c, "page") === `${slug}/index.html`) out.push(slug);
  }
  return out;
}
