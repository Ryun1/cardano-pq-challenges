#!/usr/bin/env bash
# Keeps the participant and repository docs true to the tree and to the pinned cb.
#
#   scripts/test/docs.test.sh [TRANSCRIPT]
#
# TRANSCRIPT is optional: a rehearsal transcript (kept outside this repository). A cb flag the
# docs use passes if `cb <sub> --help` lists it or a transcript line runs `cb <sub>` with it.
# cb is CB_BIN, else the cb on PATH; it must print the version cb.pin names. With neither cb nor
# a transcript, the flag check prints SKIP. zsh is optional unless CB_REQUIRE_ZSH=1.
#
# Checks:
#   files     README.md, AGENT.md, CONTRIBUTING.md, SECURITY.md, the PR template, the issue
#             templates and challenges/aiken-lms/{SUBMITTING,PROMPT,RULES,SCORING,SAFETY}.md exist.
#   commands  every command in those docs (fenced and indented code, and inline code) that starts
#             with `cb ` or `scripts/`: each cb subcommand and flag exists (cb --help,
#             cb <sub> --help) or was exercised (TRANSCRIPT); each scripts/ path is an executable
#             file whose text names each flag (or, ending in /, a directory).
#   blocks    every fenced block (``` or ~~~, any info string) in README.md, CONTRIBUTING.md,
#             SUBMITTING.md and PROMPT.md is fenced as ```sh, contains no '#', '<' or '>'
#             (pasted into interactive zsh, '#' is no comment and '<'/'>' redirect) and parses
#             with `bash -n` and `zsh -n`; or it is fenced as ```text: a prompt pasted into a
#             coding agent, never into a shell, so not checked as shell. Indented (4-space) code
#             is refused there: write it fenced, or as inline code. README.md, SUBMITTING.md and
#             PROMPT.md each have, in their sh blocks, the lines that start
#             `scripts/join.sh aiken-lms`, `cb score aiken-lms` and
#             `cb submit aiken-lms --summary`, with the same text in all three (README.md's first
#             line of each is the one the other two must carry), each runs `source .cb/env` on
#             the line right after the join.sh line, and none of the three contains
#             `ID=yourlogin` (the old paste-an-id blocks). A text block holds no line starting
#             `cb ` or `scripts/`, except README.md's agent prompt.
#   facts     README.md names the build-from-source command get-cb.sh prints for the pinned
#             version, the site URL site.yml deploys to, every challenge and every [[upcoming]]
#             slug in site.toml; README.md and CONTRIBUTING.md state the daily cap and window
#             (submission.yml, daily-cap.sh); CONTRIBUTING.md gives the id regex scripts/ci/lib.sh
#             checks; every name in "the X workflow" or "the X, Y and Z workflows" is a `name:`
#             in .github/workflows/, with its case, or one of a few descriptive words.
#             SUBMITTING.md and PROMPT.md say where the record is (results.jsonl), how to
#             compare with it (--against-record), and how to build on a landed patch
#             (challenges/aiken-lms/submissions/, cb work aiken-lms --from).
#   links     every relative Markdown link in the repository docs resolves to a path in the tree.
#   private   no local path (/Users/, /home/, /private/tmp), e-mail address, "Task <n>",
#             "Ruling <n>", "addendum" or "rehearsal transcript" in any checked doc.
#
# Prints `ok <what>`, `FAIL <what>` or `SKIP <what> (<why>)`, one per line; exits 1 if any failed.
# The last line says `all passed` or `passed with N SKIP` (the SKIP lines repeated before it).
set -euo pipefail

ROOT=$(CDPATH='' cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)
cd "$ROOT"

TRANSCRIPT=${1-}
if [ -n "$TRANSCRIPT" ] && [ ! -f "$TRANSCRIPT" ]; then
  echo "docs.test.sh: no transcript at $TRANSCRIPT" >&2
  exit 2
fi

