#!/usr/bin/env bash
# archive-appstore.sh — signed App Store archive + IPA for ASC Hub.
#
# Prereq: an IOS_APP_STORE profile named "gg.ai.aschub AppStore" for bundle
# gg.ai.aschub with the "Apple Distribution: Junjun Zhang" certificate whose
# private key is in the login keychain (created via the API, see
# docs/mobile-app-design.md §11). Manual signing keeps this deterministic.
#
# Usage: ./archive-appstore.sh [version] [build]   → build/ASC_Hub.ipa
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
cd "$HERE"

VERSION="${1:-1.0.0}"
BUILD="${2:-1}"
PROFILE="gg.ai.aschub AppStore"
TEAM="EGZFS7M525"
BUNDLE="gg.ai.aschub"
ARCHIVE="$HERE/build/ASC_Hub.xcarchive"
EXPORT_DIR="$HERE/build/export"

[ -f "$HERE/ASC_Hub.xcodeproj/xcshareddata/xcschemes/ASC_Hub.xcscheme" ] || xcodegen generate

# Lock retry: Xcode's build DB can be transiently locked by other builds.
run_xcodebuild() {
  local log=""
  for attempt in 1 2 3 4 5; do
    log="$(xcodebuild "$@" 2>&1 || true)"
    if ! grep -q 'build database.*is locked' <<<"$log"; then break; fi
    echo "build DB locked, retrying ($attempt/5)…" >&2; sleep 6
  done
  grep -E 'error:|ARCHIVE (SUCCEEDED|FAILED)|EXPORT (SUCCEEDED|FAILED)' <<<"$log" | grep -v 'ignoring file' || true
  grep -qE '(ARCHIVE|EXPORT) SUCCEEDED' <<<"$log"
}

rm -rf "$ARCHIVE" "$EXPORT_DIR"
mkdir -p "$HERE/build"

echo "== archive $VERSION ($BUILD)"
run_xcodebuild \
  -project "$HERE/ASC_Hub.xcodeproj" -scheme ASC_Hub -configuration Release \
  -destination "generic/platform=iOS" -archivePath "$ARCHIVE" \
  MARKETING_VERSION="$VERSION" CURRENT_PROJECT_VERSION="$BUILD" \
  CODE_SIGN_STYLE=Manual CODE_SIGN_IDENTITY="Apple Distribution" \
  PROVISIONING_PROFILE_SPECIFIER="$PROFILE" DEVELOPMENT_TEAM="$TEAM" \
  archive

cat > "$HERE/build/ExportOptions.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>method</key><string>app-store</string>
  <key>destination</key><string>export</string>
  <key>teamID</key><string>$TEAM</string>
  <key>signingStyle</key><string>manual</string>
  <key>signingCertificate</key><string>Apple Distribution</string>
  <key>provisioningProfiles</key>
  <dict><key>$BUNDLE</key><string>$PROFILE</string></dict>
  <key>uploadSymbols</key><true/>
  <key>stripSwiftSymbols</key><true/>
</dict>
</plist>
PLIST

echo "== export IPA"
run_xcodebuild -exportArchive -archivePath "$ARCHIVE" \
  -exportOptionsPlist "$HERE/build/ExportOptions.plist" -exportPath "$EXPORT_DIR" \
  -allowProvisioningUpdates

IPA="$(ls "$EXPORT_DIR"/*.ipa | head -1)"
cp "$IPA" "$HERE/build/ASC_Hub.ipa"
echo "== IPA: $HERE/build/ASC_Hub.ipa ($(du -h "$HERE/build/ASC_Hub.ipa" | cut -f1))"
