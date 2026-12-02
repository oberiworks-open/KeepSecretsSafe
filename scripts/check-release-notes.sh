#!/usr/bin/env bash
# Decides whether RELEASE_NOTES.md is a release to build.
#
# Prints the version (from the file's first `## vX.Y.Z` heading) and exits 0 when
# this is a new release. Otherwise prints why on stderr and exits 1, so the
# release workflow stops and raises an issue instead of building. Run it in a
# checkout that has the tags (`fetch-tags: true`): without them every version
# looks new.
#
#   scripts/check-release-notes.sh [notes-file]      (default RELEASE_NOTES.md)
set -euo pipefail

file="${1:-RELEASE_NOTES.md}"

fail() {
  printf 'error: %s\n' "$1" >&2
  exit 1
}

[ -f "$file" ] || fail "$file is missing: run the Release notes workflow, commit its output, and try again"

# awk takes the first match and exits, so there is no pipe to break.
version="$(awk '/^## v[0-9]+\.[0-9]+\.[0-9]+[ \t]*$/ { sub(/^## v/, ""); sub(/[ \t]+$/, ""); print; exit }' "$file")"
[ -n "$version" ] || fail "$file has no '## vX.Y.Z' heading, so there is no version to release"

if grep -q 'No user-facing changes' "$file"; then
  fail "$file says there are no user-facing changes since the last release, so there is nothing to release"
fi

latest="$(git tag --list 'v[0-9]*.[0-9]*.[0-9]*' --sort=-v:refname | awk 'NR == 1 { print; exit }')"

# Unchanged since the last release is the clearest thing to say, so it goes
# before "already released" (identical notes also carry an already-used version).
if [ -n "$latest" ] && git cat-file -e "$latest:$file" 2> /dev/null && git diff --quiet "$latest" -- "$file"; then
  fail "$file is the same as it was at $latest: nothing new to release"
fi

if git rev-parse -q --verify "refs/tags/v$version" > /dev/null; then
  fail "v$version is already released: change $file to a new version"
fi

if [ -n "$latest" ]; then
  newest="$(printf '%s\n%s\n' "${latest#v}" "$version" | sort -V | tail -n 1)"
  if [ "$newest" != "$version" ]; then
    fail "v$version is older than the latest release, $latest"
  fi
fi

printf '%s\n' "$version"
