// Rust's float formatting (`{}`, `{:.N}`, `{:e}`, `{:.Ne}`) for an f64, exactly. JS `String`/`toFixed`
// differ: they use exponents, and `toFixed` does not round the exact binary value to even.

/** The exact value of a finite, non-zero |v| as `digits / 10^k` (digits a BigInt, no scaling by 2). */
function exact(v: number): { n: bigint; k: number } {
  const dv = new DataView(new ArrayBuffer(8));
  dv.setFloat64(0, Math.abs(v));
  const bits = dv.getBigUint64(0);
  const be = Number((bits >> 52n) & 0x7ffn);
  const frac = bits & ((1n << 52n) - 1n);
  const m = be === 0 ? frac : frac | (1n << 52n);
  const e = (be === 0 ? 1 : be) - 1075; // v = m * 2^e
  if (e >= 0) return { n: m << BigInt(e), k: 0 };
  // m * 2^-k = m * 5^k / 10^k
  return { n: m * 5n ** BigInt(-e), k: -e };
}

/** n / 10^drop, rounded half to even. */
function roundDrop(n: bigint, drop: number): bigint {
  if (drop <= 0) return n * 10n ** BigInt(-drop);
  const p = 10n ** BigInt(drop);
  let q = n / p;
  const r = n % p;
  const twice = r * 2n;
  if (twice > p || (twice === p && (q & 1n) === 1n)) q += 1n;
  return q;
}

const negative = (v: number): boolean => v < 0 || Object.is(v, -0);

function special(v: number): string | null {
  if (Number.isNaN(v)) return "NaN";
  if (v === Infinity) return "inf";
  if (v === -Infinity) return "-inf";
  return null;
}

/** Rust `format!("{:.d}", v)`. */
export function rustFixed(v: number, d: number): string {
  const sp = special(v);
  if (sp !== null) return sp;
  const sign = negative(v) ? "-" : "";
  let digits: string;
  if (v === 0) digits = "0".repeat(d + 1);
  else {
    const { n, k } = exact(v);
    digits = roundDrop(n, k - d).toString();
    if (digits.length <= d) digits = "0".repeat(d + 1 - digits.length) + digits;
  }
  return sign + (d > 0 ? `${digits.slice(0, digits.length - d)}.${digits.slice(digits.length - d)}` : digits);
}

/** Shortest round-trip digits of finite |v| > 0 as Rust's flt2dec picks them: JS's digits, except
 * when the exact value is the midpoint of two equally short candidates, where JS picks the even one
 * and Rust the upper one. Returns the digit string and the decimal exponent of its first digit. */
function shortest(v: number): { digits: string; exp: number } {
  const a = Math.abs(v);
  const [m, ex] = a.toExponential().split("e") as [string, string];
  let digits = m.replace(".", "");
  let exp = Number(ex);
  const e10 = exp - (digits.length - 1); // a is about digits * 10^e10
  const { n, k } = exact(a);
  const s = e10 + k;
  const d2 = 2n * BigInt(digits) + 1n; // the midpoint above, times 2, in units of 10^e10
  const tie = s >= 0 ? 2n * n === d2 * 10n ** BigInt(s) : 2n * n * 10n ** BigInt(-s) === d2;
  if (tie) {
    const up = (BigInt(digits) + 1n).toString();
    if (Number(`${up}e${e10}`) === a) {
      exp += up.length - digits.length;
      digits = up.replace(/0+$/, "") || "0";
    }
  }
  return { digits, exp };
}

/** Rust `format!("{:e}", v)` (`d` null: shortest digits) or `format!("{:.de}", v)`. */
export function rustExp(v: number, d: number | null = null): string {
  const sp = special(v);
  if (sp !== null) return sp;
  const sign = negative(v) ? "-" : "";
  if (d === null) {
    const { digits, exp } = shortest(v);
    return `${sign}${digits[0]}${digits.length > 1 ? "." + digits.slice(1) : ""}e${exp}`;
  }
  if (v === 0) return `${sign}0${d > 0 ? "." + "0".repeat(d) : ""}e0`;
  const { n, k } = exact(v);
  const len = n.toString().length;
  let exp = len - k - 1;
  let digits = roundDrop(n, len - (d + 1)).toString();
  if (digits.length > d + 1) {
    exp += 1;
    digits = digits.slice(0, d + 1);
  }
  return `${sign}${digits[0]}${d > 0 ? "." + digits.slice(1) : ""}e${exp}`;
}

/** Rust `format!("{}", v)` for an f64: shortest round-trip digits, never an exponent. */
export function rustDisplay(v: number): string {
  const sp = special(v);
  if (sp !== null) return sp;
  if (v === 0) return Object.is(v, -0) ? "-0" : "0";
  const sign = v < 0 ? "-" : "";
  const { digits, exp: e } = shortest(v);
  let out: string;
  if (e >= digits.length - 1) out = digits + "0".repeat(e - (digits.length - 1));
  else if (e >= 0) out = `${digits.slice(0, e + 1)}.${digits.slice(e + 1)}`;
  else out = `0.${"0".repeat(-e - 1)}${digits}`;
  return sign + out;
}
