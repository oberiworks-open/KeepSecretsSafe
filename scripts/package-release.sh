#!/usr/bin/env bash
# Puts kss and kssui, built from the same source, into the one release archive,
# with the release notes and the uninstall script.
#
#   scripts/package-release.sh ARCH KSS-BINARY KSSUI-BINARY OUT-DIR
#
# Writes OUT-DIR/keepsecretssafe-ARCH-linux.tar.gz and its .sha256. Everything
# in the archive is under a keepsecretssafe/ directory.
set -euo pipefail

usage="usage: package-release.sh ARCH KSS-BINARY KSSUI-BINARY OUT-DIR"
arch="${1:?$usage}"
kss="${2:?$usage}"
kssui="${3:?$usage}"
out="${4:?$usage}"
root="$(cd "$(dirname "$0")/.." && pwd)"

stage="$(mktemp -d)"
trap 'rm -r "$stage"' EXIT
dir="$stage/keepsecretssafe"
mkdir -p "$dir" "$out"

install -m 755 "$kss" "$dir/kss"
install -m 755 "$kssui" "$dir/kssui"
install -m 755 "$root/scripts/install.sh" "$root/scripts/uninstall.sh" "$dir/"
install -m 644 "$root/LICENSE" "$root/README.md" "$root/RELEASE_NOTES.md" \
  "$root/kssui/packaging/kssui.desktop" "$dir/"
install -m 644 "$root/kssui/icons/128x128.png" "$dir/kssui.png"

archive="keepsecretssafe-${arch}-linux.tar.gz"
tar -czf "$out/$archive" -C "$stage" keepsecretssafe
(cd "$out" && sha256sum "$archive" > "$archive.sha256")
cat "$out/$archive.sha256"
