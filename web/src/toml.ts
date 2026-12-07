// A strict parser for exactly the TOML that `site.toml` uses (no vendored parser to audit):
// `[table]`, `[[array-of-tables]]`, bare keys, basic "..." and literal '...' strings, """ multi-line
// strings, arrays of scalars, booleans, integers and `#` comments. Anything else throws
// `toml: line N: unsupported syntax`; a duplicate key or table is an error as in TOML.

const BARE = /[A-Za-z0-9_-]/;

class Fail extends Error {}

export function parseToml(src: string): Record<string, unknown> {
  if (/\r(?!\n)/.test(src)) throw new Error("toml: line " + (src.slice(0, src.search(/\r(?!\n)/)).split("\n").length) + ": bare carriage return");
  const s = src.replace(/\r\n/g, "\n");
  let i = 0;
  const line = (at: number): number => s.slice(0, at).split("\n").length;
  const fail = (msg = "unsupported syntax", at = i): never => {
    throw new Fail(`toml: line ${line(at)}: ${msg}`);
  };
  const set = (o: Record<string, unknown>, k: string, v: unknown, at: number): void => {
    if (Object.hasOwn(o, k)) fail(`duplicate key \`${k}\``, at);
    Object.defineProperty(o, k, { value: v, enumerable: true, writable: true, configurable: true });
  };
  const ws = (): void => {
    while (s[i] === " " || s[i] === "\t") i++;
  };
  const comment = (): void => {
    if (s[i] !== "#") return;
    while (i < s.length && s[i] !== "\n") {
      const c = s.charCodeAt(i);
      if ((c < 0x20 && c !== 9) || c === 0x7f) fail("control character in comment");
      i++;
    }
  };
  const eol = (): void => {
    ws();
    comment();
    if (i < s.length && s[i] !== "\n") fail();
  };
  const bareKey = (): string => {
    const st = i;
    while (i < s.length && BARE.test(s[i]!)) i++;
    if (i === st) fail();
    return s.slice(st, i);
  };
  const codePoint = (n: number): string => {
    if (n > 0x10ffff || (n >= 0xd800 && n <= 0xdfff)) fail("invalid unicode escape");
    return String.fromCodePoint(n);
  };
  const escape = (multi: boolean): string => {
    // s[i] is the char after the backslash
    const c = s[i++];
    switch (c) {
      case "b": return "\b";
      case "t": return "\t";
      case "n": return "\n";
      case "f": return "\f";
      case "r": return "\r";
      case '"': return '"';
      case "\\": return "\\";
      case "u":
      case "U": {
        const n = c === "u" ? 4 : 8;
        const hex = s.slice(i, i + n);
        if (hex.length !== n || !/^[0-9A-Fa-f]+$/.test(hex)) fail("invalid unicode escape");
        i += n;
        return codePoint(parseInt(hex, 16));
      }
      default:
        if (multi && (c === " " || c === "\t" || c === "\n")) {
          // line-ending backslash: drop the newline and the whitespace that follows
          let j = i - 1;
          while (s[j] === " " || s[j] === "\t") j++;
          if (s[j] !== "\n") fail("invalid escape");
          while (s[j] === " " || s[j] === "\t" || s[j] === "\n") j++;
          i = j;
          return "";
        }
        return fail("invalid escape", i - 1);
    }
  };
  const basic = (): string => {
    i++; // opening quote
    let out = "";
    for (;;) {
      const ch = s[i];
      if (ch === undefined || ch === "\n") fail("unterminated string");
      if (ch === '"') {
        i++;
        return out;
      }
      const c = ch!.charCodeAt(0);
      if ((c < 0x20 && c !== 9) || c === 0x7f) fail("control character in string");
      if (ch === "\\") {
        i++;
        out += escape(false);
      } else {
        out += ch;
        i++;
      }
    }
  };
  const multiline = (): string => {
    i += 3;
    if (s[i] === "\n") i++;
    let out = "";
    for (;;) {
      const ch = s[i];
      if (ch === undefined) fail("unterminated string");
      if (ch === '"') {
        let n = 0;
        while (s[i + n] === '"') n++;
        i += n;
        if (n >= 3) {
          if (n > 5) fail("too many quotes");
          return out + '"'.repeat(n - 3);
        }
        out += '"'.repeat(n);
        continue;
      }
      const c = ch!.charCodeAt(0);
      if ((c < 0x20 && c !== 9 && c !== 10) || c === 0x7f) fail("control character in string");
      if (ch === "\\") {
        i++;
        out += escape(true);
      } else {
        out += ch;
        i++;
      }
    }
  };
  const literal = (): string => {
    i++;
    const st = i;
    for (;;) {
      const ch = s[i];
      if (ch === undefined || ch === "\n") fail("unterminated string");
      if (ch === "'") break;
      const c = ch!.charCodeAt(0);
      if ((c < 0x20 && c !== 9) || c === 0x7f) fail("control character in string");
      i++;
    }
    return s.slice(st, i++);
  };
  const scalar = (): string | boolean | number => {
    if (s.startsWith('"""', i)) return multiline();
    if (s[i] === '"') return basic();
    if (s.startsWith("'''", i)) return fail();
    if (s[i] === "'") return literal();
    const m = /^(?:true|false|[+-]?(?:0|[1-9][0-9]*))(?![0-9A-Za-z_.:+-])/.exec(s.slice(i, i + 40));
    if (!m) return fail();
    i += m[0].length;
    return m[0] === "true" ? true : m[0] === "false" ? false : Number(m[0]);
  };
  const skipBlank = (): void => {
    for (;;) {
      ws();
      comment();
      if (s[i] === "\n") i++;
      else return;
    }
  };
  const array = (): unknown[] => {
    i++;
    const out: unknown[] = [];
    for (;;) {
      skipBlank();
      if (s[i] === "]") {
        i++;
        return out;
      }
      if (i >= s.length) fail();
      out.push(scalar());
      skipBlank();
      if (s[i] === ",") i++;
      else if (s[i] !== "]") fail();
    }
  };

  const root: Record<string, unknown> = {};
  const tables = new Set<string>(); // `[name]` tables seen
  const arrays = new Set<string>(); // `[[name]]` arrays seen
  let cur = root;
  for (;;) {
    skipBlank();
    if (i >= s.length) break;
    const at = i;
    if (s.startsWith("[[", i)) {
      i += 2;
      ws();
      const k = bareKey();
      ws();
      if (!s.startsWith("]]", i)) fail();
      i += 2;
      eol();
      if (tables.has(k) || (Object.hasOwn(root, k) && !arrays.has(k))) fail(`duplicate table \`${k}\``, at);
      let list = root[k] as Record<string, unknown>[] | undefined;
      if (!list) {
        list = [];
        arrays.add(k);
        set(root, k, list, at);
      }
      cur = {};
      list.push(cur);
    } else if (s[i] === "[") {
      i++;
      ws();
      const k = bareKey();
      ws();
      if (s[i] !== "]") fail();
      i++;
      eol();
      if (tables.has(k) || arrays.has(k) || Object.hasOwn(root, k)) fail(`duplicate table \`${k}\``, at);
      tables.add(k);
      cur = {};
      set(root, k, cur, at);
    } else {
      const k = bareKey();
      ws();
      if (s[i] !== "=") fail();
      i++;
      ws();
      const v = s[i] === "[" ? array() : scalar();
      eol();
      set(cur, k, v, at);
    }
  }
  return root;
}