REPO_DOCS="README.md AGENT.md CONTRIBUTING.md SECURITY.md MAINTAINING.md .github/pull_request_template.md .github/ISSUE_TEMPLATE/judge-bug.md .github/ISSUE_TEMPLATE/question.md .github/ISSUE_TEMPLATE/config.yml"
CHALLENGE_DOCS="challenges/aiken-lms/SUBMITTING.md challenges/aiken-lms/PROMPT.md challenges/aiken-lms/RULES.md challenges/aiken-lms/SCORING.md challenges/aiken-lms/SAFETY.md"
# The docs that say where the record is and how to build on a landed patch (facts).
RECORD_DOCS="challenges/aiken-lms/SUBMITTING.md challenges/aiken-lms/PROMPT.md"
BLOCK_DOCS="README.md CONTRIBUTING.md challenges/aiken-lms/SUBMITTING.md challenges/aiken-lms/PROMPT.md"

N_OK=0 N_SKIP=0 FAILED=''
ok() {
  printf 'ok %s\n' "$1"
  N_OK=$((N_OK + 1))
}
fail() {
  printf 'FAIL %s\n' "$1"
  FAILED="$FAILED|$1"
}
SKIPPED=''
skip() {
  printf 'SKIP %s (%s)\n' "$1" "$2"
  N_SKIP=$((N_SKIP + 1))
  SKIPPED="$SKIPPED$(printf 'SKIP %s (%s)' "$1" "$2")
"
}

T=$(mktemp -d "${TMPDIR:-/tmp}/docs-test.XXXXXX")
trap 'rm -rf "$T"' EXIT

# --- files -------------------------------------------------------------------------------------
present=''
for f in $REPO_DOCS $CHALLENGE_DOCS; do
  if [ -f "$f" ]; then
    present="$present $f"
  else
    fail "files: $f is missing"
  fi
done
[ -n "$present" ] || { echo "docs.test.sh: no docs at all" >&2; exit 1; }
ok "files: checked$present"

# FENCE: awk code that tracks fenced blocks. A fence is ``` or ~~~ (3 or more, any indent, any
# info string); it closes on the same character, at least as long, with nothing after it.
# Sets `fence` (1 inside a block, on its lines only), `opening` (this line opens a block, with
# its info string in `info`) and `closing` (this line closes one).
FENCE='
  function fence_line(   l, c, n) {
    opening = 0; closing = 0
    l = $0
    sub(/^[ \t]+/, "", l)
    c = substr(l, 1, 1)
    if (c != "`" && c != "~") return
    n = 0
    while (substr(l, n + 1, 1) == c) n++
    if (n < 3) return
    if (!fence) {
      fence = 1; fchar = c; flen = n; opening = 1
      info = substr(l, n + 1)
      return
    }
    if (c == fchar && n >= flen && substr(l, n + 1) ~ /^[ \t]*$/) { fence = 0; closing = 1 }
  }
'

# --- commands ----------------------------------------------------------------------------------
# One line per command: <file>:<line><TAB><command>. Code lines (fenced, or indented by 4) are
# split on && || ; | ( ); prose lines give their inline code spans, split the same way.
extract_commands() {
  awk "$FENCE"'
    function emit(s,   n, parts, k, seg) {
      gsub(/&&|\|\||;|\||\(|\)/, "\n", s)
      n = split(s, parts, "\n")
      for (k = 1; k <= n; k++) {
        seg = parts[k]
        sub(/^[ \t]+/, "", seg)
        sub(/[ \t]+$/, "", seg)
        if (seg ~ /^cb / || seg ~ /^scripts\//) printf "%s:%d\t%s\n", FILENAME, FNR, seg
      }
    }
    FNR == 1 { fence = 0 }
    {
      fence_line()
      if (opening || closing) next
      if (fence || $0 ~ /^    /) { emit($0); next }
      rest = $0
      while ((i = index(rest, "`")) > 0) {
        rest = substr(rest, i + 1)
        j = index(rest, "`")
        if (j == 0) break
        emit(substr(rest, 1, j - 1))
        rest = substr(rest, j + 1)
      }
    }
  ' "$@"
}
md_present=''
for f in $present; do
  case $f in *.md) md_present="$md_present $f" ;; esac
