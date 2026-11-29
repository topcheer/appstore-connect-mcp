#!/bin/bash
# build-test-app.sh - Build, sign and package a minimal iOS app WITHOUT Xcode
# project files, for App Store Connect API verification (live-verified: the
# resulting IPA passes Apple's processing, see recipe upload-build).
#
#   scripts/build-test-app.sh <bundle-id> "<signing identity>" <out-dir> <version> <build>
#
# Prereqs: Xcode command line tools (xcrun clang/actool, codesign, security),
# the signing identity WITH private key in the login keychain, and an
# App Store provisioning profile for <bundle-id> at
#   <out-dir>/ASCMCP Test AppStore.mobileprovision   (create via API:
#   profiles_createInstance IOS_APP_STORE -> decode profileContent)
set -euo pipefail
BUNDLE_ID="$1"; IDENTITY="$2"; OUT="$3"; VER="${4:-1.0}"; BUILD="${5:-1}"
APP="$OUT/ASCMCPTest.app"
mkdir -p "$OUT" "$APP"
PROFILE="$OUT/ASCMCP Test AppStore.mobileprovision"
[ -f "$PROFILE" ] || { echo "missing $PROFILE" >&2; exit 1; }
cp "$PROFILE" "$APP/Embedded.mobileprovision"
security cms -D -i "$PROFILE" 2>/dev/null | plutil -extract Entitlements xml1 -o "$OUT/entitlements.plist" -

SDK="$(xcrun --sdk iphoneos --show-sdk-path)"
SDK_VER="$(xcrun --sdk iphoneos --show-sdk-version)"
XCODE_VER="$(xcodebuild -version | awk '/Xcode/{print $2}' | tr -d '.')"
XCODE_BUILD="$(xcodebuild -version | awk '/build/{print $3}')"

cat > "$OUT/main.m" <<'EOF'
#import <UIKit/UIKit.h>
@interface AppDelegate : UIResponder <UIApplicationDelegate>
@property (nonatomic, strong) UIWindow *window;
@end
@implementation AppDelegate
- (BOOL)application:(UIApplication *)application didFinishLaunchingWithOptions:(NSDictionary *)launchOptions {
    self.window = [[UIWindow alloc] initWithFrame:[UIScreen mainScreen].bounds];
    UIViewController *vc = [UIViewController new];
    vc.view.backgroundColor = [UIColor systemBlueColor];
    UILabel *l = [UILabel new];
    l.text = @"ASCMCP Test";
    l.textColor = [UIColor whiteColor];
    l.frame = CGRectMake(40, 200, 300, 40);
    [vc.view addSubview:l];
    self.window.rootViewController = vc;
    [self.window makeKeyAndVisible];
    return YES;
}
@end
int main(int argc, char *argv[]) { @autoreleasepool { return UIApplicationMain(argc, argv, nil, @"AppDelegate"); } }
EOF
xcrun -sdk iphoneos clang -arch arm64 -miphoneos-version-min=15.0 -fobjc-arc -fmodules -isysroot "$SDK" \
  -framework UIKit -framework Foundation -o "$APP/ASCMCPTest" "$OUT/main.m"

# Icons: 1024 png -> asset catalog -> actool (produces Assets.car + 120/152 icons + icon plist fragment)
python3 - "$OUT" <<'EOF'
import zlib, struct, sys
def png(path, w, h, rgb):
    raw = b"".join(b"\x00" + bytes(rgb) * w for _ in range(h))
    def chunk(t, d): return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xffffffff)
    open(path, "wb").write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b""))
