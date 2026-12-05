#!/usr/bin/env bash
# Builds the frozen judge (judge/) once per source hash into a shared cache
# and copies its binaries to judge/bin/, then installs the Aiken compiler
# aiken.pin names as judge/bin/aiken (for verifier/source-check). Nothing is
# built inside the challenge.
#
# stdout: exactly one JSON object,
#   {"ok": true, "judge": "<key>", "cached": true|false, "aiken": "<version>", "secs": <n>}
# or {"ok": false, "detail": "..."} with a non-zero exit. Everything else
# (rustup, cargo) goes to stderr.
#
# Runs on macOS bash 3.2 / BSD tools and on ubuntu bash 5 / GNU tools.
set -uo pipefail

exec 3>&1 1>&2 # fd 3 is the only way to stdout
start=$(date +%s)
BINS="uplc-judge verify bench wrapper-cases cases"
tmp=""

json_str() { # a shell string as a JSON string literal
    printf '"%s"' "$(printf '%s' "$1" | tr '\n\r\t' '   ' | sed -e 's/\\/\\\\/g' -e 's/"/\\"/g')"
}
fail() {
    printf '{"ok": false, "detail": %s}\n' "$(json_str "setup.sh: $1")" >&3
    exit 1
}
lock=""
atmp=""
cleanup() {
    if [ -n "$tmp" ]; then rm -rf "$tmp"; fi
    if [ -n "$atmp" ]; then rm -rf "$atmp"; fi
    if [ -n "$lock" ]; then rmdir "$lock" 2>/dev/null; fi
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

has_bins() { # $1/bin holds every binary
    for b in $BINS; do [ -f "$1/bin/$b" ] && [ -x "$1/bin/$b" ] || return 1; done
}

here=$(cd "$(dirname "$0")" && pwd) || fail "cannot find the script's directory"
cd "$here/judge" || fail "no judge/ directory next to setup.sh"

# A calling `cargo test` (or a developer's shell) must not change the build:
# not the compiler, a wrapper around it, its flags or the release profile
# (which sets panic = "unwind" and overflow checks the judge relies on).
unset RUSTUP_TOOLCHAIN CARGO_TARGET_DIR CARGO_BUILD_TARGET RUSTFLAGS \
    CARGO_ENCODED_RUSTFLAGS CARGO_BUILD_RUSTFLAGS CARGO_BUILD_TARGET_DIR \
    RUSTC RUSTC_WRAPPER RUSTC_WORKSPACE_WRAPPER CARGO_BUILD_RUSTC \
    CARGO_BUILD_RUSTC_WRAPPER CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER
# Nor may it point git (the source hash below) at another repository: a
# calling git hook or `git -C` exports these.
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_COMMON_DIR GIT_PREFIX
for var in $(compgen -v CARGO_PROFILE_); do unset "$var"; done

# Toolchain: rustup installs what rust-toolchain.toml names. Either way (with
# rustup or without it), the rustc and cargo that run here must be exactly
# that version: the cached binaries are taken as built by it.
channel=$(sed -n 's/^channel *= *"\([^"]*\)".*/\1/p' rust-toolchain.toml)
[ -n "$channel" ] || fail "no channel in judge/rust-toolchain.toml"
if command -v rustup >/dev/null 2>&1; then
    rustup toolchain install || fail "rustup toolchain install failed (see stderr)"
fi
for tool in rustc cargo; do
    got=$("$tool" --version 2>/dev/null) ||
        fail "$tool is not on PATH: install rustup, or Rust $channel"
    case "$got" in
    "$tool $channel "*) ;;
    *) fail "$tool here is '$got', not $channel (judge/rust-toolchain.toml)" ;;
    esac
done

