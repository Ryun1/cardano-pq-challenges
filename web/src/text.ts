// Text helpers that match Rust's str semantics (cb 0.6.3): characters are code points, whitespace
// is Unicode White_Space, and strings order by UTF-8 bytes.

/** patch.rs `is_invisible`: a control (Cc), bidi or zero-width format character, a line or
 * paragraph separator, or a tag character. */
export function isInvisible(c: number): boolean {
  return (
    c <= 0x1f ||
    (c >= 0x7f && c <= 0x9f) ||
    c === 0x061c ||
    c === 0x180e ||
    (c >= 0x200b && c <= 0x200f) ||
    (c >= 0x202a && c <= 0x202e) ||
    (c >= 0x2060 && c <= 0x2069) ||
    c === 0xfeff ||
    c === 0x2028 ||
    c === 0x2029 ||
    (c >= 0xe0000 && c <= 0xe007f)
  );
}

export function stripInvisible(s: string): string {
  let out = "";
  for (const ch of s) if (!isInvisible(ch.codePointAt(0)!)) out += ch;
  return out;
}

/** Rust `char::is_whitespace`: Unicode White_Space (U+0085 yes, U+FEFF no). */
function isWs(ch: string): boolean {
  const c = ch.codePointAt(0)!;
  return (
    (c >= 0x09 && c <= 0x0d) ||
    c === 0x20 ||
    c === 0x85 ||
    c === 0xa0 ||
    c === 0x1680 ||
    (c >= 0x2000 && c <= 0x200a) ||
    c === 0x2028 ||
    c === 0x2029 ||
    c === 0x202f ||
    c === 0x205f ||
    c === 0x3000
  );
}

export function charCount(s: string): number {
  let n = 0;
  for (const _ of s) n++;
  return n;
}

export function rustTrimStart(s: string): string {
  const cs = [...s];
  let i = 0;
  while (i < cs.length && isWs(cs[i]!)) i++;
  return cs.slice(i).join("");
}

export function rustTrimEnd(s: string): string {
  const cs = [...s];
  let j = cs.length;
  while (j > 0 && isWs(cs[j - 1]!)) j--;
  return cs.slice(0, j).join("");
}

export function rustTrim(s: string): string {
  return rustTrimStart(rustTrimEnd(s));
}

export function splitWhitespace(s: string): string[] {
  const out: string[] = [];
  let cur = "";
  for (const ch of s) {
    if (isWs(ch)) {
      if (cur !== "") out.push(cur);
      cur = "";
    } else cur += ch;
  }
  if (cur !== "") out.push(cur);
  return out;
}

/** Rust's `str` ordering (UTF-8 bytes) equals code point ordering. */
export function cmpRust(a: string, b: string): -1 | 0 | 1 {
  const x = a[Symbol.iterator]();
  const y = b[Symbol.iterator]();
  for (;;) {
    const p = x.next();
    const q = y.next();
    if (p.done) return q.done ? 0 : -1;
    if (q.done) return 1;
    const m = p.value.codePointAt(0)!;
    const n = q.value.codePointAt(0)!;
    if (m !== n) return m < n ? -1 : 1;
  }
}

/** pages.rs `clip`: at most `max` characters, `…` when cut. */
export function clip(s: string, max: number): string {
  const cs = [...s];
  if (cs.length <= max) return s;
  return cs.slice(0, max).join("") + "…";
}

/** pages.rs `clip_words`: cut at a word boundary, no dangling opener or separator. */
export function clipWords(s: string, max: number): string {
  const all = [...s];
  if (all.length <= max) return s;
  const cut = all.slice(0, max);
  const inside = !isWs(all[max]!);
  let end = cut.length;
  if (inside) {
    for (let i = cut.length - 1; i >= 0; i--) {
      if (isWs(cut[i]!)) {
        end = i;
        break;
      }
    }
  }
  const kept = cut.slice(0, end);
  while (kept.length > 0) {
    const c = kept[kept.length - 1]!;
    if (isWs(c) || "([{,;:-–".includes(c)) kept.pop();
    else break;
  }
  return kept.join("") + "…";
}

const utf8 = new TextEncoder();
const blen = (s: string): number => utf8.encode(s).length;

/** pages.rs `redact_emails`: any space-separated word shaped like an address becomes `[email]`.
 * Offsets are UTF-8 byte offsets, as in Rust. */
export function redactEmails(s: string): string {
  return s
    .split(" ")
    .map((w) => {
      const i = w.indexOf("@");
      if (i <= 0) return w;
      const domain = w.slice(i + 1);
      const d = domain.indexOf(".");
      if (d <= 0) return w;
      let t = [...domain];
      while (t.length > 0 && ".,);:".includes(t[t.length - 1]!)) t.pop();
      return blen(domain.slice(0, d)) + 1 < blen(t.join("")) ? "[email]" : w;
    })
    .join(" ");
}

/** pages.rs `plain`: Markdown inline syntax to plain text. */
export function plain(md: string): string {
  let out = "";
  let rest = md;
  for (;;) {
    const i = rest.indexOf("[");
    if (i < 0) break;
    out += rest.slice(0, i);
    const tail = rest.slice(i + 1);
    const j = tail.indexOf("](");
    const k = j < 0 ? -1 : tail.indexOf(")", j);
    if (j >= 0 && k >= 0 && !tail.slice(0, j).includes("[")) {
      out += tail.slice(0, j);
      rest = tail.slice(k + 1);
    } else {
      out += "[";
      rest = tail;
    }
  }
  out += rest;
  out = out.replaceAll("**", "").replaceAll("`", "");
  return redactEmails(splitWhitespace(out).join(" "));
}
