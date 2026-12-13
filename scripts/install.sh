#!/usr/bin/env bash
# Install prebuilt cdiff binaries without Rust.
#
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/CamTosh/cdiff/main/scripts/install.sh | sh
#   ./scripts/install.sh --bin cdiff-mcp
#   VERSION=v0.2.0 ./scripts/install.sh
#
# Environment:
#   CDIFF_INSTALL_DIR  destination directory (default: ~/.local/bin)
#   VERSION            release tag to install (default: latest)
#   CDIFF_REPO         owner/repo override (default: CamTosh/cdiff)

set -euo pipefail

REPO="${CDIFF_REPO:-CamTosh/cdiff}"
INSTALL_DIR="${CDIFF_INSTALL_DIR:-$HOME/.local/bin}"
VERSION="${VERSION:-latest}"
BIN="cdiff"

usage() {
  cat <<'EOF'
Install prebuilt cdiff binaries from GitHub releases.

Options:
  --bin <name>       cdiff (default), cdiff-mcp, cdiff-api, or all
  --dir <path>       install directory (default ~/.local/bin)
  --version <tag>    release tag (default: latest)
  -h, --help         show this help

No Rust toolchain is required. Falls back with instructions if no prebuilt
asset exists for this platform.
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --bin) BIN="${2:?--bin needs a value}"; shift 2 ;;
    --dir) INSTALL_DIR="${2:?--dir needs a value}"; shift 2 ;;
    --version) VERSION="${2:?--version needs a value}"; shift 2 ;;
    -h|--help) usage; exit 0 ;;
    *) echo "unknown option: $1" >&2; usage >&2; exit 2 ;;
  esac
done

case "$(uname -s)" in
  Darwin) OS="apple-darwin" ;;
  Linux) OS="unknown-linux-gnu" ;;
  *)
    echo "cdiff: no prebuilt binary for $(uname -s)." >&2
    echo "Build from source instead: cargo install cdiff cdiff-mcp cdiff-api" >&2
    exit 2
    ;;
esac

case "$(uname -m)" in
  arm64|aarch64) ARCH="aarch64" ;;
  x86_64|amd64) ARCH="x86_64" ;;
  *)
    echo "cdiff: no prebuilt binary for architecture $(uname -m)." >&2
    echo "Build from source instead: cargo install cdiff cdiff-mcp cdiff-api" >&2
    exit 2
    ;;
esac

TARGET="${ARCH}-${OS}"

bins=()
case "$BIN" in
  all) bins=(cdiff cdiff-mcp cdiff-api) ;;
  cdiff|cdiff-mcp|cdiff-api) bins=("$BIN") ;;
  *)
    echo "cdiff: unknown binary '$BIN' (expected cdiff, cdiff-mcp, cdiff-api or all)" >&2
    exit 2
    ;;
esac

if [[ "$VERSION" == "latest" ]]; then
  BASE="https://github.com/${REPO}/releases/latest/download"
else
  BASE="https://github.com/${REPO}/releases/download/${VERSION}"
fi

fetch() {
  local url="$1" out="$2"
  if command -v curl >/dev/null 2>&1; then
    curl -fsSL "$url" -o "$out"
  elif command -v wget >/dev/null 2>&1; then
    wget -qO "$out" "$url"
  else
    echo "cdiff: need curl or wget to download a release." >&2
    return 1
  fi
}

mkdir -p "$INSTALL_DIR"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

installed=0
for name in "${bins[@]}"; do
  mkdir -p "$tmp/$name"
  archive=""
  for suffix in tar.gz tgz; do
    candidate="$tmp/$name.$suffix"
    if fetch "$BASE/${name}-${TARGET}.$suffix" "$candidate"; then
      archive="$candidate"
      break
    fi
  done
  if [[ -z "$archive" ]]; then
    echo "cdiff: no prebuilt $name for $TARGET (tried .tar.gz and .tgz)" >&2
    continue
  fi
  if ! tar -xzf "$archive" -C "$tmp/$name"; then
    echo "cdiff: $name archive is not a readable tar.gz" >&2
    continue
  fi
  binary="$(find "$tmp/$name" -type f -name "$name" -print | head -n 1 || true)"
  if [[ -z "$binary" ]]; then
    echo "cdiff: archive for $name did not contain the binary" >&2
    continue
  fi
  install -m 0755 "$binary" "$INSTALL_DIR/$name"
  echo "installed $INSTALL_DIR/$name"
  installed=$((installed + 1))
done

if [[ "$installed" -eq 0 ]]; then
  echo "" >&2
  echo "No prebuilt binaries matched this platform ($TARGET)." >&2
  echo "Install with Rust instead:" >&2
  echo "  cargo install cdiff cdiff-mcp cdiff-api" >&2
  exit 3
fi

echo ""
echo "Add the install directory to PATH if needed:"
echo "  export PATH=\"$INSTALL_DIR:\$PATH\""
echo ""
echo "Verify: cdiff --version && cdiff-mcp --version"
