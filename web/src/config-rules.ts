// The value rules `site.toml` and `--base-url` share with the markup builders (cb 0.6.3
// pages/config.rs and pages.rs). Ported here for html.ts; Task 3 owns config.ts and reuses these.
import { isInvisible, charCount, splitWhitespace } from "./text.ts";

/** A parsed `#rrggbb` colour: three channels, so no string from `site.toml` reaches CSS. */
export type Rgb = readonly [number, number, number];

const MAX_LINK = 200;
const LINK_PREFIX = "https://github.com/";

const isAlnum = (c: number): boolean =>
  (c >= 0x30 && c <= 0x39) || (c >= 0x41 && c <= 0x5a) || (c >= 0x61 && c <= 0x7a);

function allCodes(s: string, ok: (c: number) => boolean): boolean {
  for (let i = 0; i < s.length; i++) if (!ok(s.charCodeAt(i))) return false;
  return true;
}

/** `[A-Za-z0-9-]{1,39}/[A-Za-z0-9._-]{1,100}` */
export function isRepo(s: string): boolean {
  const i = s.indexOf("/");
  if (i < 0) return false;
  const owner = s.slice(0, i);
  const name = s.slice(i + 1);
  return (
    owner.length >= 1 &&
    owner.length <= 39 &&
    allCodes(owner, (c) => isAlnum(c) || c === 0x2d) &&
    name.length >= 1 &&
    name.length <= 100 &&
    allCodes(name, (c) => isAlnum(c) || c === 0x2e || c === 0x5f || c === 0x2d)
  );
}

/** A `https://github.com/` URL of at most 200 characters with nothing that could end an
 * attribute or a URL early, and no invisible character. */
export function isLink(s: string): boolean {
  if (!s.startsWith(LINK_PREFIX) || charCount(s) > MAX_LINK) return false;
  for (const ch of s) {
    const c = ch.codePointAt(0)!;
    if (
      splitWhitespace(ch).length === 0 ||
      isInvisible(c) || // covers every control character
      ch === '"' ||
      ch === "<" ||
      ch === ">" ||
      ch === "\\"
    )
      return false;
  }
  return true;
}

const EXTERNAL_PUNCT = "-._~:/?#[]!$&'()*+,;=%";

/** An `https://` URL for `context.toml`'s `[[links]]`: at most 300 ASCII characters, a host of
 * `[A-Za-z0-9.-]` with a dot and no credentials. */
export function isExternal(s: string): boolean {
  if (!s.startsWith("https://")) return false;
  const rest = s.slice(8);
  const host = rest.split(/[/?#]/, 1)[0] ?? "";
  return (
    s.length <= 300 &&
    host.includes(".") &&
    !host.startsWith(".") &&
    !host.endsWith(".") &&
    allCodes(host, (c) => isAlnum(c) || c === 0x2e || c === 0x2d) &&
    allCodes(rest, (c) => isAlnum(c) || (c < 128 && EXTERNAL_PUNCT.includes(String.fromCharCode(c))))
  );
}

/** `#rrggbb` as its three channels (case-insensitive hex), else null. */
export function parseRgb(s: string): Rgb | null {
  if (!/^#[0-9A-Fa-f]{6}$/.test(s)) return null;
  const h = (i: number): number => parseInt(s.slice(i, i + 2), 16);
  return [h(1), h(3), h(5)];
}

export type BaseUrl = { ok: true; value: string } | { ok: false; error: string };

/** pages.rs `base_url`: `--base-url` as the site uses it, trailing slashes dropped. Refused:
 * anything not starting `http://` or `https://`; an empty authority; credentials; whitespace;
 * control and invisible characters; `?` `#` `"` `<` `>` `\` and the backtick. */
export function baseUrl(raw: string): BaseUrl {
  const authorityOk = (rest: string): boolean => {
    const authority = rest.split("/", 1)[0] ?? "";
    return authority !== "" && !authority.includes("@");
  };
  let ok = ["http://", "https://"].some((scheme) => raw.startsWith(scheme) && authorityOk(raw.slice(scheme.length)));
  if (ok) {
    for (const ch of raw) {
      if (
        splitWhitespace(ch).length === 0 ||
        isInvisible(ch.codePointAt(0)!) ||
        "?#\"<>\\`".includes(ch)
      ) {
        ok = false;
        break;
      }
    }
  }
  if (!ok) {
    return {
      ok: false,
      error: `--base-url ${JSON.stringify(raw)}: an http:// or https:// URL with a host, and no credentials, query, fragment, whitespace, invisible or control characters, or any of " < > \\ \``,
    };
  }
  return { ok: true, value: raw.replace(/\/+$/, "") };
}
