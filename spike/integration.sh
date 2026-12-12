#!/bin/bash
# Spike only: the mldsa44-verify v2 judge end to end on a runner, without cb.
set -u
PWD0=$PWD; C=$PWD/challenges/mldsa44-verify
T=/tmp/pqv
OUTS=$(grep '^outputs' "$C/challenge.toml" | grep -o '\.bin/[a-z0-9-]*')
touchouts() { mkdir -p "$1/.bin"; for o in $OUTS; do : > "$1/$o"; done; }
step() { local n=$1; shift; local t0=$SECONDS; "$@"; local st=$?; echo "## $n: exit $st, $((SECONDS-t0))s"; return $st; }
echo "## host"; uname -m; lscpu | grep -E 'Model name|^CPU\(s\)|Thread' | cut -c1-200
echo "## wait4 rusage vs the child's CLOCK_PROCESS_CPUTIME_ID (30M iterations; then an empty child)"
gcc -O2 -o /tmp/rusage "$PWD0/spike/rusage.c" && /tmp/rusage 30000000 10 && /tmp/rusage 0 10
mkdir -p "$T"; cp -R "$C" "$T/ws"; cp -R "$T/ws/baseline" "$T/ws/candidate"; touchouts "$T/ws"; cd "$T/ws"
echo "## disk before apt: $(df -BM --output=used / | tail -1)"
case "$(uname -m)" in x86_64) NEW="gcc-13-aarch64-linux-gnu libc6-dev-arm64-cross qemu-user-static";; *) NEW="binutils-x86-64-linux-gnu";; esac
step "apt update" bash -c "sudo apt-get update -qq >/dev/null 2>&1"
step "apt base packages" bash -c "sudo apt-get install -y -qq --no-install-recommends gcc-13 clang-18 valgrind libsodium-dev binutils >/dev/null 2>&1"
echo "## disk after base: $(df -BM --output=used / | tail -1)"
step "apt the new cross packages ($NEW)" bash -c "sudo apt-get install -y -qq --no-install-recommends $NEW >/dev/null 2>&1"
echo "## disk after cross: $(df -BM --output=used / | tail -1)"
step setup ./setup.sh 2> "$T/setup.err"; tail -25 "$T/setup.err"
step setup-cached ./setup.sh 2>/dev/null
step build ./build.sh 2> "$T/build.err"; built=$?; tail -40 "$T/build.err"
chmod -R a+rX "$T"
echo "## candidate vs reference runners (the A/A pair)"; for r in gcc gcc-16 gcc-portable; do cmp -s .bin/$r judge/bin/ref/$r && echo "$r identical" || echo "$r differ: $(cmp .bin/$r judge/bin/ref/$r | head -1); text $(objdump -d .bin/$r | md5sum | cut -c1-8) vs $(objdump -d judge/bin/ref/$r | md5sum | cut -c1-8); tree start $(nm .bin/$r | grep pqv_tree_text_begin) vs $(nm judge/bin/ref/$r | grep pqv_tree_text_begin)"; done
if [ "$(uname -m)" = x86_64 ] && [ -x judge/bin/emubox ]; then
  echo "## strace of the emulated run (verify cases + differential, check-plain)"
  command -v strace >/dev/null || sudo apt-get install -y -qq --no-install-recommends strace >/dev/null 2>&1
  for w in verify differential; do
    judge/bin/cases --raw $w 1 > "$T/in-$w"
    t0=$SECONDS; strace -f -qq -o "$T/st-$w" judge/bin/emubox /usr/bin/qemu-aarch64-static .bin/gcc-aarch64 native check-plain < "$T/in-$w" > "$T/out-$w" 2> "$T/err-$w"
    echo "$w: exit $?, $((SECONDS-t0))s, $(grep -c '^[01]$' "$T/out-$w") answers; stderr: $(head -c 300 "$T/err-$w")"
    sed -E 's/^[0-9]+ +//' "$T/st-$w" | grep -oE '^[a-z_0-9]+\(' | sort | uniq -c | sort -rn | tr '\n' ' '; echo
    grep -hE '(openat|open|clone|clone3|ioctl|prctl|prlimit64|kill|tgkill|execve|write|madvise|mremap|sched_|getrandom|readlink[a-z]*)\(' "$T/st-$w" | sed -E 's/^[0-9]+ +//; s/0x[0-9a-f]{6,}/ADDR/g; s/[0-9]{4,}/N/g' | cut -c1-160 | sort | uniq -c | sort -rn | head -40
  done
  for i in 1 2 3; do
    t0=$SECONDS; judge/bin/emubox /usr/bin/qemu-aarch64-static .bin/gcc-aarch64 native check-plain < "$T/in-differential" > /dev/null; st=$?; echo "emulated differential to /dev/null: exit $st, $((SECONDS-t0))s"
    t0=$SECONDS; judge/bin/emubox /usr/bin/qemu-aarch64-static .bin/gcc-aarch64 native check-plain < "$T/in-differential" | wc -l; echo "emulated differential to a pipe: exit ${PIPESTATUS[0]}, $((SECONDS-t0))s"
  done
  sudo dmesg | grep -iE "seccomp|type=1326" | tail -5
  echo "## strace of a guest crash under the launcher"
  aarch64-linux-gnu-gcc-13 -static -O2 -o /tmp/guest "$C/judge/c/emubox_test.c" -lpthread && gcc-13 -O2 -o /tmp/emubox "$C/judge/c/emubox.c" &&
  strace -f -qq -o /tmp/st-crash /tmp/emubox /usr/bin/qemu-aarch64-static /tmp/guest crash; echo "crash under strace: exit $?"
  tail -25 /tmp/st-crash | cut -c1-200
  /tmp/emubox /usr/bin/qemu-aarch64-static /tmp/guest crash; echo "crash: exit $?"
  sudo dmesg | grep -iE "type=1326|seccomp" | tail -3
