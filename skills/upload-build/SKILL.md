---
name: upload-build
description: "Use when the user wants to upload an IPA via the API instead of Xcode/Transporter, create a build upload, reserve and commit upload files, or track build processing (processingState)."
license: "MIT"
compatibility: "Requires the appstore-connect-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "appstore-connect-mcp"
---
# Build, sign and upload an iOS build through the API (buildUploads flow)

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation. Responses are JSON:API: ids come from `data.id` / `data[].id`.

## Inputs

- `app_id` (required): App resource id.
- `version` (required): CFBundleShortVersionString, e.g. 1.0.
- `build_number` (required): CFBundleVersion, e.g. 3. Must be unique per version.

## Steps

0. Signing prerequisites (live-verified): the IPA must be signed with an Apple Distribution identity that exists locally WITH its private key. Via the API: certificates_getCollection -> match the keychain identity by SHA-1 of certificateContent; profiles_createInstance with attributes { name, profileType: 'IOS_APP_STORE' } (both required) and relationships { bundleId, certificates } (both required; no devices) -> decode attributes.profileContent (base64 .mobileprovision, security cms -D) -> its Entitlements (application-identifier, team-identifier, keychain-access-groups) are the codesign entitlements. Team-level identifiers such as the team id appear only in the profile.
1. `buildUploads_createInstance` with attributes { cfBundleShortVersionString: '<version>', cfBundleVersion: '<build_number>', platform: 'IOS' } and relationships.app. attributes.state is an OBJECT {state, errors, warnings, infos}, initially AWAITING_UPLOAD. Record `uploadId`.
2. `buildUploadFiles_createInstance` with attributes { assetType: 'ASSET', fileName: 'app.ipa', fileSize: <bytes>, uti: 'com.apple.ipa' } and relationships.buildUpload. Live-verified: uti must be com.apple.ipa or com.apple.pkg. The response has attributes.uploadOperations [{method, url, length, offset, requestHeaders}] - one PUT for small files.
3. PUT the byte range of each uploadOperation to its url with the given requestHeaders (no Authorization header); a 20 KB IPA returned one PUT -> 200 in 1 s.
4. Commit: `buildUploadFiles_updateInstance` with path id=<file id> and attributes { uploaded: true, sourceFileChecksums: { file: { algorithm: 'MD5', hash: <md5 hex> } } } - live-verified: sourceFileChecksums is an OBJECT (an array is rejected with 409 ATTRIBUTE.TYPE); composite is for multi-part uploads. The file becomes assetDeliveryState COMPLETE and the buildUpload goes to PROCESSING.
5. Poll `buildUploads_getInstance`: PROCESSING for ~110 s on a 23 KB IPA, then state.state COMPLETE (build appears) or FAILED with state.errors[] (ITMS codes, see pitfalls). Then `builds_getCollection` with filter[app], filter[preReleaseVersion.version], sort=-uploadedDate, fields[builds]=version,processingState,expired,uploadedDate until processingState VALID.
6. Continue with replace-build-on-version (attach to the version) and testflight-distribute (groups, export compliance, beta review).

## Pitfalls

- ITMS rules hit live while iterating (each FAILED buildUpload lists them in state.errors): 90502 arm64 binaries need UIRequiredDeviceCapabilities ['arm64']; 90534 DTSDKName must match the SDK really used (iphoneos27.2, not a guessed version) and Xcode must be a release/RC, not beta, for external TestFlight; 90713 CFBundleIconName plus an asset catalog (actool: Assets.car, AppIcon60x60@2x.png 120x120, AppIcon76x76@2x~ipad.png 152x152, CFBundleIcons/CFBundleIcons~ipad); 90476 iPad multitasking needs UILaunchScreen (dictionary, iOS 14+) or a storyboard; 90474 UISupportedInterfaceOrientations and ~ipad with all four orientations.
- builds have no buildNumber/appEncryptionDeclarationState fields: the build number is attributes.version and the marketing version lives on preReleaseVersion (builds_preReleaseVersion_getToOneRelated).
- cfBundleVersion must be new for every attempt of the same version; a FAILED upload still consumes it.
- The complete minimal toolchain that passed: xcrun clang (arm64, -isysroot iphoneos) + xcrun actool + codesign with the distribution identity, Payload/ zip.