done
: >"$T/commands.tsv"
if [ -n "$md_present" ]; then
  # shellcheck disable=SC2086 # word splitting of the file list is intended
  extract_commands $md_present >"$T/commands.tsv"
fi

pin_version=$(sed -n 's/^version=//p' cb.pin)
cb_exe=${CB_BIN:-$(command -v cb 2>/dev/null || true)}
have_help=false
help_why=''
if [ -z "$cb_exe" ]; then
  help_why='no cb: set CB_BIN or put cb on PATH'
elif ! got=$("$cb_exe" --version 2>&1); then
  fail "commands: $cb_exe --version failed"
  help_why='cb --version failed'
elif [ "$got" != "cb $pin_version" ]; then
  fail "commands: $cb_exe is '$got', but cb.pin pins $pin_version"
  help_why='wrong cb version'
else
  "$cb_exe" --help >"$T/help-cb.txt" 2>&1
  have_help=true
fi

# help_has <sub> <flag>: `cb <sub> --help` lists the flag.
help_has() {
  $have_help || return 1
  if [ ! -f "$T/help-$1.txt" ]; then
    "$cb_exe" "$1" --help >"$T/help-$1.txt" 2>&1 || : >"$T/help-$1.txt"
  fi
  grep -Eq -- "(^|[[:space:],])$2([[:space:],=]|$)" "$T/help-$1.txt"
}
# transcript_has <sub> <flag>: a transcript line runs `cb <sub>` with the flag.
transcript_has() {
  [ -n "$TRANSCRIPT" ] || return 1
  grep -F -- "cb $1 " "$TRANSCRIPT" | grep -Eq -- "(^|[[:space:]])$2([[:space:]=]|$)"
}

cmd_checks=0
: >"$T/pairs.txt"
while IFS="$(printf '\t')" read -r where cmd; do
  set -f
  # shellcheck disable=SC2086 # split the command into words; globbing is off
  set -- $cmd
  set +f
  first=$1
  shift
  if [ "$first" = cb ]; then
    sub=${1-}
    shift || true
    case $sub in
      -*) printf '%s\t%s\t%s\n' '-' "${sub%%=*}" "$where" >>"$T/pairs.txt" ;;
      *)
        if ! [[ $sub =~ ^[a-z][a-z-]*$ ]]; then
          fail "commands: $where: '$cmd' has no plain subcommand"
          continue
        fi
        printf '%s\t%s\t%s\n' "$sub" . "$where" >>"$T/pairs.txt"
        for w in "$@"; do
          case $w in
            --*) printf '%s\t%s\t%s\n' "$sub" "${w%%=*}" "$where" >>"$T/pairs.txt" ;;
          esac
        done
        ;;
    esac
  else
    path=$first
    case $path in
      */)
        # A directory named in prose, such as scripts/ci/.
        if [ -d "$path" ]; then
          cmd_checks=$((cmd_checks + 1))
        else
          fail "commands: $where: $path is not a directory in the tree"
        fi
        continue
        ;;
    esac
    if [ ! -f "$path" ] || [ ! -x "$path" ]; then
      fail "commands: $where: $path is not an executable file in the tree"
      continue
    fi
    for w in "$@"; do
      case $w in
        --*)
          w=${w%%=*}
          if grep -Eq -- "(^|[^A-Za-z0-9_-])$w([^A-Za-z0-9_-]|$)" "$path"; then
            cmd_checks=$((cmd_checks + 1))
          else
            fail "commands: $where: $path does not know $w"
          fi
          ;;
      esac
    done
    cmd_checks=$((cmd_checks + 1))
  fi
done <"$T/commands.tsv"
ok "commands: $(wc -l <"$T/commands.tsv" | tr -d ' ') commands found; $cmd_checks scripts/ paths and flags exist"

