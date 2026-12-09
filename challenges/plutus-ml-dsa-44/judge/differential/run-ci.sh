#!/usr/bin/env bash
# run-ci.sh <uplc-exe> <uplc-judge>: the Haskell differential, as CI runs it.
#
# The log (stdout) is meant to be read from the Actions page alone. In order:
#   1. the executable: its sha256 against uplc.pin, and its --version output;
#   2. a raw sample: BASE on toy cases a and e (sample/*.uplc, the same applied
#      programs the judge builds), run directly the way the judge runs the
#      executable, each with its command line, exit status, stdout and stderr;
#   3. divergence probes: divergence/<label>.uplc in the order of
#      divergence-probes.txt (rows 4 and 5 first), one `uplc-judge
#      differential --raw` run each. One line per probe: row, label, what ours
#      returned, what Haskell returned, the observed outcome and the expected
#      one; then Haskell's output (from the report, or from a direct run when
#      the judge saw an exit status other than 0 or 1);
#   4. agreement: `uplc-judge differential --raw` on every programs/*.flat.hex
#      with toy-cases.json, and on every probes/*.uplc (imported first) with
#      no arguments. Each report as one JSON line, then one line per case, and
#      Haskell's output for every case that did not agree;
#   4b. the wrapper: the baseline inside judge/wrapper/ on wrapper-cases
#      --seed 1, one more agreement run (skipped without judge/wrapper/);
#   then a summary, one JSON line. Report and summary lines are the only lines
#   that start with "{". Every other line comes from report.pl, which keeps
#   each one printable ASCII and bounded. The log always ends with one JSON
#   line: every exit prints one, and a run that stops anywhere else (a command
#   that fails under set -e, a broken tool, a signal) prints {"ok": false,
#   "detail": "run-ci.sh stopped ...", "exit": 2} from its EXIT trap and
#   exits 2 (128 + n when signal n ended it: bash keeps that status). Only
#   SIGKILL can end it without that line.
#
# The executable is run directly (sections 1, 2 and the direct runs of 3) only
# when its sha256 is the pin's, as the judge runs it: from a fresh temp
# directory, with LC_ALL as its only environment variable, stdin closed, and
# killed after DIRECT_LIMIT seconds. (Tests only: CB_UPLC_RUN_CI_TEST_SHA256
# names a stand-in's sha256 to accept instead; it may not be the pin's.)
#
# Exit (the most serious outcome wins: 1 > 2 > 3 > 0):
#   0 every agreement run ran and every case agrees, and no divergence probe
#     contradicts its expectation or was observed rust-laxer;
#   1 an agreement case disagrees or a program was refused, a divergence
#     probe's observed outcome contradicts its expectation, or a divergence
#     probe was observed rust-laxer, whatever its expectation ("unknown"
#     included: the judge returns a value where the node fails, which
#     needs a guard);
#   2 usage, I/O, import or infra failure, the executable is not the pinned
#     one, a broken divergence-probes.txt (exit 1 when it expects
#     "rust-laxer": that needs a guard, not an expectation), or a divergence
#     probe with an expectation that could not be compared;
#   3 not run (no pinned executable for this platform), or nothing was
#     compared.
# A divergence probe expected "unknown" changes the exit only when it is
# observed rust-laxer; any other outcome prints a ::warning:: with what was
# observed (and a row in the job summary). An observed "rust-laxer" prints
# an ::error:: whatever the expectation.
# Agreement success needs at least one program run and every run to exit 0
# with "ran": true. The first agreement run that exits 2 (a timeout, a crash,
# the wrong executable) ends the agreement section: the rest would most likely
# pay the same cost again. In the divergence section a timeout ends that
# section; any other failure is reported and the next probe runs.
#
# Duration. Each evaluation takes milliseconds; the bounds below are reached
# only if every run ends just under its timeout. The judge kills a case at
# 120 s and a direct run here is killed at DIRECT_LIMIT = 30 s. Section 1:
# 30 s; section 2: 2 x 30 s; section 3: 122 probes x (120 s + 30 s), 305 min;
# section 4: 6 programs x 5 cases + 6 probes = 36 cases x 120 s, 72 min;
# section 4b: the wrapper's 4 cases x 120 s, 8 min. In all about 6.4 h, so
# the CI job's 30-minute timeout is the real bound (the
# first timeout in section 3 ends it, so in practice 150 s there). A
# looping program costs one timeout in section 3 (it ends the section) and
# one per agreement run in section 4 (the first ends the section).
set -eEuo pipefail

