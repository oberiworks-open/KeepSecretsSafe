#!/usr/bin/env bash
# Installs what building kssui needs on an Ubuntu runner: Tauri's system
# libraries, the wasm32 target, and Trunk. Trunk is a pinned release whose
# checksum is checked here, so a changed download fails the build instead of
# running. (Trunk itself fetches Tailwind, wasm-bindgen and wasm-opt, at the
# versions Trunk.toml and Cargo.lock name.)
set -euo pipefail

TRUNK_VERSION=0.21.14

case "$(uname -m)" in
  x86_64)
    arch=x86_64
    sha=a67f4054b249fe9acc5fabc25de1aebf19783aca3ad6ff64bf34d7da44d0ea20
    ;;
  aarch64)
    arch=aarch64
    sha=e8e2a2bb423ce6702ab9f4f02f8c9ae99d790f0301f7634e986b2dd8706019cc
    ;;
  *)
    echo "install-kssui-build-deps: unsupported machine $(uname -m)" >&2
    exit 1
    ;;
esac

sudo apt-get update
sudo apt-get install -y --no-install-recommends \
  build-essential curl pkg-config \
  libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev \
  libayatana-appindicator3-dev librsvg2-dev

rustup target add wasm32-unknown-unknown

tmp="$(mktemp -d)"
curl -fsSL \
  "https://github.com/trunk-rs/trunk/releases/download/v${TRUNK_VERSION}/trunk-${arch}-unknown-linux-musl.tar.gz" \
  -o "$tmp/trunk.tar.gz"
if ! echo "$sha  $tmp/trunk.tar.gz" | sha256sum --check --status; then
  echo "install-kssui-build-deps: the trunk download does not match its pinned checksum" >&2
  exit 1
fi
sudo tar -xzf "$tmp/trunk.tar.gz" -C /usr/local/bin trunk
trunk --version
