#!/usr/bin/env bash
# Build the Rust core (iOS xcframework), the Swift app, then install and launch
# on the DEDICATED test simulator (.simulator-udid). Never touches other
# simulators: they share the host network, and the port is what matters.
#
#   ./run-sim.sh            debug build + install + launch
#   ./run-sim.sh release    release build (closer to App Store binary)
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
UDID="$(cat "$HERE/.simulator-udid")"
CONFIG="${1:-Debug}"

if ! xcrun simctl list devices | grep -q "$UDID"; then
  echo "dedicated simulator missing; create one and write its UDID to $HERE/.simulator-udid" >&2
  exit 1
fi
xcrun simctl boot "$UDID" 2>/dev/null || true
"$ROOT/rust/build-ios.sh" >/dev/null
(cd "$HERE" && xcodegen generate >/dev/null)

# Xcode here uses a global derived-data location shared with other builds on
# this machine; the build DB can be transiently locked, so retry a few times.
build_log=""
for attempt in 1 2 3 4 5; do
  build_log="$(xcodebuild -project "$HERE/ASC_Hub.xcodeproj" -scheme ASC_Hub \
    -destination "platform=iOS Simulator,id=$UDID" -configuration "$CONFIG" \
    build 2>&1 || true)"
  if ! grep -q 'build database.*is locked' <<<"$build_log"; then break; fi
  echo "build DB locked, retrying ($attempt/5)…" >&2
  sleep 6
done
grep -E 'error:|BUILD (SUCCEEDED|FAILED)' <<<"$build_log" | grep -v 'ignoring file'

PRODUCTS="$(xcodebuild -project "$HERE/ASC_Hub.xcodeproj" -scheme ASC_Hub -configuration "$CONFIG" \
  -destination "platform=iOS Simulator,id=$UDID" -showBuildSettings 2>/dev/null | awk -F' = ' '/ TARGET_BUILD_DIR =/{print $2}')"
APP="$PRODUCTS/ASC Hub.app"
test -d "$APP" || { echo "app not found at $APP" >&2; exit 1; }

xcrun simctl terminate "$UDID" gg.ai.aschub 2>/dev/null || true
xcrun simctl install "$UDID" "$APP"
xcrun simctl launch "$UDID" gg.ai.aschub
echo "installed on $UDID ($(xcrun simctl list devices | grep "$UDID" | sed -E 's/^ *//; s/ \(.*//'))"
echo "$APP"
