#!/bin/bash
# Release path of the Mac app: archive (universal, Apple Distribution) → installer
# .pkg (productbuild, signed with "3rd Party Mac Developer Installer") → validate
# → upload to App Store Connect with the API key (altool, no Xcode account needed).
#
#   scripts/archive-macos.sh                  ASC Hub: archive + pkg + validate + upload
#   scripts/archive-macos.sh archive          ASC Hub: archive + pkg + validate only
#   scripts/archive-macos.sh --play [archive] Play Console Hub instead
#   scripts/archive-macos.sh --ms [archive]   MS Store Hub instead
#   BUILD_NUMBER=3 scripts/archive-macos.sh
#
# We do not use `xcodebuild -exportArchive`: its re-sign step maps the app's
# provisioning profile onto every Mach-O in the bundle, including the bare
# asc-mcp / play-mcp tool (same code-signing identifier as the app so it shares
# the sandbox container), and fails with "does not support provisioning profiles".
# productbuild + Transporter accept the same archive.
#
# Requires scripts/profiles.mjs store (or `store --play`) and a "3rd Party Mac
# Developer Installer" identity in the keychain.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
MODE=""; PLAY=""; MS=""
for arg in "$@"; do
  case "$arg" in
    --play) PLAY=1 ;;
    --ms) MS=1 ;;
    *) MODE="$arg" ;;
  esac
done
MODE="${MODE:-upload}"
BUILD_NUMBER="${BUILD_NUMBER:-1}"
KEY_ID="${APP_STORE_CONNECT_KEY_ID:-8KNYUZ47F2}"
KEY_PATH="${APP_STORE_CONNECT_P8_FILE:-$HOME/.appstoreconnect/private_keys/AuthKey_${KEY_ID}.p8}"
ISSUER="${APP_STORE_CONNECT_ISSUER_ID:-}"
if [[ -n "$MS" ]]; then
  SCHEME=MSStoreHubMac; PROFILE="gg.ai.msstorehub Mac AppStore"; BUNDLE=gg.ai.msstorehub
  APPNAME="MS Store Hub"; HELPER=msstore-mcp; PKGNAME=MSStoreHub
elif [[ -n "$PLAY" ]]; then
  SCHEME=PlayConsoleHubMac; PROFILE="gg.ai.playconsolehub Mac AppStore"; BUNDLE=gg.ai.playconsolehub
  APPNAME="Play Console Hub"; HELPER=play-mcp; PKGNAME=PlayConsoleHub
else
  SCHEME=ASC_HubMac; PROFILE="gg.ai.aschub Mac AppStore"; BUNDLE=gg.ai.aschub
  APPNAME="ASC Hub"; HELPER=asc-mcp; PKGNAME=ASC-Hub
fi
ARCHIVE="$ROOT/build/$PKGNAME-macOS.xcarchive"
EXPORT="$ROOT/build/export-macos"
# The installer identity: by SHA-1 when installer-cert.mjs recorded one (several
# same-named identities may exist in the keychain, some revoked); otherwise the
# first valid one under the `basic` policy (the `codesigning` policy hides them).
SHA1_FILE="$HOME/.appstoreconnect/private_keys/MacInstaller.sha1"
if [[ -n "${INSTALLER_IDENTITY_SHA1:-}" ]]; then
  INSTALLER="$INSTALLER_IDENTITY_SHA1"
elif [[ -f "$SHA1_FILE" ]]; then
  INSTALLER="$(tr -d '[:space:]' < "$SHA1_FILE")"
else
  INSTALLER="$(security find-identity -v -p basic | awk -F'"' '/Mac Developer Installer|Mac Installer Distribution/{print $2; exit}')"
fi
if [[ "$INSTALLER" =~ ^[0-9A-Fa-f]{40}$ ]]; then
  security find-identity -v -p basic | grep -qi "$INSTALLER" || { echo "installer identity $INSTALLER not found in the keychain"; exit 1; }
fi

if [[ -z "$ISSUER" ]]; then
  # mcp_servers.yaml may hold a literal UUID or a `${VAR}` placeholder (expanded only by ggcode) - only a literal is usable here.
  ISSUER=$(grep -h 'APP_STORE_CONNECT_ISSUER_ID' "$HOME/.ggcode/mcp_servers.yaml" 2>/dev/null | awk '{print $2}' | tr -d '"'"'" | head -1 || true)