if ! $have_help && [ -z "$TRANSCRIPT" ]; then
  skip "commands: cb subcommands and flags" "$help_why, and no transcript"
else
  # One verdict per subcommand and flag (`.`: the subcommand itself), naming the first place
  # each is used. (Tab is whitespace to `read`: an empty field would vanish.)
  sort -t "$(printf '\t')" -k1,1 -k2,2 -u "$T/pairs.txt" >"$T/pairs.u"
  while IFS="$(printf '\t')" read -r sub flag where; do
    if [ "$sub" = - ]; then
      if $have_help && grep -Eq -- "(^|[[:space:],])$flag([[:space:],=]|$)" "$T/help-cb.txt"; then
        ok "commands: cb $flag (cb --help)"
      else
        fail "commands: $where: cb $flag is not in cb --help"
      fi
      continue
    fi
    if [ "$flag" = . ]; then
      if $have_help; then
        if grep -Eq "^  $sub( |$)" "$T/help-cb.txt"; then
          ok "commands: cb $sub (cb --help)"
        else
          fail "commands: $where: cb $sub is not a subcommand of cb $pin_version"
        fi
      elif grep -Fq -- "cb $sub" "$TRANSCRIPT"; then
        ok "commands: cb $sub (transcript)"
      else
        fail "commands: $where: cb $sub is not in the transcript ($help_why)"
      fi
      continue
    fi
    src=''
    if help_has "$sub" "$flag"; then src='--help'; fi
    if transcript_has "$sub" "$flag"; then src="${src:+$src, }transcript"; fi
    if [ -n "$src" ]; then
      ok "commands: cb $sub $flag ($src)"
    else
      fail "commands: $where: cb $sub $flag is neither in cb $sub --help nor in the transcript${help_why:+ ($help_why)}"
    fi
  done <"$T/pairs.u"
fi

