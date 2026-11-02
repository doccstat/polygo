#!/usr/bin/env bash
# Default: build the exact Action checkout, never download an unpatched upstream binary.
set -euo pipefail
v="${POLYGO_VERSION:-source}"
dest="$(mktemp -d "${RUNNER_TEMP:?}/polygo.XXXXXX")"
if [ "$v" = source ]; then
  source_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
  (cd "$source_root" && cargo build --release --locked --bin polygo --target-dir "$dest/target")
  bin_dir="$dest/target/release"
else
  if [[ ! "$v" =~ ^v[0-9]+\.[0-9]+\.[0-9]+[A-Za-z0-9.+-]*$ ]] ||
     [[ ! "${POLYGO_SHA256:-}" =~ ^[a-fA-F0-9]{64}$ ]]; then
    echo 'A release download requires an exact version tag and its archive sha256; latest is not supported.' >&2
    exit 1
  fi
  os="$(uname -s | tr '[:upper:]' '[:lower:]')"; arch="$(uname -m)"
  case "$arch" in x86_64) ;; aarch64|arm64) arch=aarch64;; *) echo 'Unsupported architecture' >&2; exit 1;; esac
  case "$os" in linux|darwin) ;; *) echo 'Unsupported operating system' >&2; exit 1;; esac
  url="https://github.com/doccstat/polygo/releases/download/${v}/polygo-${v}-${arch}-${os}.tar.gz"
  curl --fail --silent --show-error --location "$url" --output "$dest/archive.tar.gz"
  printf '%s  %s\n' "$POLYGO_SHA256" "$dest/archive.tar.gz" | sha256sum --check --status
  tar -xzf "$dest/archive.tar.gz" -C "$dest" ./polygo
  bin_dir="$dest"
fi
test -x "$bin_dir/polygo"
printf '%s\n' "$bin_dir" >> "${GITHUB_PATH:?}"