png(sys.argv[1] + "/icon1024.png", 1024, 1024, (30, 90, 200))
EOF
mkdir -p "$OUT/Assets.xcassets/AppIcon.appiconset"
echo '{ "info": { "author": "xcode", "version": 1 } }' > "$OUT/Assets.xcassets/Contents.json"
echo '{ "images": [ { "filename": "icon1024.png", "idiom": "universal", "platform": "ios", "size": "1024x1024" } ], "info": { "author": "xcode", "version": 1 } }' > "$OUT/Assets.xcassets/AppIcon.appiconset/Contents.json"
cp "$OUT/icon1024.png" "$OUT/Assets.xcassets/AppIcon.appiconset/"
rm -rf "$OUT/actool-out"; mkdir "$OUT/actool-out"
xcrun actool "$OUT/Assets.xcassets" --compile "$OUT/actool-out" --platform iphoneos --minimum-deployment-target 15.0 \
  --app-icon AppIcon --output-partial-info-plist "$OUT/actool-out/partial.plist" --target-device iphone --target-device ipad \
  --output-format human-readable-text >/dev/null 2>&1
cp "$OUT/actool-out"/*.car "$OUT/actool-out"/*.png "$APP/"

cat > "$APP/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleDevelopmentRegion</key><string>en</string>
<key>CFBundleDisplayName</key><string>ASCMCP Test</string>
<key>CFBundleExecutable</key><string>ASCMCPTest</string>
<key>CFBundleIdentifier</key><string>$BUNDLE_ID</string>
<key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
<key>CFBundleName</key><string>ASCMCPTest</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$VER</string>
<key>CFBundleVersion</key><string>$BUILD</string>
<key>CFBundleSupportedPlatforms</key><array><string>iPhoneOS</string></array>
<key>DTPlatformName</key><string>iphoneos</string>
<key>DTPlatformVersion</key><string>$SDK_VER</string>
<key>DTSDKName</key><string>iphoneos$SDK_VER</string>
<key>DTSDKBuild</key><string>$XCODE_BUILD</string>
<key>DTXcode</key><string>$XCODE_VER</string>
<key>DTXcodeBuild</key><string>$XCODE_BUILD</string>
<key>LSRequiresIPhoneOS</key><true/>
<key>MinimumOSVersion</key><string>15.0</string>
<key>UIDeviceFamily</key><array><integer>1</integer><integer>2</integer></array>
<key>UILaunchScreen</key><dict/>
<key>UIRequiredDeviceCapabilities</key><array><string>arm64</string></array>
<key>UISupportedInterfaceOrientations</key><array><string>UIInterfaceOrientationPortrait</string><string>UIInterfaceOrientationPortraitUpsideDown</string><string>UIInterfaceOrientationLandscapeLeft</string><string>UIInterfaceOrientationLandscapeRight</string></array>
<key>UISupportedInterfaceOrientations~ipad</key><array><string>UIInterfaceOrientationPortrait</string><string>UIInterfaceOrientationPortraitUpsideDown</string><string>UIInterfaceOrientationLandscapeLeft</string><string>UIInterfaceOrientationLandscapeRight</string></array>
</dict></plist>
EOF
plutil -insert CFBundleIcons -xml "$(plutil -extract CFBundleIcons xml1 -o - "$OUT/actool-out/partial.plist")" "$APP/Info.plist"
plutil -insert "CFBundleIcons~ipad" -xml "$(plutil -extract 'CFBundleIcons~ipad' xml1 -o - "$OUT/actool-out/partial.plist")" "$APP/Info.plist"
plutil -insert CFBundleIconName -string AppIcon "$APP/Info.plist"
printf 'APPL????' > "$APP/PkgInfo"

codesign --force --sign "$IDENTITY" --entitlements "$OUT/entitlements.plist" --timestamp=none "$APP"
codesign -vv "$APP"
rm -rf "$OUT/Payload" "$OUT/ASCMCPTest.ipa"; mkdir "$OUT/Payload"; cp -R "$APP" "$OUT/Payload/"
(cd "$OUT" && zip -qr ASCMCPTest.ipa Payload)
echo "IPA: $OUT/ASCMCPTest.ipa ($(stat -f%z "$OUT/ASCMCPTest.ipa") bytes)"
echo "upload: node scripts/upload-build.mjs --app <appId> --ipa $OUT/ASCMCPTest.ipa --version $VER --build $BUILD"
