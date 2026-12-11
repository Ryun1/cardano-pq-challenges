#!/bin/bash
# Spike only: the mldsa44-verify v2 judge end to end on a runner, without cb.
set -u
C=$PWD/challenges/mldsa44-verify
T=/tmp/pqv
mk() { mkdir -p "$(dirname "$1")"; cp -R "$C" "$1"; cp -R "$1/baseline" "$1/candidate"; mkdir -p "$1/.bin"; for o in gcc clang asan ct gcc-16 gcc-32 gcc-48; do : > "$1/.bin/$o"; done; }
step() { local n=$1; shift; local t0=$SECONDS; "$@"; local st=$?; echo "## $n: exit $st, $((SECONDS-t0))s"; return $st; }
echo "## host"; uname -m; lscpu | grep -E 'Model name|^CPU\(s\)|Thread|Flags' | cut -c1-400
mk "$T/ws"; cd "$T/ws"
step setup ./setup.sh
step setup-cached ./setup.sh
step build ./build.sh
chmod -R a+rX "$T"
for s in 1 2; do step "verify seed $s" env CB_SEED=$s ./verifier/run; done
for s in 1000 1001 1002; do step "bench seed $s" env CB_SEED=$s CB_PERF_BLOCKS=12 CB_PERF_MAX_DISPERSION=0.02 ./bench/run; done
J="sudo -u nobody env -i PATH=/usr/local/bin:/usr/bin:/bin HOME=/tmp"
step "verify as nobody" $J CB_SEED=3 bash -c ./verifier/run
step "bench as nobody" $J CB_SEED=1003 CB_PERF_BLOCKS=12 CB_PERF_MAX_DISPERSION=0.02 bash -c ./bench/run
for p in "$C"/preflight/broken/*.patch "$C"/preflight/policy/*.patch; do
  kind=$(basename "$(dirname "$p")"); n=$(basename "$p" .patch); d="$T/p-$kind-$n"
  cp -R "$T/ws" "$d"; cd "$d"; mv candidate "$T/old-$kind-$n"; cp -R baseline candidate; for o in gcc clang asan ct gcc-16 gcc-32 gcc-48; do : > .bin/$o; done
  if ! (cd candidate && git apply -p1 "$p"); then echo "## $kind/$n: PATCH DOES NOT APPLY"; continue; fi
  out=$(./build.sh 2>&1); st=$?
  if [ $st -ne 0 ]; then echo "## $kind/$n: refused at build: $(echo "$out" | tail -1 | cut -c1-300)"; continue; fi
  chmod -R a+rX "$d"
  out=$(CB_SEED=5 ./verifier/run 2>/dev/null); st=$?
  echo "## $kind/$n: built; verify exit $st: $(echo "$out" | cut -c1-300)"
done
