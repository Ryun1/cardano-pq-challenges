#!/usr/bin/env bash
# A throwaway repository for scripts/test/web-parity.sh: this repository's challenges as they are
# at HEAD, changed to reach inputs the real data never does.
#
#   scripts/dev/web-fixture.sh <hostile|edge|private> <dir>
#
# <dir> must not exist or be empty. The fixture starts from `git archive HEAD` (challenges/,
# site.toml and candidates/ when there is one), is changed, then committed in a new git
# repository at <dir>, so `cb feed`'s `git hash-object` checks run on it as on the real one.
#
#   hostile  every needle of scripts/dev/hostile-cases.tsv, markup (</script><img …>,
#            "><svg onload=x>), a U+202E bidi override, a U+E0041 tag character, 😀×300 and a
#            10 000-character line, in aiken-lms's last promoted results.jsonl entry (by, model,
#            harness, summary), context.toml's display strings, PROMPT.md, the README title and
#            that entry's patch file. The patch also gains files with CRLF lines, an astral line
#            under and one over 2000 code points, a compiled .hex file between source files, a
#            file longer than 400 lines, and a final bare CR; the entry's patch_sha is rewritten.
#   edge     plutus-slh-dsa closed; aiken-lms's results.jsonl cut to its baseline line (no
#            record, empty board); plutus-slh-dsa's last promoted patch padded past 512 KiB
#            (cb's MAX_PATCH); a second [[upcoming]] entry, and one naming a listed challenge.
#   private  site.toml without `repo` (a private repository).
set -euo pipefail

HERE=$(CDPATH='' cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
REPO=$(CDPATH='' cd -- "$HERE/../.." && pwd)

usage() { echo 'usage: web-fixture.sh <hostile|edge|private> <dir>' >&2; exit 2; }
[ $# -eq 2 ] || usage
MODE=$1
DIR=$2
case $MODE in hostile | edge | private) ;; *) usage ;; esac
command -v node >/dev/null 2>&1 || { echo 'web-fixture.sh: node is not on PATH' >&2; exit 2; }

mkdir -p -- "$DIR"
[ -z "$(ls -A -- "$DIR")" ] || { echo "web-fixture.sh: $DIR is not empty" >&2; exit 2; }
DIR=$(CDPATH='' cd -- "$DIR" && pwd)

PATHS=(challenges site.toml)
if git -C "$REPO" cat-file -e HEAD:candidates 2>/dev/null; then PATHS+=(candidates); fi
git -C "$REPO" archive --format=tar HEAD -- "${PATHS[@]}" | tar -x -C "$DIR"
git -C "$REPO" show HEAD:.gitattributes >"$DIR/.gitattributes"

g() {
  git -C "$DIR" -c user.name=web-fixture -c user.email=web-fixture@example.invalid \
    -c core.autocrlf=false -c commit.gpgsign=false "$@"
}
g init -q -b main

# The changes, in node (always there: the parity gate runs web/ with it). The patch_sha
# rewrites use `git hash-object --no-filters`, the command cb's patch_blob_id runs.
node --input-type=module - "$MODE" "$DIR" "$REPO/scripts/dev/hostile-cases.tsv" <<'JS'
import { readFileSync, writeFileSync } from "node:fs";
import { execFileSync } from "node:child_process";

const [mode, dir, tsv] = process.argv.slice(2);
const read = (p) => readFileSync(`${dir}/${p}`, "utf8");
const write = (p, s) => writeFileSync(`${dir}/${p}`, s);
const blob = (p) =>
  execFileSync("git", ["-C", dir, "hash-object", "--no-filters", "--", p], { encoding: "utf8" }).trim();

// results.jsonl: only the lines changed are serialised again, the others stay byte for byte.
const lines = (p) => read(p).split("\n").filter((l) => l !== "");
const lastPromoted = (rows) => {
  for (let i = rows.length - 1; i >= 0; i--) if (JSON.parse(rows[i]).status === "promoted") return i;
  throw new Error("no promoted entry");
};
const repatch = (slug, change) => {
  const p = `challenges/${slug}/results.jsonl`;
  const rows = lines(p);
  const i = lastPromoted(rows);
  const e = JSON.parse(rows[i]);
  const file = `challenges/${slug}/submissions/${e.submission}.patch`;
  change(e, file);
  e.patch_sha = blob(file);
  rows[i] = JSON.stringify(e);
  write(p, rows.join("\n") + "\n");
};