# The single exit point: whatever ends the run, the log ends with one JSON
# line. Every deliberate exit prints its own and sets printed=1 first.
printed=0
failed_line=''
tmp=''
# The failing command's line, and inside a function the lines it was called
# from (digits and spaces only: safe in the JSON line).
trap 'failed_line="$LINENO${FUNCNAME[0]:+ in ${FUNCNAME[*]} called from lines ${BASH_LINENO[*]}}"' ERR
on_exit() {
  local status=$?
  [ -z "$tmp" ] || rm -rf "$tmp"
  if [ "$printed" = 0 ]; then
    printf '{"ok": false, "detail": "run-ci.sh stopped before its summary (status %s at line %s)", "exit": 2}\n' \
      "$status" "${failed_line:-unknown}"
    exit 2
  fi
}
trap on_exit EXIT

here=$(cd "$(dirname "$0")" && pwd)
DIRECT_LIMIT=30

if [ $# -ne 2 ]; then
  printed=1
  echo '{"ok": false, "detail": "usage: run-ci.sh <uplc-exe> <uplc-judge>"}'
  exit 2
fi
uplc=$1
judge=$2
# The direct runs change directory: the executable's path must be absolute.
case $uplc in
  /*) ;;
  *) uplc="$PWD/$uplc" ;;
esac

# fail <detail>: a broken kit copy or tool; exit 2 with one JSON line.
fail() {
  printed=1
  printf '{"ok": false, "detail": "%s"}\n' "$1"
  exit 2
}

command -v perl > /dev/null || fail "perl is needed to print the log"
perl -MJSON::PP -e 1 2> /dev/null || fail "perl's JSON::PP module is needed to print the log"
report() { perl "$here/report.pl" "$@"; }

# The expectations: <row> <label> <expect> per line, checked before anything
# runs.
expectations=$here/divergence-probes.txt
[ -f "$expectations" ] || fail "missing divergence-probes.txt"
probe_labels=''
probe_list=''
n_div=0
while read -r row label expect extra; do
  case $row in '' | '#'*) continue ;; esac
  [ -z "${extra:-}" ] || fail "divergence-probes.txt: more than 3 columns for $label"
  case $row in [1-9] | 1[0-9]) ;; *) fail "divergence-probes.txt: row $row is not 1-19" ;; esac
  case $label in
    "$row"-*) ;;
    *) fail "divergence-probes.txt: label $label does not start with $row-" ;;
  esac
  case $label in *[!A-Za-z0-9-]*) fail "divergence-probes.txt: bad label $label" ;; esac
  case ${expect:-} in
    unknown | agree | rust-stricter) ;;
    rust-laxer)
      # The judge would rank a program the node rejects: that needs a guard
      # (kit/src/eval.rs GUARDS), never a recorded expectation.
      printed=1
      printf '{"ok": false, "detail": "%s"}\n' "divergence-probes.txt: $label expects rust-laxer: the judge returns a value where the node fails; add a guard (GUARDS in kit/src/eval.rs) instead of recording it"
      exit 1
      ;;
    *) fail "divergence-probes.txt: $label expects '${expect:-}', not unknown, agree or rust-stricter" ;;
  esac
  case " $probe_labels " in *" $label "*) fail "divergence-probes.txt: $label is listed twice" ;; esac
  [ -f "$here/divergence/$label.uplc" ] || fail "divergence-probes.txt: missing divergence/$label.uplc"
  probe_labels="$probe_labels $label"
  probe_list="$probe_list$row $label $expect
"
  n_div=$((n_div + 1))
done < "$expectations"
[ "$n_div" -ge 1 ] || fail "divergence-probes.txt lists no probe"
for f in "$here"/divergence/*.uplc; do
  [ -f "$f" ] || continue
  label=$(basename "$f" .uplc)
  case " $probe_labels " in
    *" $label "*) ;;
    *) fail "divergence/$label.uplc is not listed in divergence-probes.txt" ;;
  esac
done

tmp=$(mktemp -d "${TMPDIR:-/tmp}/uplc-run-ci.XXXXXX")
printf '%s\n' '{"cases": [{"id": "probe", "args": []}]}' > "$tmp/probe-cases.json"
printf '%s' "$probe_list" > "$tmp/divergence-probes"

# ---- 1. the executable ------------------------------------------------------
echo "== 1. the Haskell executable =="
pin_sha=$(sed -n 's/^sha256=//p' "$here/uplc.pin")
pin_version=$(sed -n 's/^version=//p' "$here/uplc.pin")
want_sha=$pin_sha
if [ -n "${CB_UPLC_RUN_CI_TEST_SHA256:-}" ]; then
  [ "$CB_UPLC_RUN_CI_TEST_SHA256" != "$pin_sha" ] ||
    fail "CB_UPLC_RUN_CI_TEST_SHA256 may not name the pinned executable"
  want_sha=$CB_UPLC_RUN_CI_TEST_SHA256
fi
exe_sha=none
if [ -f "$uplc" ]; then
  exe_sha=$(shasum -a 256 "$uplc" | cut -d ' ' -f 1) || exe_sha=unreadable
fi
echo "  path:   $uplc"
echo "  sha256: $exe_sha"
echo "  pin:    $pin_sha (Haskell uplc $pin_version)"
direct_ok=0
if [ "$exe_sha" = "$want_sha" ]; then
  direct_ok=1
else
  echo "  not the pinned executable: it is not run directly here (the judge refuses it too)"
fi

# bounded <dir> <cmd...>: runs cmd in dir as the judge runs the executable,
# killed after DIRECT_LIMIT seconds. Its output goes to <dir>.stdout and
# <dir>.stderr, beside dir. Sets status, and timed_out (1 when it was killed).
bounded() {
  local dir=$1 pid dog
  shift
  (cd "$dir" && exec env -i LC_ALL=C.UTF-8 "$@" < /dev/null > "$dir.stdout" 2> "$dir.stderr") &
  pid=$!
  (
    trap 'kill "${s:-}" 2> /dev/null; exit 0' TERM
    sleep "$DIRECT_LIMIT" &
    s=$!
    wait "$s"
    : > "$dir.timed-out"
    kill -9 "$pid"
  ) > /dev/null 2>&1 &
  dog=$!
  if wait "$pid"; then status=0; else status=$?; fi
  kill "$dog" 2> /dev/null || true
  wait "$dog" 2> /dev/null || true
  timed_out=0
  [ ! -e "$dir.timed-out" ] || timed_out=1
}

# direct <name> <hex-file> <lines>: the executable on that program, exactly as
# the judge runs it, with the command, the exit status, stdout and stderr.
direct() {
  local name=$1 d
  d="$tmp/direct-$name"
  mkdir "$d"
  if ! perl -e 'local $/; my $h = <STDIN>; $h =~ s/\s+//g; binmode STDOUT; print pack("H*", $h)' \
    < "$2" > "$d/$name.flat"; then
    echo "  could not write $name.flat"
    return 0
  fi
  echo "  command (cwd: a fresh temp directory holding $name.flat; environment: only LC_ALL=C.UTF-8):"
  echo "    $uplc evaluate -i $name.flat --if flat --counting --builtin-semantics-variant E"
  bounded "$d" "$uplc" evaluate -i "$name.flat" --if flat --counting --builtin-semantics-variant E
  if [ "$timed_out" = 1 ]; then
    echo "  exit status: $status (killed after ${DIRECT_LIMIT} s)"
  else
    echo "  exit status: $status"
  fi
  report show stdout "$d.stdout" "$3"
  report show stderr "$d.stderr" "$3"
}

if [ "$direct_ok" = 1 ]; then
  mkdir "$tmp/version"
  bounded "$tmp/version" "$uplc" --version
  echo "  --version: exit status $status"
  report show stdout "$tmp/version.stdout" 10
  report show stderr "$tmp/version.stderr" 10
fi

# ---- 2. a raw sample --------------------------------------------------------
# The two lines below name the kit's toy BASE program, its cases a and e and
# the judge's own results for them: sample/base-case-{a,e}.uplc stay the toy's
# (kit/tests/run_ci_dry_run.rs pins them). A raw check of the executable;
# section 4 compares this challenge's programs.
echo "== 2. raw sample: the kit's toy BASE (not in programs/) on toy cases a (I 2, I 3) and e (B #00, I 1) =="
echo "  ours: case a returns (con integer 5) at cpu 548004, mem 2068; case e fails at cpu 20844, mem 132"
if [ "$direct_ok" = 1 ]; then
  for c in a e; do
    sample="$here/sample/base-case-$c.uplc"
    echo "  -- case $c ($(basename "$sample"))"
    if out=$("$judge" import "$sample" --out "$tmp/sample-$c.hex"); then
      direct "base-case-$c" "$tmp/sample-$c.hex" 40
    else
      echo "  import failed: $out"
    fi
  done
else
  echo "  not run: the executable is not the pinned one"
fi

# ---- 3. divergence probes ---------------------------------------------------
echo "== 3. divergence probes ($n_div, in the order of divergence-probes.txt) =="
if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
  {
    echo "### UPLC differential: divergence probes"
    echo
    echo "| row | label | rust | haskell | observed | expect |"
    echo "|---|---|---|---|---|---|"
  } >> "$GITHUB_STEP_SUMMARY" || true
fi
div_worst=0
div_unknown=0
div_as_expected=0
div_contradicted=0
div_uncheckable=0
div_stopped=0
# Observed outcomes, counted for the summary.
obs_agree=0
obs_rust_stricter=0
obs_rust_laxer=0
obs_mismatch=0
obs_not_compared=0
# record_div <status>: 1 > 2 > 3 > 0.
record_div() {
  case $1 in
    1) div_worst=1 ;;
    2) [ "$div_worst" = 1 ] || div_worst=2 ;;
    3) [ "$div_worst" != 0 ] || div_worst=3 ;;
  esac
}
# The list is read on fd 3: nothing in the loop can consume it.
while read -r row label expect <&3; do
  judge_status=0
  if [ "$div_stopped" = 1 ]; then
    out='{"ran": true, "cases": [{"id": "probe", "haskell": null, "agree": null, "why": "not run: an earlier divergence probe timed out"}]}'
  elif ! out=$("$judge" import "$here/divergence/$label.uplc" --out "$tmp/$label.hex"); then
    : # import's own JSON error is the report
  else
    out=$("$judge" differential --raw --program "$tmp/$label.hex" --cases "$tmp/probe-cases.json" --uplc "$uplc") ||
      judge_status=$?
  fi
  if ! lines=$(report divergence "$row" "$label" "$expect" <<< "$out"); then
    lines="uncheckable 0 0 not-compared
divergence row $row $label: report.pl failed on the judge's output"
  fi
  first=${lines%%$'\n'*}
  printf '%s\n' "${lines#*$'\n'}"
  read -r verdict probe_timed_out run_direct observed <<< "$first"
  case ${observed:-} in
    agree) obs_agree=$((obs_agree + 1)) ;;
    rust-stricter) obs_rust_stricter=$((obs_rust_stricter + 1)) ;;
    rust-laxer) obs_rust_laxer=$((obs_rust_laxer + 1)) ;;
    mismatch) obs_mismatch=$((obs_mismatch + 1)) ;;
    *) obs_not_compared=$((obs_not_compared + 1)) ;;
  esac
  case $verdict in
    unknown) div_unknown=$((div_unknown + 1)) ;;
    as-expected) div_as_expected=$((div_as_expected + 1)) ;;
    contradicted)
      div_contradicted=$((div_contradicted + 1))
      record_div 1
      ;;
    *)
      div_uncheckable=$((div_uncheckable + 1))
      # The judge's exit 3: no pinned executable for this platform. Not
      # run, not an infra failure.
      if [ "$judge_status" = 3 ]; then record_div 3; else record_div 2; fi
      ;;
  esac
  # An observed rust-laxer fails the run whatever the expectation: the
  # judge returned a value where the node fails, which needs a guard.
  [ "${observed:-}" != rust-laxer ] || record_div 1
  [ "$probe_timed_out" = 0 ] || div_stopped=1
  if [ "$run_direct" = 1 ] && [ "$direct_ok" = 1 ]; then
    direct "$label" "$tmp/$label.hex" 12
  fi
done 3< "$tmp/divergence-probes"

# ---- 4. agreement -----------------------------------------------------------
echo "== 4. agreement: the baseline and the broken programs on toy-cases.json, then the probes =="
runs=0
agreed=0
worst=0
stopped=0

# record <status>: keeps the most serious exit status (1 > 2 > 3 > 0).
record() {
  runs=$((runs + 1))
  case $1 in
    0) agreed=$((agreed + 1)) ;;
    1) worst=1 ;;
    2)
      [ "$worst" = 1 ] || worst=2
      stopped=1
      ;;
    *) [ "$worst" = 1 ] || [ "$worst" = 2 ] || worst=3 ;;
  esac
}

# compare <name> <program-hex> <cases-json>: one differential run, printed
# and recorded.
compare() {
  local out status
  echo "-- $1"
  if out=$("$judge" differential --raw --program "$2" --cases "$3" --uplc "$uplc"); then
    status=0
    # Exit 0 always means it ran; checked anyway so success cannot be faked.
    case $out in
      *'"ran":true'*) ;;
      *) status=2 ;;
    esac
  else
    status=$?
  fi
  printf '%s\n' "$out"
  report agreement "$1" <<< "$out"
  record "$status"
}

programs=0
for program in "$here"/programs/*.flat.hex; do
  [ -f "$program" ] || continue
  [ "$stopped" = 0 ] || break
  programs=$((programs + 1))
  compare "programs/$(basename "$program")" "$program" "$here/toy-cases.json"
done

for probe in "$here"/probes/*.uplc; do
  [ -f "$probe" ] || continue
  [ "$stopped" = 0 ] || break
  name=$(basename "$probe" .uplc)
  if out=$("$judge" import "$probe" --out "$tmp/$name.hex"); then
    compare "probes/$name.uplc" "$tmp/$name.hex" "$tmp/probe-cases.json"
  else
    status=$?
    echo "-- probes/$name.uplc: import failed"
    printf '%s\n' "$out"
    record "$status"
  fi
done

# ---- 4b. the wrapper --------------------------------------------------------
# The baseline inside the challenge's wrapper on wrapper-cases --seed 1 (the
# contexts bench uses for seed 1), one agreement run. wrapper-cases sits beside
# uplc-judge; paths resolve from this script (judge/differential/). No
# judge/wrapper/ (a maker deleted it): skipped, not a failure. Worst case: its
# 4 cases x 120 s.
wrapper=$here/../wrapper/wrapper.flat.hex
baseline=$here/../../baseline/program.flat.hex
if [ "$stopped" = 0 ]; then
  if [ ! -f "$wrapper" ]; then
    echo "-- wrapper: not run: no judge/wrapper/wrapper.flat.hex"
  elif ! "$(dirname "$judge")/wrapper-cases" --seed 1 > "$tmp/wc.json"; then
    echo "-- wrapper: wrapper-cases failed"
    cat "$tmp/wc.json"
    record 2
  else
    echo "-- wrapper: baseline/program.flat.hex in wrapper/wrapper.flat.hex on wrapper-cases --seed 1"
    if out=$("$judge" differential --raw --program "$baseline" --wrapper "$wrapper" --cases "$tmp/wc.json" --uplc "$uplc"); then
      status=0
      case $out in *'"ran":true'*) ;; *) status=2 ;; esac
    else
      status=$?
    fi
    printf '%s\n' "$out"
    report agreement wrapper <<< "$out"
    record "$status"
  fi
fi
# ---- end 4b -----------------------------------------------------------------

if [ "$programs" = 0 ] || [ "$runs" = 0 ]; then
  printed=1
  echo '{"ok": false, "detail": "nothing was compared: no programs/*.flat.hex"}'
  exit 3
fi

if [ "$worst" = 0 ] && [ "$agreed" = "$runs" ]; then
  :
else
  [ "$worst" != 0 ] || worst=2
fi
# The divergence probes' outcome joins in: 1 > 2 > 3 > 0.
case $div_worst in
  1) worst=1 ;;
  2) [ "$worst" = 1 ] || worst=2 ;;
  3) [ "$worst" != 0 ] || worst=3 ;;
esac
ok=false
[ "$worst" != 0 ] || ok=true
printed=1
printf '{"ok": %s, "runs": %d, "agreed": %d, "stopped_early": %s, "divergence": {"probes": %d, "unknown": %d, "as_expected": %d, "contradicted": %d, "uncheckable": %d, "observed": {"agree": %d, "rust-stricter": %d, "rust-laxer": %d, "mismatch": %d, "not-compared": %d}, "stopped_early": %s}, "exit": %d}\n' \
  "$ok" "$runs" "$agreed" "$([ "$stopped" = 1 ] && echo true || echo false)" \
  "$n_div" "$div_unknown" "$div_as_expected" "$div_contradicted" "$div_uncheckable" \
  "$obs_agree" "$obs_rust_stricter" "$obs_rust_laxer" "$obs_mismatch" "$obs_not_compared" \
  "$([ "$div_stopped" = 1 ] && echo true || echo false)" "$worst"
exit "$worst"