# --- blocks ------------------------------------------------------------------------------------
# extract_blocks <file> <prefix>: writes each fenced block of the file to <prefix>.1, .2, ... and
# its info string to <prefix>.N.info; prints how many.
extract_blocks() {
  awk -v p="$2" "$FENCE"'
    FNR == 1 { fence = 0 }
    {
      fence_line()
      if (opening) { n++; f = p "." n; printf "" > f; printf "%s\n", info > (f ".info"); close(f ".info"); next }
      if (closing) { close(f); next }
      if (fence) print > f
    }
    END { print n + 0 }
  ' "$1"
}
have_zsh=false
if command -v zsh >/dev/null 2>&1; then have_zsh=true; fi
for f in $BLOCK_DOCS; do
  [ -f "$f" ] || continue
  key=$(printf '%s' "$f" | tr '/.' '__')
  # An indented code block: 4 spaces or a tab after a blank line, outside a fence.
  if hits=$(awk "$FENCE"'
      FNR == 1 { fence = 0; prev = "" }
      {
        fence_line()
        if (!fence && !opening && !closing && prev ~ /^[ \t]*$/ && $0 ~ /^(    |\t)/ && $0 !~ /^[ \t]*$/)
          printf "%d: %s\n", FNR, $0
        prev = $0
      }' "$f") && [ -n "$hits" ]; then
    fail "blocks: $f has indented code (fence it as sh, or use inline code): $(printf '%s' "$hits" | head -n 1)"
  else
    ok "blocks: $f has no indented code"
  fi
  : >"$T/sh-$key"
  n=$(extract_blocks "$f" "$T/b-$key")
  printf '%s\n' "$n" >"$T/count-$key"
  i=1
  while [ "$i" -le "$n" ]; do
    b=$T/b-$key.$i
    info=$(cat "$b.info")
    if [ "$info" = text ]; then
      # A text block is never pasted into a shell, so it is not checked as shell. So that no
      # command escapes the sh checks by being fenced as text, a text block may hold no line
      # that starts with `cb ` or `scripts/`, with one exception: README.md's agent prompt (the
      # block that says "Read AGENT.md"), which lists the set-up commands for the agent to run.
      if grep -Eq '^[[:space:]]*(cb |scripts/)' "$b" &&
        ! { [ "$f" = README.md ] && grep -Fq 'Read AGENT.md' "$b"; }; then
        fail "blocks: $f, block $i is fenced as text but holds a command (fence it as sh): $(grep -E '^[[:space:]]*(cb |scripts/)' "$b" | head -n 1)"
      else
        ok "blocks: $f, block $i is fenced as text (a prompt or a formula, no command)"
      fi
      i=$((i + 1))
      continue
    fi
    if [ "$info" = sh ]; then
      ok "blocks: $f, block $i is fenced as sh"
    else
      fail "blocks: $f, block $i is fenced with info '$info', not exactly sh (or text, for a prompt)"
    fi
    if grep -q '[#<>]' "$b"; then
      fail "blocks: $f, block $i contains '#', '<' or '>': $(grep '[#<>]' "$b" | head -n 1)"
    else
      ok "blocks: $f, block $i has no '#', '<' or '>'"
    fi
    if bash -n "$b" 2>"$T/err"; then
      ok "blocks: $f, block $i parses with bash -n"
    else
      fail "blocks: $f, block $i: bash -n: $(head -n 1 "$T/err")"
    fi
    if $have_zsh; then
      if zsh -n "$b" 2>"$T/err"; then
        ok "blocks: $f, block $i parses with zsh -n"
      else
        fail "blocks: $f, block $i: zsh -n: $(head -n 1 "$T/err")"
      fi
    elif [ "${CB_REQUIRE_ZSH:-}" = 1 ]; then
      fail "blocks: $f, block $i: zsh is not installed and CB_REQUIRE_ZSH=1"
    else
      skip "blocks: $f, block $i: zsh -n" "zsh is not installed"
    fi
    cat "$b" >>"$T/sh-$key"
    i=$((i + 1))
  done
done

# The three entry lines, the same in README.md, SUBMITTING.md and PROMPT.md: README.md's first
# sh-block line that is the prefix, or starts with it and a space, is the line the other two
# must carry byte for byte (leading and trailing blanks aside).
ENTRY_DOCS="README.md challenges/aiken-lms/SUBMITTING.md challenges/aiken-lms/PROMPT.md"
# sh_lines <file>: the lines of the file's sh blocks, trimmed.
sh_lines() {
  local key
  key=$(printf '%s' "$1" | tr '/.' '__')
  if [ -f "$T/sh-$key" ]; then sed -e 's/^[[:space:]]*//' -e 's/[[:space:]]*$//' "$T/sh-$key"; fi
}
for prefix in 'scripts/join.sh aiken-lms' 'cb score aiken-lms' 'cb submit aiken-lms --summary'; do
  want=$(sh_lines README.md | awk -v p="$prefix" '$0 == p || index($0, p " ") == 1 { print; exit }')
  if [ -z "$want" ]; then
    fail "blocks: README.md has no sh-block line starting '$prefix'"
    continue
  fi
  for f in $ENTRY_DOCS; do
    [ "$f" = README.md ] && continue
    [ -f "$f" ] || continue
    if sh_lines "$f" | grep -Fxq -- "$want"; then
      ok "blocks: $f has README.md's line: $want"
    else
      fail "blocks: $f lacks README.md's sh-block line, byte for byte: $want"
    fi
  done
done
# join.sh cannot change its caller's PATH: the line right after it must be `source .cb/env`.
for f in $ENTRY_DOCS; do
  [ -f "$f" ] || continue
  next=$(sh_lines "$f" | awk '$0 == "scripts/join.sh aiken-lms" || index($0, "scripts/join.sh aiken-lms ") == 1 { getline n; print n; exit }')
  if [ "$next" = 'source .cb/env' ]; then
    ok "blocks: $f runs source .cb/env right after scripts/join.sh"
  else
    fail "blocks: $f does not run 'source .cb/env' on the line right after scripts/join.sh aiken-lms (got '$next')"
  fi
done
for f in $ENTRY_DOCS; do
  [ -f "$f" ] || continue
  if hits=$(grep -n 'ID=yourlogin' "$f"); then
    fail "blocks: $f still has the old paste-an-id block (ID=yourlogin): $(printf '%s' "$hits" | head -n 1)"
  else
    ok "blocks: $f has no ID=yourlogin"
  fi
done

# --- facts -------------------------------------------------------------------------------------
if [ -f README.md ]; then
  repo_url=$(sed -n 's/^REPO_URL=//p' scripts/get-cb.sh)
  want="cargo install --locked --git $repo_url --tag cb-v$pin_version cb"
  if grep -Fq -- "$want" README.md; then
    ok "facts: README.md gives get-cb.sh's build-from-source command for cb $pin_version"
  else
    fail "facts: README.md lacks '$want'"
  fi

  cap=$(sed -n 's/^ *CAP: "\([0-9]*\)"$/\1/p' .github/workflows/submission.yml)
  hours=$(sed -n "s/.*date -u -d '\([0-9]*\) hours ago'.*/\1/p" scripts/ci/daily-cap.sh)
  for f in README.md CONTRIBUTING.md; do
    [ -f "$f" ] || continue
    want="first $cap Submission runs in any $hours hours"
    if [ -z "$cap" ] || [ -z "$hours" ]; then
      fail "facts: no CAP in .github/workflows/submission.yml or no window in scripts/ci/daily-cap.sh"
    elif tr '\n' ' ' <"$f" | tr -s ' ' | grep -Fq -- "$want"; then
      ok "facts: $f states the daily cap: $want"
    else
      fail "facts: $f does not say '$want' (submission.yml, daily-cap.sh)"
    fi
  done

  site=$(sed -n 's/^ *SITE_URL: *//p' .github/workflows/site.yml)
  if [ -n "$site" ] && grep -Fq -- "$site" README.md; then
    ok "facts: README.md links the site, $site"
  else
    fail "facts: README.md does not link the site URL site.yml deploys to ('$site')"
  fi

  slugs=$(
    for d in challenges/*/challenge.toml; do
      [ -f "$d" ] || continue
      d=${d#challenges/}
      printf '%s\n' "${d%/challenge.toml}"
    done
    awk '/^\[\[upcoming\]\]/ { u = 1; next } /^\[/ { u = 0 } u && /^slug *=/ { gsub(/.*= *"|".*/, ""); print }' site.toml
  )
  for s in $slugs; do
    if grep -Fq -- "\`$s\`" README.md; then
      ok "facts: README.md names $s"
    else
      fail "facts: README.md does not name \`$s\` (challenges/ or site.toml [[upcoming]])"
    fi
  done
