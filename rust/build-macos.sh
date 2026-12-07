#!/usr/bin/env bash
# Build the Rust MCP server as a universal macOS binary for the ASC Hub app bundle.
#
# Output: apple/ASC_Hub/Prebuilt/asc-mcp (arm64 + x86_64, git-ignored). The Xcode
# aggregate target `asc-mcp` copies this into $BUILT_PRODUCTS_DIR and codesigns it
# with asc-mcp.entitlements (sandbox + network client) before the app is signed.
#
# Why `rustup which cargo`: same reason as build-ios.sh - Homebrew's cargo does
# not necessarily ship every target's std; the rustup toolchain does.
#
# Usage: build-macos.sh            # build if missing
#        build-macos.sh --force    # always rebuild
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
CARGO="${CARGO:-$(rustup which cargo)}"
RUSTC="${RUSTC:-$(rustup which rustc)}"
export RUSTC

# --play / --ms: build the Google Play helper (play-mcp) or the Microsoft Store helper
# (msstore-mcp) with its own embedded Info.plist, so each hub app's container is
# derived from it.
BIN="appstore-connect-mcp"
OUT_NAME="asc-mcp"
for arg in "$@"; do
  if [[ "$arg" == "--play" ]]; then BIN="play-mcp"; OUT_NAME="play-mcp"; fi
  if [[ "$arg" == "--ms" ]]; then BIN="msstore-mcp"; OUT_NAME="msstore-mcp"; fi
done
OUT_DIR="$ROOT/apple/ASC_Hub/Prebuilt"
OUT="$OUT_DIR/$OUT_NAME"
# Embed an Info.plist into the Mach-O (__TEXT,__info_plist): a bare, sandboxed executable
# spawned by other apps needs it so libsystem_secinit can derive its container.
HELPER_INFO_PLIST="$ROOT/apple/ASC_Hub/Config/$OUT_NAME-Info.plist"
export RUSTFLAGS="-C link-arg=-Wl,-sectcreate,__TEXT,__info_plist,$HELPER_INFO_PLIST ${RUSTFLAGS:-}"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/rust/target}"

if [[ "${1:-}" != "--force" && -x "$OUT" && -z "${ASC_HUB_REBUILD_RUST:-}" ]]; then
  echo "OK  $OUT (cached; use --force to rebuild)"
  exit 0
fi

for target in aarch64-apple-darwin x86_64-apple-darwin; do
  if ! rustup target list --installed | grep -qx "$target"; then
    echo "==> rustup target add $target"
    rustup target add "$target"
  fi
  echo "==> cargo build --release --bin $BIN --target $target"
  (cd "$ROOT/rust" && "$CARGO" build --release --bin "$BIN" --target "$target")
done

mkdir -p "$OUT_DIR"
rm -f "$OUT"
lipo -create \
  "$ROOT/rust/target/aarch64-apple-darwin/release/$BIN" \
  "$ROOT/rust/target/x86_64-apple-darwin/release/$BIN" \
  -output "$OUT"
chmod 755 "$OUT"

echo "OK  $OUT"
lipo -info "$OUT"
otool -l "$OUT" | grep -A2 '__info_plist' | head -3
