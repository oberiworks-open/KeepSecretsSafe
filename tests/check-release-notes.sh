#!/usr/bin/env bash
# Tests scripts/check-release-notes.sh in throwaway git repositories.
set -euo pipefail

script="$(cd "$(dirname "$0")/.." && pwd)/scripts/check-release-notes.sh"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

failures=0
pass() { printf 'ok   %s\n' "$1"; }
bad() {
  printf 'FAIL %s\n' "$1"
  failures=$((failures + 1))
}

# git with an identity and no signing, whatever the machine is set to.
g() { git -c user.name=test -c user.email=test@example.com -c commit.gpgsign=false -c tag.gpgsign=false "$@"; }

# A repo whose tag v0.1.0 holds notes for 0.1.0.
fresh() {
  local dir="$work/$1"
  mkdir "$dir"
  (cd "$dir" && g init -q . && printf '# T\n\n## v0.1.0\n\n- first\n' > RELEASE_NOTES.md &&
    g add RELEASE_NOTES.md && g commit -q -m 'feat: first' && g tag -a v0.1.0 -m v0.1.0)
  printf '%s' "$dir"
}

# expect NAME DIR EXIT-CODE OUTPUT-SUBSTRING: runs the script in DIR.
expect() {
  local name="$1" dir="$2" want="$3" text="$4" out code=0
  out="$(cd "$dir" && "$script" 2>&1)" || code=$?
  if [ "$code" -eq "$want" ] && [[ "$out" == *"$text"* ]]; then
    pass "$name"
  else
    bad "$name (exit $code, wanted $want; output: $out)"
  fi
}

d="$(fresh missing)"
(cd "$d" && g rm -q RELEASE_NOTES.md)
expect "a missing file stops the release" "$d" 1 "is missing"

d="$(fresh noheading)"
printf '# T\n\njust words\n' > "$d/RELEASE_NOTES.md"
expect "a file with no version heading stops the release" "$d" 1 "no '## vX.Y.Z' heading"

d="$(fresh nothing)"
printf '# T\n\n## v0.1.1\n\n_No user-facing changes since v0.1.0._\n' > "$d/RELEASE_NOTES.md"
expect "notes that say nothing changed stop the release" "$d" 1 "nothing to release"

d="$(fresh same)"
expect "notes identical to the last release stop the release" "$d" 1 "same as it was at v0.1.0"

d="$(fresh tagged)"
printf '# T\n\n## v0.1.0\n\n- reworded\n' > "$d/RELEASE_NOTES.md"
expect "a version that is already a tag stops the release" "$d" 1 "v0.1.0 is already released"

d="$(fresh older)"
(cd "$d" && g tag -a v0.3.0 -m v0.3.0)
printf '# T\n\n## v0.2.0\n\n- a feature\n' > "$d/RELEASE_NOTES.md"
expect "a version older than the latest tag stops the release" "$d" 1 "older than the latest release, v0.3.0"

d="$(fresh newer)"
printf '# T\n\n## v0.2.0\n\n### Features\n\n- a feature\n' > "$d/RELEASE_NOTES.md"
expect "a new version is released and printed" "$d" 0 "0.2.0"

d="$(fresh numeric)"
(cd "$d" && g tag -a v0.9.0 -m v0.9.0)
printf '# T\n\n## v0.10.0\n\n- a feature\n' > "$d/RELEASE_NOTES.md"
expect "0.10.0 counts as newer than 0.9.0" "$d" 0 "0.10.0"

d="$work/firstrelease"
mkdir "$d"
(cd "$d" && g init -q . && printf '# T\n\n## v0.1.0\n\n- first\n' > RELEASE_NOTES.md)
expect "the first release, with no tags yet, is released" "$d" 0 "0.1.0"

d="$work/explicit-file"
mkdir "$d"
(cd "$d" && g init -q . && printf '# T\n\n## v1.0.0\n\n- first\n' > NOTES.md)
out="$(cd "$d" && "$script" NOTES.md 2>&1)" || true
if [ "$out" = "1.0.0" ]; then pass "a notes file can be named"; else bad "a notes file can be named ($out)"; fi

if [ "$failures" -ne 0 ]; then
  printf '%d failed\n' "$failures"
  exit 1
fi
printf 'all passed\n'
