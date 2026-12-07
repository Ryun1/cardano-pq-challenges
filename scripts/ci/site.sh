#!/usr/bin/env bash
# Site's build job: the public status site in ./site, which the workflow then deploys with
# GitHub Pages. Trusted: it runs on a checkout of main and never builds or runs submission code.
#
# Env: SITE_URL (where site/ is served), REPO (owner/name), GH_TOKEN (read-only: pull requests).
# Working directory: anywhere in a checkout of main; it runs from the repository root.
#
#   1. cb feed --out site --base-url SITE_URL --at <now>: the feeds and the data the pages are
#      built from. Every text a submission wrote reaches the pages only through cb feed, which
#      sanitises it into challenges.json and diffs/; web/ then renders it and escapes it
#      (web/src/html.ts) in step 1b (the builder's docs/site.md for the data).
#   1b. node web/build.ts --data site --site-toml site.toml --base-url SITE_URL: the pages, built
#      by web/ over the files cb feed just wrote (challenges.json and diffs/). It replaces
#      cb's pages and keeps its feeds, and it reads nothing a stranger wrote except through
#      those files. It needs Node 24 (setup-node) and runs no npm. A missing node or a failed
#      build fails the script.
#   2. site/state.json: {"generated_at", "pulls": [{number, title, author, created_at, draft,
#      challenges}]}, the repository's open pull requests and the challenges whose files each
#      touches. Nothing else: no workflow runs, no URL and no repository name (the page builds
#      each link from the number and site.toml's repo). Titles, logins and file names are written
#      by strangers: they go from the API into JSON through jq only, and are never part of a
#      command line, a workflow command or a file name here. Titles and logins lose every
#      character cb's own is_invisible matches (crates/cb/src/patch.rs, cb 0.2.0): controls
#      (category Cc: C0, DEL and C1, CR and LF included), U+061C, U+180E, U+200B-U+200F,
#      U+202A-U+202E, U+2028, U+2029, U+2060-U+2069, U+FEFF and the tag characters
#      U+E0000-U+E007F; the rest is kept verbatim. A deleted account's pull request has no
#      author: null.
#
# The cost is one GraphQL query, paginated 100 pull requests a page (`gh api graphql
# --paginate`): Site runs after every Comment and Accept run, and refused pull requests stay
# open, so a REST call per pull request would let anyone who opens pull requests spend the
# token's hourly quota that judging needs. Each pull request brings its first 20 changed files:
# a submission adds exactly one, so 20 always name its challenge. A failed call (an HTTP or
# GraphQL error) fails the script, so the state is never silently partial.
set -euo pipefail
here=$(CDPATH='' cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=scripts/ci/lib.sh
. "$here/lib.sh"

need SITE_URL '^https?://[A-Za-z0-9._~:/-]{1,200}$'
need REPO "$RE_REPO"
[ -n "${GH_TOKEN:-}" ] || die "GH_TOKEN is not set"

root=$(CDPATH='' cd -- "$here/../.." && pwd)
cd "$root"

cb feed --out site --base-url "$SITE_URL" --at "$(date -u +%FT%TZ)"
[ -f site/index.html ] || die "cb feed wrote no site/index.html"

command -v node >/dev/null || die "node not found: Site needs Node 24 (setup-node)"
node web/build.ts --data site --site-toml site.toml --base-url "$SITE_URL" ||
  die "web/build.ts failed to build the pages"

tmp=$(mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/site.XXXXXX")
trap 'rm -rf "$tmp"' EXIT

# Every open pull request, all pages (the oldest waiting ones must not drop off the list). gh
# prints one response per page.
# shellcheck disable=SC2016 # $owner, $name and $endCursor are GraphQL variables
query='query($owner: String!, $name: String!, $endCursor: String) {
  repository(owner: $owner, name: $name) {
    pullRequests(states: [OPEN], first: 100, after: $endCursor) {
      nodes {
        number
        title
        author { login }
        createdAt
        isDraft
        files(first: 20) { nodes { path } }
      }
      pageInfo { hasNextPage endCursor }
    }
  }
}'
gh api graphql --paginate -f owner="${REPO%%/*}" -f name="${REPO#*/}" -f query="$query" \
  >"$tmp/pages.json"

# The pages to the list, in jq alone. A page without the expected shape, or a number that is not
# a positive integer, is an error. File paths stay JSON strings end to end (a path may hold a
# newline): only the second segment of a challenges/ path shaped like a slug is kept (\A and \z:
# in jq's regexes `$` also matches before a final newline). The stripping set must stay in step
# with cb's is_invisible (crates/cb/src/patch.rs): change both or neither.
jq -s '
  def visible: if type == "string"
    then gsub("[\\x{0}-\\x{1F}\\x{7F}-\\x{9F}\\x{61C}\\x{180E}\\x{200B}-\\x{200F}\\x{202A}-\\x{202E}\\x{2028}\\x{2029}\\x{2060}-\\x{2069}\\x{FEFF}\\x{E0000}-\\x{E007F}]"; "")
    else . end;
  def page: if (.data.repository.pullRequests.nodes | type) == "array"
    then .data.repository.pullRequests.nodes
    else error("a GraphQL page without data.repository.pullRequests.nodes") end;
  if length == 0 then error("no GraphQL response") else . end
  | [.[] | page[]
     | if (.number | type) == "number" and .number >= 1 and .number == (.number | floor)
       then . else error("a pull request number that is not one") end
     | {number,
        title: (.title | visible),
        author: (if (.author | type) == "object" then .author.login | visible else null end),
        created_at: .createdAt,
        draft: (.isDraft == true),
        challenges: ([.files.nodes[]? | .path | strings | select(startswith("challenges/"))
                      | split("/")[1] | select(test("\\A[a-z0-9][a-z0-9-]*\\z"))] | unique)}]
' "$tmp/pages.json" >"$tmp/pulls.json" || die "the open pull requests' GraphQL response is malformed"

jq -n --arg at "$(date -u +%FT%TZ)" --slurpfile pulls "$tmp/pulls.json" \
  '{generated_at: $at, pulls: $pulls[0]}' >site/state.json
jq -c '{generated_at, pulls: (.pulls | length)}' site/state.json
