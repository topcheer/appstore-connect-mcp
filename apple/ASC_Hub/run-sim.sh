#!/usr/bin/env bash
# Build the Rust core (iOS xcframework), the Swift app, then install and launch
# on a DEDICATED test simulator. Never touches other simulators: they share the
# host network, and the port is what matters.
#
#   ./run-sim.sh                ASC Hub, debug build + install + launch
#   ./run-sim.sh release        ASC Hub, release build (closer to App Store binary)
#   ./run-sim.sh --play         Play Console Hub (gg.ai.playconsolehub) instead
#   ./run-sim.sh --ms           MS Store Hub (gg.ai.msstorehub) instead
#   ./run-sim.sh --play release
#
# The simulator comes from .simulator-udid (ASC Hub), .simulator-udid-play
# (Play Console Hub) or .simulator-udid-ms (MS Store Hub); SIM_UDID overrides both
# for one-off devices (screenshots).
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
PLAY=""; MS=""
CONFIG="Debug"
for arg in "$@"; do
  case "$arg" in
    --play) PLAY=1 ;;
    --ms) MS=1 ;;
    *) CONFIG="$arg" ;;
  esac
done
if [[ -n "$MS" ]]; then
  SCHEME=MSStoreHub; BUNDLE=gg.ai.msstorehub; APPNAME="MS Store Hub.app"; UDID_FILE=.simulator-udid-ms
elif [[ -n "$PLAY" ]]; then
  SCHEME=PlayConsoleHub; BUNDLE=gg.ai.playconsolehub; APPNAME="Play Console Hub.app"; UDID_FILE=.simulator-udid-play
else
  SCHEME=ASC_Hub; BUNDLE=gg.ai.aschub; APPNAME="ASC Hub.app"; UDID_FILE=.simulator-udid
fi
UDID="${SIM_UDID:-$(cat "$HERE/$UDID_FILE" 2>/dev/null || true)}"
[[ -n "$UDID" ]] || { echo "no simulator: set SIM_UDID or write a UDID to $HERE/$UDID_FILE" >&2; exit 1; }

if ! xcrun simctl list devices | grep -q "$UDID"; then
  echo "dedicated simulator $UDID missing; create one and write its UDID to $HERE/$UDID_FILE" >&2
  exit 1
fi
xcrun simctl boot "$UDID" 2>/dev/null || true
"$ROOT/rust/build-ios.sh" >/dev/null
(cd "$HERE" && xcodegen generate >/dev/null)

# Xcode here uses a global derived-data location shared with other builds on
# this machine; the build DB can be transiently locked, so retry a few times.
build_log=""
for attempt in 1 2 3 4 5; do
  build_log="$(xcodebuild -project "$HERE/ASC_Hub.xcodeproj" -scheme "$SCHEME" \
    -destination "platform=iOS Simulator,id=$UDID" -configuration "$CONFIG" \
    build 2>&1 || true)"
  if ! grep -q 'build database.*is locked' <<<"$build_log"; then break; fi
  echo "build DB locked, retrying ($attempt/5)…" >&2
  sleep 6
done
grep -E 'error:|BUILD (SUCCEEDED|FAILED)' <<<"$build_log" | grep -v 'ignoring file'
grep -q 'BUILD SUCCEEDED' <<<"$build_log" || { echo "build failed; the previously built app was NOT reinstalled" >&2; exit 1; }

PRODUCTS="$(xcodebuild -project "$HERE/ASC_Hub.xcodeproj" -scheme "$SCHEME" -configuration "$CONFIG" \
  -destination "platform=iOS Simulator,id=$UDID" -showBuildSettings 2>/dev/null | awk -F' = ' '/ TARGET_BUILD_DIR =/{print $2}')"
APP="$PRODUCTS/$APPNAME"
test -d "$APP" || { echo "app not found at $APP" >&2; exit 1; }

xcrun simctl terminate "$UDID" "$BUNDLE" 2>/dev/null || true
xcrun simctl install "$UDID" "$APP"
xcrun simctl launch "$UDID" "$BUNDLE"
echo "installed $SCHEME on $UDID ($(xcrun simctl list devices | grep "$UDID" | sed -E 's/^ *//; s/ \(.*//'))"
echo "$APP"
