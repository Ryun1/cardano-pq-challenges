#!/usr/bin/env bash
# Start on a challenge, from a clone of your fork of this repository:
#
#   scripts/join.sh <slug> [short-name]
#
# 1. Checks for git, the GitHub CLI (signed in) and a git identity; warns if rustup is missing.
# 2. Fetches the pinned cb with scripts/get-cb.sh (sha256-checked), or uses $CB_BIN if set.
# 3. Writes .cb/env: `source .cb/env` puts that cb on PATH in a new shell.
# 4. Names the branch <login>-<short-name>: the login is `gh api user`'s, lower-cased
#    (CB_LOGIN overrides it); the short name defaults to try-<YYYYMMDD>. With no short name,
#    if the current branch already starts with <login>-, join.sh stays on it.
# 5. Switches to that branch. A new branch starts from upstream main, the base cb submit
#    compares against: the remote `upstream` if there is one (gh repo fork --clone adds it),
#    else `origin`.
# 6. Runs `cb work <slug>` only if work/<slug>/ does not exist yet. An existing work/<slug>/ is
#    kept, never wiped.
# 7. Prints the next steps. Later attempts go through `cb submit --id`, not through join.sh.
#
# Running it again is safe. Exit codes: 0 ok; 1 a check or step failed; 5 bad usage.
set -euo pipefail

die() { # message [code]
  printf 'join.sh: %s\n' "$1" >&2
  exit "${2:-1}"
}
say() { printf '%s\n' "$1"; }
warn() { printf 'join.sh: warning: %s\n' "$1" >&2; }

usage='usage: scripts/join.sh <slug> [short-name]'
if [ $# -lt 1 ] || [ $# -gt 2 ]; then die "$usage" 5; fi
slug=$1
short_given=false
if [ $# -ge 2 ]; then short_given=true; fi
short=${2:-try-$(date +%Y%m%d)}

ROOT=$(CDPATH='' cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
cd "$ROOT"

re_slug='^[a-z0-9][a-z0-9-]{0,62}$'
re_short='^[a-z0-9][a-z0-9-]*$'
re_id='^[a-z0-9][a-z0-9-]{2,62}$' # cb's id rule
if ! [[ $slug =~ $re_slug ]] || ! [ -d "challenges/$slug" ]; then die "no challenge '$slug' in challenges/" 5; fi
[[ $short =~ $re_short ]] || die "short name '$short': use a-z, 0-9 and -, not starting with -" 5

# 1. The tools.
command -v git >/dev/null 2>&1 || die "git is missing: install git first"
git rev-parse --is-inside-work-tree >/dev/null 2>&1 || die "$ROOT is not a git clone: run gh repo fork <repo> --clone first"
command -v gh >/dev/null 2>&1 || die "gh is missing: install the GitHub CLI (https://cli.github.com), then run gh auth login"
gh auth status --hostname github.com >/dev/null 2>&1 || die "gh is not signed in to github.com: run gh auth login"
if ! git config user.name >/dev/null 2>&1 || ! git config user.email >/dev/null 2>&1; then
  die "set your git identity: git config --global user.name 'Your Name' and git config --global user.email you@example.com"
fi
if ! command -v rustup >/dev/null 2>&1; then
  warn "rustup is missing; cb score needs Rust to build the judge: https://rustup.rs"
fi

# 4 (early, so a bad name stops before anything is fetched or switched).
if [ -n "${CB_LOGIN:-}" ]; then
  login=$CB_LOGIN
else
  login=$(gh api user --jq .login) || die "gh api user failed: is gh signed in? (gh auth status)"
fi
login=$(printf '%s' "$login" | tr '[:upper:]' '[:lower:]')
[[ $login =~ $re_short ]] || die "unexpected GitHub login '$login'"
current=$(git symbolic-ref --quiet --short HEAD 2>/dev/null || true)
stay=false
if ! $short_given && [ -n "$current" ] && [ "${current#"$login"-}" != "$current" ]; then
  stay=true
  id=$current
else
  id="$login-$short"
fi
[[ $id =~ $re_id ]] || die "branch name '$id' is too long or too short (3 to 63 characters): pick another short name" 5

# 2. cb.
if [ -n "${CB_BIN:-}" ]; then
  if ! [ -f "$CB_BIN" ] || ! [ -x "$CB_BIN" ]; then die "CB_BIN=$CB_BIN is not an executable file"; fi
  cb=$(CDPATH='' cd -- "$(dirname -- "$CB_BIN")" && pwd)/$(basename -- "$CB_BIN")
else
  cb=$(bash scripts/get-cb.sh) || die "could not get cb (see above)"
fi
say "cb: $cb"

# 3. .cb/env, in single quotes so any path survives `source` in bash or zsh.
cb_dir=$(dirname -- "$cb")
quoted=$(printf '%s' "$cb_dir" | sed "s/'/'\\\\''/g")
mkdir -p .cb
{
  printf '# Written by scripts/join.sh. "source .cb/env" puts cb on PATH.\n'
  printf "export PATH='%s':\"\$PATH\"\n" "$quoted"
} >.cb/env

# 5. The branch.
if $stay; then
  say "branch: staying on your branch $id (give a short name to start a new one)"
elif [ "$current" = "$id" ]; then
  say "branch: $id (already on it)"
elif git show-ref --verify --quiet "refs/heads/$id"; then
  git switch -q "$id" || die "could not switch to $id (commit or stash your changes to tracked files first)"
  say "branch: $id"
else
  remote=origin
  if git remote get-url upstream >/dev/null 2>&1; then remote=upstream; fi
  git fetch -q "$remote" "+refs/heads/main:refs/remotes/$remote/main" || die "could not fetch main from $remote"
  git switch -q --no-track -c "$id" "refs/remotes/$remote/main" ||
    die "could not create branch $id from $remote/main (commit or stash your changes to tracked files first)"
  say "branch: $id (new, from $remote/main)"
fi

# 6. work/<slug>/, only if there is none.
if [ -e "work/$slug" ]; then
  say "keeping your work/$slug/"
  if [ ! -f "work/$slug.from" ]; then
    warn "work/$slug.from is missing, and cb score and cb submit need it: write \`baseline\` (or the id your work started from) into work/$slug.from"
  fi
else
  "$cb" work "$slug" || die "cb work $slug failed (see above)"
fi

# 7. Next steps.
cat <<EOF

in a new shell, first: source .cb/env
next: edit work/$slug/, then cb score $slug
when it's good: cb submit $slug --summary "what you changed"
another attempt later: cb submit $slug --id $login-<new-name> …
EOF