fi
[[ "$ISSUER" =~ ^[0-9a-fA-F-]{36}$ ]] || { echo "set APP_STORE_CONNECT_ISSUER_ID (the mcp_servers.yaml fallback is not a literal UUID)"; exit 1; }
[[ -f "$KEY_PATH" ]] || { echo "api key not found: $KEY_PATH"; exit 1; }

mkdir -p "$ROOT/build"
cd "$ROOT"

# The helper must be current (universal + embedded Info.plist). Rebuild it after any
# Rust change: `rust/build-macos.sh --force [--play]`.
if [[ ! -x "Prebuilt/$HELPER" ]]; then
  case "$HELPER" in
    play-mcp) ../../rust/build-macos.sh --force --play ;;
    msstore-mcp) ../../rust/build-macos.sh --force --ms ;;
    *) ../../rust/build-macos.sh --force ;;
  esac
fi

rm -rf "$ARCHIVE" "$EXPORT"
echo "== archive $SCHEME (Release, universal, build $BUILD_NUMBER)"
xcodebuild archive -project ASC_Hub.xcodeproj -scheme "$SCHEME" -configuration Release \
  -destination 'generic/platform=macOS' -archivePath "$ARCHIVE" \
  PROVISIONING_PROFILE_SPECIFIER="$PROFILE" CODE_SIGN_IDENTITY="Apple Distribution" \
  CURRENT_PROJECT_VERSION="$BUILD_NUMBER" ONLY_ACTIVE_ARCH=NO ARCHS="arm64 x86_64" \
  2>&1 | grep -E 'error:|warning: .*(SourcesMac|embed)|ARCHIVE (SUCCEEDED|FAILED)|OK  helper|reseal|bound Info.plist' || true
[[ -d "$ARCHIVE" ]] || { echo "archive failed"; exit 1; }

APP="$ARCHIVE/Products/Applications/$APPNAME.app"
echo "== signature of the archived app"
codesign --verify --deep --strict "$APP" && echo "seal OK"
codesign -d --entitlements :- "$APP" 2>/dev/null | plutil -p - | sed 's/^/  /'
echo "== helper"
lipo -info "$APP/Contents/Resources/$HELPER"
codesign -d --verbose=4 "$APP/Contents/Resources/$HELPER" 2>&1 | grep -E 'Identifier=|Info.plist' | sed 's/^/  /'

VERSION=$(plutil -extract CFBundleShortVersionString raw "$APP/Contents/Info.plist")
PKG="$EXPORT/$PKGNAME-$VERSION-$BUILD_NUMBER.pkg"
mkdir -p "$EXPORT"
echo "== pkg: $PKG"
if [[ -z "$INSTALLER" ]]; then
  echo "no \"3rd Party Mac Developer Installer\" identity in the keychain → unsigned pkg (validation/upload will fail; see scripts/installer-cert.mjs)"
  productbuild --component "$APP" /Applications --version "$VERSION" --identifier "$BUNDLE" "$PKG"
else
  productbuild --component "$APP" /Applications --version "$VERSION" --identifier "$BUNDLE" --sign "$INSTALLER" "$PKG"
fi
pkgutil --check-signature "$PKG" 2>&1 | head -2 || true

echo "== validate (Transporter)"
xcrun altool --validate-app -f "$PKG" -t macos --apiKey "$KEY_ID" --apiIssuer "$ISSUER" --output-format json 2>&1 \
  | grep -E '"message"|VERIFY|SUCCEEDED|FAILED|No errors' | sed 's/^ *//' | head -20

if [[ "$MODE" == "upload" ]]; then
  echo "== upload $(basename "$PKG")"
  # Xcode 27 ships no iTMSTransporter any more; altool wraps the same Transporter.
  xcrun altool --upload-app -f "$PKG" -t macos --apiKey "$KEY_ID" --apiIssuer "$ISSUER" --output-format json 2>&1 \
    | grep -E '"success-message"|"message"|UPLOAD|FAILED|No errors' | sed 's/^ *//' | head -20
else
  echo "== archive only: $PKG"
fi