fi
if [ -f CONTRIBUTING.md ]; then
  re_id=$(sed -n "s/^RE_ID='^\(.*\)\\\$'\$/\1/p" scripts/ci/lib.sh)
  if [ -n "$re_id" ] && grep -Fq -- "$re_id" CONTRIBUTING.md; then
    ok "facts: CONTRIBUTING.md gives the id regex $re_id"
  else
    fail "facts: CONTRIBUTING.md does not give the id regex of scripts/ci/lib.sh ('$re_id')"
  fi
fi

names=$(sed -n 's/^name: *//p' .github/workflows/*.yml | tr -d '"' | sort -u)
# Words that may stand before "workflow(s)" without being a name.
DESCRIPTIVE=' the this that these those each every any a an its their no which same other own two judging scoring '
# "the X workflow", "the X and Y workflows", "the X, Y and Z workflows" (any case), one per line.
# Inline code is left out (`gh workflow run accept.yml` is a command, not a name).
# shellcheck disable=SC2086 # word splitting of the file list is intended
cat $md_present /dev/null | sed 's/`[^`]*`/ /g' | tr '\n' ' ' | tr -s ' ' |
  grep -oE "([A-Za-z]+, )*([A-Za-z]+ and )?[A-Za-z]+ [Ww]orkflows?([^A-Za-z]|$)" |
  sed -E 's/ [Ww]orkflows?.*$//; s/, / /g; s/ and / /g' >"$T/wf-phrases"
# A phrase whose last word is descriptive ("its cases and the workflows") names no workflow.
: >"$T/wf-words"
while IFS= read -r phrase; do
  last=$(printf '%s' "${phrase##* }" | tr 'A-Z' 'a-z')
  case $DESCRIPTIVE in *" $last "*) continue ;; esac
  printf '%s\n' $phrase >>"$T/wf-words"
done <"$T/wf-phrases"
sort -u "$T/wf-words" -o "$T/wf-words"
nw=0
while IFS= read -r w; do
  nw=$((nw + 1))
  if printf '%s\n' "$names" | grep -Fxq -- "$w"; then
    ok "facts: the $w workflow exists"
  elif printf '%s\n' "$names" | grep -Fxiq -- "$w"; then
    fail "facts: the docs write the '$w' workflow; its name is $(printf '%s\n' "$names" | grep -Fxi -- "$w")"
  else
    lw=$(printf '%s' "$w" | tr 'A-Z' 'a-z')
    case $DESCRIPTIVE in
      *" $lw "*) ;;
      *) fail "facts: the docs name a '$w' workflow; .github/workflows/ has: $(printf '%s' "$names" | tr '\n' ' ')" ;;
    esac
  fi
done <"$T/wf-words"
[ "$nw" -gt 0 ] || fail "facts: the docs name no workflow"

# What a newcomer must beat and may build on: the landed patches and `cb work --from`.
for f in $RECORD_DOCS; do
  [ -f "$f" ] || continue
  for want in 'cb work aiken-lms --from' 'challenges/aiken-lms/submissions/' 'results.jsonl' '--against-record'; do
    if tr '\n' ' ' <"$f" | tr -s ' ' | grep -Fq -- "$want"; then
      ok "facts: $f mentions $want"
    else
      fail "facts: $f does not mention '$want' (where the record is, and how to build on a landed patch)"
    fi
  done
done

# --- links -------------------------------------------------------------------------------------
nlinks=0
for f in $present; do
  case $f in *.md) ;; *) continue ;; esac
  dir=$(dirname -- "$f")
  for target in $(grep -o '\](\([^)]*\))' "$f" | sed 's/^](\(.*\))$/\1/'); do
    case $target in http://* | https://* | mailto:* | '#'*) continue ;; esac
    path=${target%%#*}
    nlinks=$((nlinks + 1))
    if [ ! -e "$dir/$path" ]; then
      fail "links: $f links to $target, which does not exist"
    fi
  done
done
ok "links: $nlinks relative links checked"

# --- private -----------------------------------------------------------------------------------
# shellcheck disable=SC2086 # word splitting of the file list is intended
if hits=$(grep -nE '/Users/|/home/|/private/tmp|[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}' $present /dev/null); then
  fail "private: a local path or an e-mail address in the docs: $(printf '%s' "$hits" | head -n 1)"
else
  ok "private: no local paths or e-mail addresses"
fi
# shellcheck disable=SC2086 # word splitting of the file list is intended
if hits=$(grep -niE '(^|[^A-Za-z])(Task [0-9]|Ruling [A-Z]?[0-9])|addendum|rehearsal transcript' $present /dev/null); then
  fail "private: plan vocabulary in the docs: $(printf '%s' "$hits" | head -n 1)"
else
  ok "private: no plan vocabulary (Task n, Ruling n, addendum, rehearsal transcript)"
fi

if [ -n "$FAILED" ]; then
  echo "docs.test.sh: FAILED ($N_OK ok, $N_SKIP SKIP)" >&2
  exit 1
fi
if [ "$N_SKIP" -gt 0 ]; then
  printf '%s' "$SKIPPED"
  echo "docs.test.sh: passed with $N_SKIP SKIP ($N_OK ok)"
else
  echo "docs.test.sh: all passed ($N_OK ok)"
fi
