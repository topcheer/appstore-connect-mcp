#!/usr/bin/env bash
# Build the Rust core as an iOS XCFramework (device arm64 + simulator arm64).
#
# Why `rustup which cargo`: Homebrew's cargo/rustc on this machine do not ship
# the iOS target std; the rustup toolchain does. Always go through rustup here.
#
# Output: apple/ASC_Hub/Frameworks/ASCConnectCore.xcframework (git-ignored).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
CARGO="${CARGO:-$(rustup which cargo)}"
RUSTC="${RUSTC:-$(rustup which rustc)}"
export RUSTC

rustup target add aarch64-apple-ios aarch64-apple-ios-sim >/dev/null

for target in aarch64-apple-ios aarch64-apple-ios-sim; do
  echo "==> cargo build --release --lib --target $target"
  (cd "$ROOT/rust" && "$CARGO" build --release --lib --target "$target")
done

FW_DIR="$ROOT/apple/ASC_Hub/Frameworks"
INC_DIR="$FW_DIR/include"
OUT="$FW_DIR/ASCConnectCore.xcframework"
mkdir -p "$INC_DIR"

# The C header + module map ship in include/ so Swift can `import ASCConnectCore`.
if [ -f "$ROOT/rust/include/appstore_connect_mcp.h" ]; then
  cp "$ROOT/rust/include/"*.h "$ROOT/rust/include/module.modulemap" "$INC_DIR/"
fi

rm -rf "$OUT"
xcodebuild -create-xcframework \
  -library "$ROOT/rust/target/aarch64-apple-ios/release/libappstore_connect_mcp.a" -headers "$INC_DIR" \
  -library "$ROOT/rust/target/aarch64-apple-ios-sim/release/libappstore_connect_mcp.a" -headers "$INC_DIR" \
  -output "$OUT" >/dev/null

du -sh "$OUT"/*/libappstore_connect_mcp.a | sed 's#'"$ROOT"'/##'
echo "OK  $OUT"
