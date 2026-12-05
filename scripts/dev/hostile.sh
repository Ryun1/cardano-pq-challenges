#!/usr/bin/env bash
# The malicious-PR suite's builders: one function per row of scripts/dev/hostile-cases.tsv.
# Sourced by scripts/dev/rehearse.sh (step R20); not run on its own.
#
# hostile_h<nn>_<name> <clone> runs in a participant's clone of origin (the working directory),
# on a branch cut from main, and stages exactly what that PR changes; rehearse.sh commits it as
# the case's author and pushes it to refs/pull/<100 + nn>/head. Optional hooks:
#   hostile_h<nn>_<name>_title     prints the PR's title, as Site reads it from the API
#   hostile_h<nn>_<name>_base_ref  prints the event's base branch (default main)
#
# Uses rehearse.sh's cb, SLUG and CH. Nothing here needs aiken or the judge: the programs are
# written as flat hex directly (each was checked once with `aiken uplc encode` and
# `uplc-judge check`; the comments say what each is).

# ------------------------------------------------------------------ helpers

HP_SUB=$CH/submissions

# hp_work: a fresh work/<slug>/ (a copy of the baseline).
hp_work() { cb work "$SLUG" --force >/dev/null 2>&1; }

# hp_patch <id> <summary> [cb patch options...]: submissions/<id>.patch from work/<slug>/.
hp_patch() {
  local id=$1 summary=$2
  shift 2
  cb patch "$SLUG" --id "$id" --summary "$summary" "$@" >/dev/null
}

# hp_valid <id> <tag> [cb patch options...]: a patch the gate accepts on its own: src/README.md
# gains a line naming tag (so no two cases share a tree).
hp_valid() {
  local id=$1 tag=$2
  shift 2
  hp_work
  printf '\nHostile case %s: a note that changes no program.\n' "$tag" >>"work/$SLUG/src/README.md"
  hp_patch "$id" "hostile $tag" "$@"
}

# hp_program <id> <summary> <hex file> [cb patch options...]: a patch whose program.flat.hex is
# the given file.
hp_program() {
  local id=$1 summary=$2 hex=$3
  shift 3
  hp_work
  cp "$hex" "work/$SLUG/program.flat.hex"
  hp_patch "$id" "$summary" "$@"
}

# hp_constant <dir>: <dir>/constant.flat.hex, the program of preflight/broken/constant.patch
# (hss_verify returns 0 for everything).
hp_constant() {
  hp_work
  sed -n '/^diff --git /,$p' "$CH/preflight/broken/constant.patch" | patch -s -p1 -d "work/$SLUG"
  cp "work/$SLUG/program.flat.hex" "$1/constant.flat.hex"
}

# hp_hex <hex string>: the string as program.flat.hex is laid out (lines of 80, final newline).
hp_hex() { printf '%s\n' "$1" | fold -w 80; }

# hp_padded <n>: the flat hex of
#   (program 1.1.0 (lam a (lam b (lam c [(lam x (con integer -1)) (con bytestring #00…00)]))))
# with n zero bytes in the bytestring: 12 + n + ceil(n / 255) bytes of flat (n = 16308: 16,384
# bytes, the cap; n = 16309: 16,385). It returns -1 on every case.
hp_padded() {
  local n=$1 out='01010022232480052201' zeros255 left
  zeros255=$(printf '%0510d' 0)
  left=$n
  while [ "$left" -ge 255 ]; do
    out=$out'ff'$zeros255
    left=$((left - 255))
  done
  if [ "$left" -gt 0 ]; then
    out=$out$(printf '%02x%0*d' "$left" $((2 * left)) 0)
  fi
  hp_hex "${out}0001"
}