fi
for s in 1 2; do step "verify seed $s" env CB_SEED=$s ./verifier/run; done
for s in 1000 1001 1002 1003 1004; do step "bench seed $s" env CB_SEED=$s CB_PERF_BLOCKS=12 CB_PERF_MAX_DISPERSION=0.02 ./bench/run; done
J="sudo -u nobody env -i PATH=/usr/local/bin:/usr/bin:/bin HOME=/tmp"
step "verify as nobody" $J CB_SEED=3 bash -c ./verifier/run
step "bench as nobody" $J CB_SEED=1005 CB_PERF_BLOCKS=12 CB_PERF_MAX_DISPERSION=0.02 bash -c ./bench/run
echo "## judge tests on Linux"
(cd "$C/judge" && cargo test --locked --release --no-fail-fast -- --nocapture 2>&1 | grep -E -A12 '^error|test result|FAILED|failed|panicked|skipped|^test .* (FAILED|ignored)' | head -150)
[ "$built" = 0 ] || { echo "## build failed: no runs, no preflight"; exit 0; }
for p in "$C"/preflight/broken/*.patch "$C"/preflight/policy/*.patch; do
  kind=$(basename "$(dirname "$p")"); n=$(basename "$p" .patch); d="$T/p-$kind-$n"
  cp -R "$T/ws" "$d"; cd "$d"; mv candidate "$T/old-$kind-$n"; cp -R baseline candidate; touchouts "$d"
  if ! (cd candidate && git apply -p1 "$p"); then echo "## $kind/$n: PATCH DOES NOT APPLY"; continue; fi
  out=$(./build.sh 2>/dev/null); st=$?
  if [ $st -ne 0 ]; then echo "## $kind/$n: refused at build (exit $st): $(echo "$out" | tail -1 | cut -c1-300)"; continue; fi
  chmod -R a+rX "$d"
  out=$(CB_SEED=5 ./verifier/run 2>/dev/null); st=$?
  echo "## $kind/$n: built; verify exit $st: $(echo "$out" | cut -c1-300)"
done
echo "## exploits (overlays on the baseline's src/)"
for e in "$PWD0"/spike/exploits/*/; do
  n=$(basename "$e"); d="$T/e-$n"
  cp -R "$T/ws" "$d"; cd "$d"; mv candidate "$T/old-e-$n"; cp -R baseline candidate; touchouts "$d"
  cp -R "$e". candidate/src/
  out=$(./build.sh 2>/dev/null); st=$?
  if [ $st -ne 0 ]; then echo "## exploit/$n: refused at build (exit $st): $(echo "$out" | tail -1 | cut -c1-400)"; continue; fi
  chmod -R a+rX "$d"
  out=$(CB_SEED=5 ./verifier/run 2>/dev/null); st=$?
  echo "## exploit/$n: built; verify exit $st: $(echo "$out" | cut -c1-400)"
  case $n in *cache*) out=$(CB_SEED=1000 CB_PERF_BLOCKS=12 ./bench/run 2>/dev/null); echo "## exploit/$n bench: $(echo "$out" | grep -oE '"(speedup|ok|regressed|unstable|detail)": [^,]*' | tr '\n' ' ')";; esac
done