if (mode === "hostile") {
  const tsvNeedles = readFileSync(tsv, "utf8")
    .split("\n")
    .filter((l) => l !== "" && !l.startsWith("#") && !l.startsWith("case\t"))
    .map((l) => l.split("\t")[3]);
  const special = [
    "</script><img src=x onerror=alert(1)>",
    '"><svg onload=x>',
    "bidi \u202Eevil\u202C",
    "tag \u{E0041} char",
  ];
  const emoji = "😀".repeat(300);
  const long = "0123456789".repeat(1000);
  const all = [...special, ...tsvNeedles, emoji, long];
  const one = all.join(" ");
  // A TOML basic string: JSON's escapes are TOML's, bar DEL (none here).
  const toml = (s) => JSON.stringify(s);

  repatch("aiken-lms", (e, file) => {
    for (const k of ["by", "model", "harness", "summary"]) e[k] = `${e[k]} ${one}`;
    const lf = all.map((n) => `+${n}`).join("\n");
    const crlf = special.map((n) => `+${n}\r\n`).join("");
    const section = (name, body, n) =>
      `diff --git a/${name} b/${name}\nnew file mode 100644\n--- /dev/null\n+++ b/${name}\n@@ -0,0 +1,${n} @@\n${body}`;
    const many = Array.from({ length: 450 }, (_, i) => `+line ${i} </script>`).join("\n");
    write(
      file,
      read(file) +
        section("src/aaa-hostile.ak", `${lf}\n`, all.length) +
        section("src/crlf.ak", crlf, special.length) +
        section("src/astral-short.ak", `+${"😀".repeat(1500)}\n`, 1) +
        section("src/zz-extra.flat.hex", "+0101002229800aba2aba1aba0aab9eaab9d\n", 1) +
        section("src/many.ak", `${many}\n`, 450) +
        section("src/astral-long.ak", `+${"😀".repeat(2100)}\n`, 1) +
        section("src/tail.ak", `+the last line ends in a bare CR\r`, 1),
    );
  });

  // context.toml: cb refuses the whole section when an older field (one_line, stakes,
  // cautions, sources) is too long, and leaves out a display field (name, title, …) that is
  // too long or holds a control, bidi or tag character. So each field gets as many needles as
  // fit its limit, the older fields all of them, the display fields only the visible ones.
  const chars = (s) => [...s].length;
  const fit = (pieces, max) => {
    let out = "";
    for (const p of pieces) {
      const sep = out === "" ? "" : " ";
      if (chars(out) + chars(sep) + chars(p) <= max) {
        out += sep + p;
        continue;
      }
      const room = max - chars(out) - chars(sep);
      if (room > 0) out += sep + [...p].slice(0, room).join("");
      break;
    }
    return out;
  };
  const visible = all.filter((n) => !/[\u202A-\u202E\u{E0000}-\u{E007F}]/u.test(n));
  const ctx = "challenges/aiken-lms/context.toml";
  let c = read(ctx);
  const fields = [
    ["one_line", all, 200],
    ["stakes", all, 1500],
    ["name", visible, 60],
    ["title", visible, 120],
    ["headline", visible, 120],
    ["params", visible, 60],
    ["diagram_title", visible, 60],
    ["diagram_caption", visible, 200],
    ["judge_note", visible, 1500],
  ];
  for (const [k, pieces, max] of fields) {
    const re = new RegExp(`^${k} = ".*"$`, "m");
    if (!re.test(c)) throw new Error(`context.toml: no ${k}`);
    c = c.replace(re, () => `${k} = ${toml(fit(pieces, max))}`);
  }
  // One more item in each list, within its count limit (plain 4, rules 6, links 8).
  const lists = [
    ["cautions", all, 1500],
    ["sources", all, 400],
    ["plain", visible, 600],
    ["rules", visible, 200],
  ];
  for (const [k, pieces, max] of lists) {
    const re = new RegExp(`^${k} = \\[\n`, "m");
    if (!re.test(c)) throw new Error(`context.toml: no ${k} list`);
    c = c.replace(re, (m) => `${m}  ${toml(fit(pieces, max))},\n`);
  }
  const label = toml(fit(visible, 200));
  c = c.replace(/^links = \[\n/m, (m) => `${m}  { label = ${label}, url = "https://example.com/x", note = ${label} },\n`);
  write(ctx, c);

  // PROMPT.md is cut at 2000 characters: the needles go first, the short ones on CRLF lines.
  const prompt = "challenges/aiken-lms/PROMPT.md";
  write(prompt, `${special.join("\r\n")}\r\n\n${all.join("\n\n")}\n\n${read(prompt)}`);
  // The README's title is what follows `# <slug>` on its first line.
  const readme = "challenges/aiken-lms/README.md";
  const r = read(readme);
  if (!r.startsWith("# aiken-lms\n")) throw new Error("README.md: no `# aiken-lms` title");
  write(readme, r.replace(/^# aiken-lms\n/, () => `# aiken-lms ${one}\n`));
}

if (mode === "edge") {
  const ch = "challenges/plutus-slh-dsa/challenge.toml";
  const t = read(ch).replace(/^status( *)= "open"/m, 'status$1= "closed"');
  if (t === read(ch)) throw new Error("challenge.toml: no open status");
  write(ch, t);

  const res = "challenges/aiken-lms/results.jsonl";
  const base = lines(res).filter((l) => JSON.parse(l).stage === "baseline");
  if (base.length !== 1) throw new Error("aiken-lms: not one baseline line");
  write(res, base[0] + "\n");

  // Past 512 KiB, with a two-byte character on every line so the cut can fall inside one.
  repatch("plutus-slh-dsa", (_e, file) => {
    const n = 40000;
    const pad = Array.from({ length: n }, (_, i) => `+padding é ${i}`).join("\n");
    write(
      file,
      `${read(file)}diff --git a/src/pad.ak b/src/pad.ak\nnew file mode 100644\n--- /dev/null\n+++ b/src/pad.ak\n@@ -0,0 +1,${n} @@\n${pad}\n`,
    );
  });

  const site = "site.toml";
  write(
    site,
    read(site) +
      `\n[[upcoming]]\nslug = "second-upcoming"\ntitle = "A second upcoming challenge"\none_line = "Shown after the first."\nwhen = "2027"\n` +
      `\n[[upcoming]]\nslug = "aiken-lms"\ntitle = "Already listed"\none_line = "Dropped: the slug is a listed challenge."\nwhen = "Never"\n`,
  );
}

if (mode === "private") {
  const site = "site.toml";
  const t = read(site).replace(/^repo = .*\n/m, "");
  if (t === read(site)) throw new Error("site.toml: no repo");
  write(site, t);
}
JS

g add -A
g commit -q -m "web-fixture: $MODE"
echo "web-fixture.sh: $MODE fixture in $DIR"
