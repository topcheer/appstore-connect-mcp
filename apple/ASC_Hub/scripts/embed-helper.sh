#!/bin/bash
# Runs as the LAST build phase of the ASC_HubMac target:
#   1. make sure the universal Rust MCP server exists (Prebuilt/asc-mcp),
#   2. copy it into Contents/MacOS/ and codesign it with asc-mcp.entitlements
#      (sandbox + network client, same application identifier as the app),
#   3. re-seal the app bundle so the helper is covered by the app signature.
set -euo pipefail

ROOT="$SRCROOT"
# Which helper this target embeds: asc-mcp (ASC Hub, the default), play-mcp
# (Play Console Hub) or msstore-mcp (MS Store Hub). HELPER_IDENTIFIER is the app's
# bundle identifier: the helper is signed with it so both share one sandbox container.
HELPER_NAME="${HELPER_NAME:-asc-mcp}"
HELPER_IDENTIFIER="${HELPER_IDENTIFIER:-gg.ai.aschub}"
PREBUILT="$ROOT/Prebuilt/$HELPER_NAME"
if [[ ! -x "$PREBUILT" || -n "${ASC_HUB_REBUILD_RUST:-}" ]]; then
  case "$HELPER_NAME" in
    play-mcp)    "$ROOT/../../rust/build-macos.sh" --force --play ;;
    msstore-mcp) "$ROOT/../../rust/build-macos.sh" --force --ms ;;
    *)           "$ROOT/../../rust/build-macos.sh" --force ;;
  esac
fi

APP="$TARGET_BUILD_DIR/$PRODUCT_NAME.app"
[[ -d "$APP" ]] || APP="$BUILT_PRODUCTS_DIR/$PRODUCT_NAME.app"
[[ -d "$APP" ]] || { echo "error: app bundle not found at $APP"; exit 1; }
# The helper is a sealed resource, not a nested executable: Xcode's export step
# re-signs everything in Contents/MacOS with the app's profile, which a bare
# tool "does not support". Contents/Resources keeps it out of that path.
mkdir -p "$APP/Contents/Resources"
cp -f "$PREBUILT" "$APP/Contents/Resources/$HELPER_NAME"
chmod 755 "$APP/Contents/Resources/$HELPER_NAME"

IDENT="${EXPANDED_CODE_SIGN_IDENTITY:-}"
if [[ -z "$IDENT" ]]; then
  case "$CONFIGURATION" in
    Debug)   IDENT=$(security find-identity -v -p codesigning | awk -F'"' '/Apple Development/{print $2; exit}') ;;
    *)       IDENT=$(security find-identity -v -p codesigning | awk -F'"' '/Apple Distribution/{print $2; exit}') ;;
  esac
fi
[[ -n "$IDENT" ]] || { echo "error: no code signing identity (EXPANDED_CODE_SIGN_IDENTITY empty)"; exit 1; }

TEAM="${DEVELOPMENT_TEAM:-}"
[[ -n "$TEAM" ]] || { echo "error: DEVELOPMENT_TEAM is not set"; exit 1; }

expand() { # expand $(AppIdentifierPrefix) the way Xcode does for entitlements files
  sed "s/\$(AppIdentifierPrefix)/$TEAM./g" "$1"
}
HELPER_ENT=$(mktemp -t asc-ent).entitlements
APP_ENT=$(mktemp -t asc-ent).entitlements
expand "$ROOT/Config/asc-mcp.entitlements" > "$HELPER_ENT"
if [[ -n "${CODE_SIGN_ENTITLEMENTS:-}" ]]; then
  expand "$ROOT/$CODE_SIGN_ENTITLEMENTS" > "$APP_ENT"
else
  printf '<?xml version="1.0" encoding="UTF-8"?>\n<plist version="1.0"><dict/></plist>\n' > "$APP_ENT"
fi