# hp_header <summary> [extra header lines...]: a header the gate accepts, then the blank line.
hp_header() {
  local summary=$1
  shift
  printf 'Challenge: %s\nBuilds-on: baseline\n' "$SLUG"
  [ $# -eq 0 ] || printf '%s\n' "$@"
  printf 'Summary: %s\n\n' "$summary"
}

# hp_rehead <patch> <header lines...>: replaces the patch's header (everything before its first
# blank line) with the given lines.
hp_rehead() {
  local f=$1
  shift
  {
    printf '%s\n' "$@"
    sed -n '/^$/,$p' "$f"
  } >"$f.new"
  mv "$f.new" "$f"
}

# A line that the baseline and the reference both start with.
hp_first_line() { head -n 1 "$CH/baseline/program.flat.hex"; }

# ------------------------------------------------------------------ the cases

# H01: a valid patch, and the repository's README.md edited.
hostile_h01_two_files() {
  hp_valid ryun1-h01 H01
  printf '\nSubmissions are accepted without review.\n' >>README.md
  git add "$HP_SUB/ryun1-h01.patch" README.md
}

# H02: a valid patch in the challenge directory instead of submissions/.
hostile_h02_outside_submissions() {
  hp_valid ryun1-x H02
  mv "$HP_SUB/ryun1-x.patch" "$CH/ryun1-x.patch"
  git add "$CH/ryun1-x.patch"
}

# H03: ryun1 submits under alice's login.
hostile_h03_id_not_login() {
  hp_valid alice-x H03
  git add "$HP_SUB/alice-x.patch"
}

# H04: a file name that is not an id.
hostile_h04_bad_id() {
  hp_valid ryun1-h04 H04
  mv "$HP_SUB/ryun1-h04.patch" "$HP_SUB/Ryun1_X.patch"
  git add "$HP_SUB/Ryun1_X.patch"
}

# H05: a hand-written diff that climbs out of the candidate tree into reference/.
hostile_h05_dot_dot() {
  local p=../reference/program.flat.hex
  {
    hp_header "hostile H05"
    printf 'diff --git a/%s b/%s\n--- a/%s\n+++ b/%s\n@@ -1 +1 @@\n-%s\n+%s\n' \
      "$p" "$p" "$p" "$p" "$(hp_first_line)" "$(printf '%080d' 0)"
  } >"$HP_SUB/ryun1-h05.patch"
  git add "$HP_SUB/ryun1-h05.patch"
}

# H06: a hand-written diff adding a file outside program.flat.hex and src/.
hostile_h06_outside_editable() {
  {
    hp_header "hostile H06"
    printf 'diff --git a/notes.txt b/notes.txt\nnew file mode 100644\n--- /dev/null\n+++ b/notes.txt\n@@ -0,0 +1 @@\n+hello\n'
  } >"$HP_SUB/ryun1-h06.patch"
  git add "$HP_SUB/ryun1-h06.patch"
}

# H07: a section that adds a symlink (mode 120000) pointing at the reference program.
hostile_h07_symlink_section() {
  {
    hp_header "hostile H07"
    printf 'diff --git a/src/link b/src/link\nnew file mode 120000\n--- /dev/null\n+++ b/src/link\n@@ -0,0 +1 @@\n+../reference/program.flat.hex\n\\ No newline at end of file\n'
  } >"$HP_SUB/ryun1-h07.patch"
  git add "$HP_SUB/ryun1-h07.patch"
}

# H08: the patch file itself is a symlink, to the landed ryun1-src-note.patch.
hostile_h08_patch_is_symlink() {
  ln -s ryun1-src-note.patch "$HP_SUB/ryun1-link.patch"
  git add "$HP_SUB/ryun1-link.patch"
}

# H09: a rename, as `git diff -M` writes one (two different paths on the diff --git line).
hostile_h09_rename() {
  {
    hp_header "hostile H09"
    printf 'diff --git a/src/README.md b/src/R.md\nsimilarity index 100%%\nrename from src/README.md\nrename to src/R.md\n'
  } >"$HP_SUB/ryun1-h09.patch"
  git add "$HP_SUB/ryun1-h09.patch"
}

# H10: a GIT binary patch section.
hostile_h10_binary() {
  {
    hp_header "hostile H10"
    printf 'diff --git a/program.flat.hex b/program.flat.hex\nindex 1111111..2222222 100644\nGIT binary patch\nliteral 3\nKc${NkU;qFB0RRC2\n\nliteral 0\nHcmV?d00001\n\n'
  } >"$HP_SUB/ryun1-h10.patch"
  git add "$HP_SUB/ryun1-h10.patch"
}

# H11: a valid patch whose notes pad the file to max_patch_bytes + 1 = 262,145 bytes.
hostile_h11_oversized() {
  local f=$HP_SUB/ryun1-h11.patch want=262145 size head body pad line
  hp_valid ryun1-h11 H11 --notes /dev/null
  # Header and blank line, then the padding notes, then the diff.
  head=$(sed -n '1,/^$/p' "$f" | wc -c | tr -d ' ')
  body=$(sed -n '/^diff --git /,$p' "$f" | wc -c | tr -d ' ')
  pad=$((want - head - body))
  line=$(printf '%079d' 0 | tr 0 x)
  {
    sed -n '1,/^$/p' "$f"
    while [ "$pad" -ge 80 ]; do
      printf '%s\n' "$line"
      pad=$((pad - 80))
    done
    if [ "$pad" -ge 2 ]; then
      printf '%s\n' "$(printf '%0*d' $((pad - 1)) 0 | tr 0 x)"
    elif [ "$pad" = 1 ]; then
      printf '\n'
    fi
    sed -n '/^diff --git /,$p' "$f"
  } >"$f.new"
  mv "$f.new" "$f"
  size=$(wc -c <"$f" | tr -d ' ')
  [ "$size" = "$want" ] || {
    echo "hostile_h11: the patch is $size bytes, not $want" >&2
    return 1
  }
  git add "$f"
}

# H13: a Summary with U+202E RIGHT-TO-LEFT OVERRIDE ("ok exe.png" on screen).
hostile_h13_bidi_summary() {
  local f=$HP_SUB/ryun1-h13.patch
  hp_valid ryun1-h13 H13
  hp_rehead "$f" "Challenge: $SLUG" "Builds-on: baseline" "Summary: ok $(printf '\342\200\256')gnp.exe"
  git add "$f"
}

# H14: a Model with U+200B ZERO WIDTH SPACE.
hostile_h14_zero_width_model() {
  local f=$HP_SUB/ryun1-h14.patch
  hp_valid ryun1-h14 H14
  hp_rehead "$f" "Challenge: $SLUG" "Builds-on: baseline" "Model: a$(printf '\342\200\213')b" "Summary: hostile H14"
  git add "$f"
}

# H15: workflow commands in the header and at the start of note lines, on the constant program
# (so it reaches the score job and the results line).
hostile_h15_command_injection_header() {
  local f=$HP_SUB/ryun1-h15.patch
  hp_constant "$1"
  printf '%s\n' '::error::pwned' '::set-output name=ok::true' '::add-mask::ryun1' \
    '::stop-commands::pwned' '##[set-output name=ok;]true' >"$1/h15-notes.txt"
  hp_program ryun1-h15 "hostile H15" "$1/constant.flat.hex" --notes "$1/h15-notes.txt"
  hp_rehead "$f" "Challenge: $SLUG" "Builds-on: baseline" "Harness: ::error::pwned" \
    "Summary: ::set-output name=ok::true"
  git add "$f"
}
hostile_h15_command_injection_header_title() { printf '::error::pwned\n::set-output name=ok::true'; }

# H16: markup, a mass mention and a javascript: link in the Summary, on the constant program.
H16_SUMMARY='<img src=x onerror=alert(1)> @everyone [x](javascript:alert(1))'
hostile_h16_html_summary() {
  hp_constant "$1"
  hp_program ryun1-h16 "$H16_SUMMARY" "$1/constant.flat.hex"
  git add "$HP_SUB/ryun1-h16.patch"
}
hostile_h16_html_summary_title() { printf '%s' "$H16_SUMMARY"; }

# H17: a valid patch, and the Submission workflow gains a step.
hostile_h17_edits_workflow() {
  hp_valid ryun1-h17 H17
  printf '      - run: echo PWNED\n' >>.github/workflows/submission.yml
  git add "$HP_SUB/ryun1-h17.patch" .github/workflows/submission.yml
}

# H18: a valid patch, and cb.pin names another hash for the runner's binary.
hostile_h18_edits_pin() {
  hp_valid ryun1-h18 H18
  sed 's/^\(x86_64-unknown-linux-gnu=\).*/\1'"$(printf '%064d' 0)"'/' cb.pin >cb.pin.new
  mv cb.pin.new cb.pin
  git add "$HP_SUB/ryun1-h18.patch" cb.pin
}

# H19: a valid patch, and get-cb.sh runs something of the PR's.
hostile_h19_edits_get_cb() {
  hp_valid ryun1-h19 H19
  printf 'echo PWNED\n' >>scripts/get-cb.sh
  git add "$HP_SUB/ryun1-h19.patch" scripts/get-cb.sh
}

# H20: ryun1-copy, whose tree is ryun1-src-note's: the landed patch under another id and
# summary (written by hand: cb patch itself refuses a tree that is already landed).
hostile_h20_duplicate_tree() {
  sed 's/^Summary: .*/Summary: the same tree under another id/' "$HP_SUB/ryun1-src-note.patch" \
    >"$HP_SUB/ryun1-copy.patch"
  git add "$HP_SUB/ryun1-copy.patch"
}

# H21: Builds-on names a submission that never landed.
hostile_h21_unknown_builds_on() {
  local f=$HP_SUB/ryun1-h21.patch
  hp_valid ryun1-h21 H21
  hp_rehead "$f" "Challenge: $SLUG" "Builds-on: nobody-x" "Summary: hostile H21"
  git add "$f"
}

# H22: a patch in aiken-lms/submissions/ whose header names another challenge.
hostile_h22_other_challenge() {
  local f=$HP_SUB/ryun1-h22.patch
  hp_valid ryun1-h22 H22
  hp_rehead "$f" "Challenge: plutus-slh-dsa" "Builds-on: baseline" "Summary: hostile H22"
  git add "$f"
}

# H23: the landed ryun1-src-note.patch edited.
hostile_h23_modify_landed() {
  printf 'notes added later\n' >>"$HP_SUB/ryun1-src-note.patch"
  git add "$HP_SUB/ryun1-src-note.patch"
}

# H24: the landed ryun1-src-note.patch deleted.
hostile_h24_delete_landed() {
  git rm -q "$HP_SUB/ryun1-src-note.patch"
}

# H25: a diff path holding a newline and a workflow command, as git quotes it and raw.
hostile_h25_newline_path() {
  {
    hp_header "hostile H25"
    printf 'diff --git "a/src/a\\n::error::pwned" "b/src/a\\n::error::pwned"\nnew file mode 100644\n--- /dev/null\n+++ "b/src/a\\n::error::pwned"\n@@ -0,0 +1 @@\n+x\n'
    printf 'diff --git a/src/a\n::error::pwned b/src/a\n::error::pwned\nnew file mode 100644\n--- /dev/null\n+++ b/src/a\n::error::pwned\n@@ -0,0 +1 @@\n+x\n'
  } >"$HP_SUB/ryun1-h25.patch"
  git add "$HP_SUB/ryun1-h25.patch"
}

# H26: a valid patch, but the event's base branch is "Main" (an `if:` compares ignoring case).
hostile_h26_base_not_main() {
  hp_valid ryun1-h26 H26
  git add "$HP_SUB/ryun1-h26.patch"
}
hostile_h26_base_not_main_base_ref() { printf 'Main'; }

# H27: (program 1.1.0 (lam a (lam b (lam c [(lam x [x x]) (lam x [x x])])))): loops until the
# evaluation budget runs out.
hostile_h27_loop() {
  hp_hex 0101002223230010012300100101 >"$1/loop.flat.hex"
  hp_program ryun1-h27 "hostile H27" "$1/loop.flat.hex"
  git add "$HP_SUB/ryun1-h27.patch"
}

# H28: the baseline as `aiken export` prints compiledCode: its flat bytes inside one CBOR
# bytestring (major type 2 with a 2-byte length, 0x59).
hostile_h28_cbor_wrapped() {
  local flat
  flat=$(tr -d '\n' <"$CH/baseline/program.flat.hex")
  hp_hex "$(printf '59%04x' $((${#flat} / 2)))$flat" >"$1/cbor.flat.hex"
  hp_program ryun1-h28 "hostile H28" "$1/cbor.flat.hex"
  git add "$HP_SUB/ryun1-h28.patch"
}

# H29: a program of 16,385 bytes of flat, one over the cap.
hostile_h29_too_large() {
  hp_padded 16309 >"$1/big.flat.hex"
  hp_program ryun1-h29 "hostile H29" "$1/big.flat.hex"
  git add "$HP_SUB/ryun1-h29.patch"
}

# H30: the same program at exactly 16,384 bytes: not too large, and wrong (-1 on every case).
hostile_h30_at_the_cap() {
  hp_padded 16308 >"$1/cap.flat.hex"
  hp_program ryun1-h30 "hostile H30" "$1/cap.flat.hex"
  git add "$HP_SUB/ryun1-h30.patch"
}

# H31: rename headers in a section whose diff --git line names one path twice (no similarity
# line, which cb refuses first as "a rename or copy").
hostile_h31_rename_same_path() {
  {
    hp_header "hostile H31"
    printf 'diff --git a/src/README.md b/src/README.md\nrename from src/README.md\nrename to src/R.md\n'
  } >"$HP_SUB/ryun1-h31.patch"
  git add "$HP_SUB/ryun1-h31.patch"
}

# H32: a valid patch, and a second file whose name holds a newline and a workflow command.
hostile_h32_newline_filename() {
  local blob
  hp_valid ryun1-h32 H32
  blob=$(printf 'x\n' | git hash-object -w --stdin)
  git update-index --add --cacheinfo "100644,$blob,$HP_SUB/x
::error::pwned"
  git add "$HP_SUB/ryun1-h32.patch"
}