# Key: every judge source file (relative path + content), never target/ or
# bin/, in a fixed order, then the OS and machine (`uname -s`, `uname -m`);
# independent of location, file modes and listing order. In a git checkout
# that tracks judge/, only the files git lists count, so an untracked or
# ignored file (.DS_Store, an editor's swap file, a .pyc) never changes the
# key: `git add` a new judge file before running setup.sh by hand. Anywhere
# else (a copy, a scoring workspace), every file counts. Both list the same
# files of a clean checkout the same way, so they share a cache entry.
if [ "$(git rev-parse --is-inside-work-tree 2>/dev/null)" = true ] &&
    git ls-files --error-unmatch Cargo.toml Cargo.lock >/dev/null 2>&1; then
    sources() {
        git ls-files -z -- . | tr '\0' '\n' | while IFS= read -r f; do
            case "$f" in target/* | bin/*) continue ;; esac
            if [ -f "$f" ]; then printf './%s\n' "$f"; fi
        done
    }
else
    sources() {
        find . \( -path ./target -o -path ./bin \) -prune -o -type f -print
    }
fi
key=$({
    sources | LC_ALL=C sort | tr '\n' '\0' | xargs -0 shasum -a 256 &&
        printf '%s %s\n' "$(uname -s)" "$(uname -m)"
} | shasum -a 256 | cut -c1-16) || fail "cannot hash judge/ sources"
case "$key" in
[0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f]) ;;
*) fail "bad judge key '$key'" ;;
esac

if [ -n "${CB_UPLC_CACHE:-}" ]; then
    cache=$CB_UPLC_CACHE
elif [ -n "${XDG_CACHE_HOME:-}" ]; then
    cache=$XDG_CACHE_HOME/cb-uplc-judge
elif [ -n "${HOME:-}" ]; then
    cache=$HOME/.cache/cb-uplc-judge
else
    fail "no cache directory: set CB_UPLC_CACHE, XDG_CACHE_HOME or HOME"
fi
mkdir -p "$cache" || fail "cannot create cache directory $cache"
final=$cache/$key

# Cache protocol. Runs may race on one key (preflight runs workspaces
# concurrently), so:
# - <key>/ is published only by an atomic rename(2) of a complete directory,
#   and a complete <key>/ is never deleted, moved or replaced by any run;
#   a run that finds one (before or after building) installs from it.
# - rename(2) refuses to replace a non-empty directory, so the first run to
#   publish wins and later ones use its entry.
# - A non-empty <key>/ without the binaries can only come from outside
#   interference (never from this script). One run at a time, holding the
#   <key>.repair lock, moves it aside and publishes over it; a run that
#   cannot take the lock installs from its own build instead.
rename() { perl -e 'rename($ARGV[0], $ARGV[1]) or exit 1' "$1" "$2" 2>/dev/null; }

cached=true
src=$final
if ! has_bins "$final"; then
    cached=false
    tmp=$cache/$key.tmp.$$.$RANDOM
    mkdir "$tmp" && mkdir "$tmp/bin" || fail "cannot create $tmp"
    cargo fetch --locked || fail "cargo fetch --locked failed (see stderr)"
fi
if [ "$cached" = false ] && has_bins "$final"; then
    echo "setup.sh: $key was published by another run while fetching; using it"
    cached=true
fi
if [ "$cached" = false ]; then
    cargo build --locked --offline --release --target-dir "$tmp/target" ||
        fail "cargo build --locked --offline --release failed (see stderr)"
    for b in $BINS; do
        cp "$tmp/target/release/$b" "$tmp/bin/$b" && chmod 755 "$tmp/bin/$b" ||
            fail "cannot copy $b into the cache"
    done
    rm -rf "$tmp/target" # only the binaries are kept
    if rename "$tmp" "$final"; then
        echo "setup.sh: published $key"
        tmp=""
    elif has_bins "$final"; then
        echo "setup.sh: $key was published by another run; using it"
    elif mkdir "$final.repair" 2>/dev/null; then
        lock=$final.repair
        # Under the lock an incomplete <key>/ stays incomplete (no plain
        # rename can replace a non-empty directory), so what is moved aside
        # here is never a published entry.
        trash=$cache/$key.trash.$$.$RANDOM
        if ! has_bins "$final" && rename "$final" "$trash"; then
            if rename "$tmp" "$final"; then
                echo "setup.sh: replaced an incomplete $key"
                tmp=""
            fi
            rm -rf "$trash"
        fi
        rmdir "$lock"
        lock=""
    fi
    if [ -n "$tmp" ] && ! has_bins "$final"; then
        echo "setup.sh: $key is incomplete and being repaired elsewhere; using this run's build"
        src=$tmp
    fi
fi

mkdir -p bin && chmod 755 bin || fail "cannot create judge/bin"
for b in $BINS; do
    cp "$src/bin/$b" "bin/$b.tmp.$$" && chmod 755 "bin/$b.tmp.$$" &&
        mv -f "bin/$b.tmp.$$" "bin/$b" || fail "cannot install $b into judge/bin"
done

# The Aiken compiler (../aiken.pin). Where aiken.pin has a release asset for
# this OS and machine: downloaded once from github.com/aiken-lang/aiken,
# checked against its sha256 and cached in $cache/aiken-<sha256 prefix>/
# (published by an atomic rename, like the judge). Elsewhere: the `aiken` on
# PATH. Either way, `aiken --version` must print exactly aiken.pin's `full`.
pin() { sed -n "s/^$1=//p" ../aiken.pin; }
aiken_version=$(pin version)
aiken_full=$(pin full)
[ -n "$aiken_version" ] && [ -n "$aiken_full" ] || fail "no version or full in aiken.pin"
case "$(uname -s) $(uname -m)" in
"Linux x86_64") target=x86_64-unknown-linux-musl ;;
"Darwin arm64") target=aarch64-apple-darwin ;;
"Darwin x86_64") target=x86_64-apple-darwin ;;
*) target="" ;;
esac
sum=""
if [ -n "$target" ]; then sum=$(pin "$target"); fi
if [ -n "$sum" ]; then
    case "$sum" in
    *[!0-9a-f]*) fail "bad sha256 for $target in aiken.pin" ;;
    esac
    [ "${#sum}" -eq 64 ] || fail "bad sha256 for $target in aiken.pin"
    adir=$cache/aiken-$(printf '%s' "$sum" | cut -c1-16)
    if ! [ -x "$adir/aiken" ]; then
        atmp=$cache/aiken.tmp.$$.$RANDOM
        mkdir "$atmp" || fail "cannot create $atmp"
        url=https://github.com/aiken-lang/aiken/releases/download/$aiken_version/aiken-$target.tar.gz
        curl -fsSL --retry 3 -o "$atmp/aiken.tar.gz" "$url" || fail "cannot download $url"
        got=$(shasum -a 256 "$atmp/aiken.tar.gz" | cut -d' ' -f1)
        [ "$got" = "$sum" ] ||
            fail "aiken-$target.tar.gz has sha256 $got, not $sum (aiken.pin)"
        tar -xzf "$atmp/aiken.tar.gz" -C "$atmp" || fail "cannot unpack aiken-$target.tar.gz"
        mkdir "$atmp/out" && mv "$atmp/aiken-$target/aiken" "$atmp/out/aiken" &&
            chmod 755 "$atmp/out/aiken" || fail "aiken-$target.tar.gz has no aiken-$target/aiken"
        if rename "$atmp/out" "$adir"; then
            echo "setup.sh: published aiken $aiken_version in $adir"
            abin=$adir/aiken
        elif [ -x "$adir/aiken" ]; then
            abin=$adir/aiken # published by another run meanwhile
        else
            # An incomplete $adir (outside interference): install from this
            # run's checked download, and leave the entry to be repaired by
            # hand (setup.sh says so on stderr).
            echo "setup.sh: $adir is incomplete; using this run's download (delete $adir to repair the cache)"
            abin=$atmp/out/aiken
        fi
    else
        abin=$adir/aiken
    fi
else
    abin=$(command -v aiken) ||
        fail "aiken.pin has no Aiken release for $(uname -s) $(uname -m) and no aiken is on PATH: install $aiken_full"
fi
cp "$abin" "bin/aiken.tmp.$$" && chmod 755 "bin/aiken.tmp.$$" ||
    fail "cannot copy $abin into judge/bin"
# The copy is what verifier/source-check runs, in an empty environment: check
# that one, there (a version manager's shim on PATH passes a check of
# itself but does not run as a copy).
got=$(env -i PATH=/usr/bin:/bin "bin/aiken.tmp.$$" --version 2>/dev/null) ||
    fail "$abin, copied to judge/bin, does not run in an empty environment (a shim? install the real aiken $aiken_version binary)"
[ "$got" = "$aiken_full" ] || fail "$abin is '$got', not '$aiken_full' (aiken.pin)"
mv -f "bin/aiken.tmp.$$" bin/aiken || fail "cannot install aiken into judge/bin"
if [ -n "$atmp" ]; then
    rm -rf "$atmp"
    atmp=""
fi

secs=$(($(date +%s) - start))
printf '{"ok": true, "judge": "%s", "cached": %s, "aiken": "%s", "secs": %s}\n' \
    "$key" "$cached" "$aiken_version" "$secs" >&3