RUNTIME=()
[[ "${ENABLE_HARDENED_RUNTIME:-NO}" == "YES" ]] && RUNTIME=(--options runtime)

echo "== codesign $HELPER_NAME ($IDENT)"
# Same code-signing identifier as the app: libsystem_secinit derives the sandbox
# container from it, so the helper shares the app's container (credentials.json).
codesign --force --sign "$IDENT" --identifier "$HELPER_IDENTIFIER" \
  --entitlements "$HELPER_ENT" --timestamp=none "$APP/Contents/Resources/$HELPER_NAME"
codesign -d --verbose=4 "$APP/Contents/Resources/$HELPER_NAME" 2>&1 | grep -q 'Info.plist entries' \
  || echo "warning: $HELPER_NAME signature has no bound Info.plist (rebuild with rust/build-macos.sh --force)"

# In-app copy for the calls the app itself makes (--check, --status). A sandboxed app
# cannot launch the original: the child inherits the app's sandbox and libsecinit
# refuses to apply a second, full profile ("Could not set sandbox profile data:
# Operation not permitted"), so the helper dies before main. The copy therefore also
# carries `com.apple.security.inherit`, which lets it run in the app's sandbox.
# It must keep `app-sandbox` as well: App Store validation rejects any executable in
# the bundle without it ("App sandbox not enabled. The following executables must
# include the com.apple.security.app-sandbox entitlement"). An inherit-only copy
# archives and runs fine and fails only at `altool --validate-app`. This is the pair
# Xcode gives an XPC service that inherits its host's sandbox. Clients keep the
# sandboxed original above.
CHECK="$APP/Contents/Resources/$HELPER_NAME.check"
CHECK_ENT=$(mktemp -t asc-ent).entitlements
printf '<?xml version="1.0" encoding="UTF-8"?>\n<plist version="1.0"><dict>\n  <key>com.apple.security.app-sandbox</key><true/>\n  <key>com.apple.security.inherit</key><true/>\n</dict></plist>\n' > "$CHECK_ENT"
cp -f "$PREBUILT" "$CHECK"
chmod 755 "$CHECK"
echo "== codesign $HELPER_NAME.check ($IDENT, app-sandbox + inherit)"
codesign --force --sign "$IDENT" --identifier "$HELPER_IDENTIFIER" \
  --entitlements "$CHECK_ENT" --timestamp=none "$CHECK"
rm -f "$CHECK_ENT"

# Debug builds of Xcode 27 carry a `*.debug.dylib` (and __preview.dylib) next to
# the executor; the bundle can only be sealed when every Mach-O in MacOS is signed.
for dylib in "$APP"/Contents/MacOS/*.dylib; do
  [[ -e "$dylib" ]] || continue
  codesign --force --sign "$IDENT" --timestamp=none --options runtime "$dylib"
done
incomplete=0
# `xcodebuild test` embeds the test bundle in PlugIns before signing the app. It may
# still be incomplete when this phase runs; then the outer seal is left to Xcode's
# own CodeSign step, which runs after this phase in that case.
for plugin in "$APP"/Contents/PlugIns/*.xctest "$APP"/Contents/Frameworks/*.framework; do
  [[ -e "$plugin" ]] || continue
  bin="$plugin/Contents/MacOS/$(basename "$plugin" | sed 's/\.xctest$//; s/\.framework$//')"
  [[ -f "$bin" ]] || { incomplete=1; continue; }
  codesign --force --sign "$IDENT" --timestamp=none --options runtime "$plugin"
done

if [[ "$incomplete" == 1 ]]; then
  echo "note: test bundle not complete yet; outer seal left to Xcode"
else
  echo "== reseal $APP"
  codesign --force --sign "$IDENT" --entitlements "$APP_ENT" --timestamp=none "${RUNTIME[@]}" "$APP"
  codesign --verify --deep --strict "$APP"
fi
rm -f "$HELPER_ENT" "$APP_ENT"
echo "OK  helper embedded and signed"
