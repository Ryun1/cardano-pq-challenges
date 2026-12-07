import test from "node:test";
import assert from "node:assert/strict";
import {
  isInvisible, stripInvisible, clip, clipWords, plain, redactEmails,
  rustTrim, rustTrimStart, rustTrimEnd, splitWhitespace, charCount, cmpRust,
} from "../src/text.ts";

const INVISIBLE = [
  0x0, 0x7, 0x1b, 0x7f, 0x9f, 0x061c, 0x180e, 0x200b, 0x200c, 0x200d, 0x200e, 0x200f,
  0x202a, 0x202b, 0x202c, 0x202d, 0x202e, 0x2060, 0x2061, 0x2062, 0x2063, 0x2064,
  0x2065, 0x2066, 0x2067, 0x2068, 0x2069, 0xfeff, 0x2028, 0x2029, 0xe0000, 0xe0001,
  0xe0020, 0xe007f,
];
const VISIBLE = [0x61, 0x20, 0xe9, 0x200a, 0x2070, 0x2027, 0xfefe, 0x2014, 0xe0080, 0xdffff];

test("the invisible predicate covers controls, bidi and zero-width", () => {
  for (const c of INVISIBLE) assert.ok(isInvisible(c), c.toString(16));
  for (const c of VISIBLE) assert.ok(!isInvisible(c), c.toString(16));
  const s = String.fromCodePoint(...INVISIBLE);
  assert.equal(stripInvisible(`a${s}b`), "ab");
  assert.equal(stripInvisible("x\u{E0041}y\u200By"), "xyy");
});

test("clip", () => {
  assert.equal(clip("abcdef", 3), "abc…");
  assert.equal(clip("abc", 3), "abc");
  assert.equal(clip("a😀b😀c", 3), "a😀b…");
  assert.equal(charCount("a😀b"), 3);
});

test("clipWords", () => {
  assert.equal(clipWords("one two three", 9), "one two…");
  assert.equal(clipWords("one (two three", 6), "one…");
  assert.equal(clipWords("one two", 7), "one two");
  assert.equal(clipWords("onetwothree", 5), "onetw…");
  assert.equal(clipWords("a😀 b😀 c", 4), "a😀…");
});

test("plain and redactEmails", () => {
  assert.equal(
    plain("Make [cardano-ledger](https://x.org/a) **fast**, `src/`\n  only"),
    "Make cardano-ledger fast, src/ only",
  );
  assert.equal(plain("a [b] c"), "a [b] c");
  assert.equal(plain("mail bob@example.com, or @alice"), "mail [email] or @alice");
  assert.equal(redactEmails("a@b.c x@y.co. @z.com q@é.é"), "[email] [email] @z.com [email]");
  assert.equal(redactEmails("a@b. a@.com"), "a@b. a@.com");
  assert.equal(redactEmails("a  b@c.de"), "a  [email]");
});

test("rustTrim follows Unicode White_Space", () => {
  assert.equal(rustTrim("\uFEFFa\u0085"), "\uFEFFa");
  assert.equal(rustTrim(" \u00A0\u3000a\u2028 "), "a");
  assert.equal(rustTrimStart("  a "), "a ");
  assert.equal(rustTrimEnd("  a "), "  a");
});

test("splitWhitespace", () => {
  assert.deepEqual(splitWhitespace("a\u0085b\uFEFFc"), ["a", "b\uFEFFc"]);
  assert.deepEqual(splitWhitespace("  "), []);
  assert.deepEqual(splitWhitespace(" a  b\n"), ["a", "b"]);
});

test("cmpRust orders by code point, as Rust orders by UTF-8", () => {
  assert.equal(cmpRust("\uFFFF", "😀"), -1);
  assert.equal("\uFFFF" < "😀", false);
  assert.equal(cmpRust("😀", "\uFFFF"), 1);
  assert.equal(cmpRust("a", "a"), 0);
  assert.equal(cmpRust("a", "ab"), -1);
});
