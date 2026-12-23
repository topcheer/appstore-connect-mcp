---
name: signing-cert-device-profile
description: "Use when the user wants to create a certificate, register a test device (UDID), or create a provisioning profile for development/ad-hoc/App Store distribution."
license: "MIT"
compatibility: "Requires the appstore-connect-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "appstore-connect-mcp"
---
# Create signing certificate, register device, and provisioning profile

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation. Responses are JSON:API: ids come from `data.id` / `data[].id`.

## Inputs

- `profile_type` (optional): IOS_APP_DEVELOPMENT | IOS_APP_STORE | IOS_APP_ADHOC | IOS_APP_INHOUSE | MAC_APP_DEVELOPMENT | MAC_APP_STORE | MAC_APP_DIRECT | TVOS_APP_DEVELOPMENT | TVOS_APP_STORE | TVOS_APP_ADHOC | TVOS_APP_INHOUSE | MAC_CATALYST_APP_DEVELOPMENT | MAC_CATALYST_APP_STORE | MAC_CATALYST_APP_DIRECT (14 values; MAC_APP_DISTRIBUTION is a certificateType, not a profileType).

## Steps

1. Certificate: generate an RSA 2048 CSR locally (openssl req -new -newkey rsa:2048 -nodes -keyout key.pem -out csr.pem -subj '/CN=Name/O=Org') - live-verified: an EC CSR is rejected with 409 'CSR algorithm/size incorrect. Expected: RSA(2048)'. Then `certificates_createInstance` with `_body` = { data: { type: 'certificates', attributes: { certificateType: 'IOS_DEVELOPMENT' | 'IOS_DISTRIBUTION' | 'MAC_APP_DEVELOPMENT' | 'MAC_APP_DISTRIBUTION' | ..., csrContent }, relationships: {} } }. The response contains certificateContent once - download and store it (unverified format note: it is the base64 DER certificate - wrap it in -----BEGIN CERTIFICATE----- / -----END CERTIFICATE----- or `base64 -d > cert.cer`; keep key.pem from the CSR step to export a .p12 with `openssl pkcs12 -export`).
2. Device: `devices_createInstance` with attributes { name, platform: IOS | MAC_OS | UNIVERSAL, udid } (all three required; platform is a BundleIdPlatform - tvOS devices are registered as IOS; optional deviceClass APPLE_VISION_PRO | APPLE_WATCH | IPAD | IPHONE | IPOD | APPLE_TV | MAC). List with `devices_getCollection`.
3. Profile: `profiles_createInstance` with `_body` = { data: { type: 'profiles', attributes: { name, profileType }, relationships: { bundleId: { data: { type: 'bundleIds', id } }, certificates: { data: [{ type: 'certificates', id }] }, devices: { data: [{ type: 'devices', id }] } } } }. devices is omitted for App Store profiles. Response includes profileContent (base64 .mobileprovision) - live-verified: decode with `security cms -D -i profile.mobileprovision`, its Entitlements (application-identifier, team-identifier, keychain-access-groups, get-task-allow) are exactly what codesign needs; IOS_APP_STORE profiles carry no devices and get-task-allow=false. profiles cannot be filtered by bundle id (filter[identifier] is rejected live; the spec declares only filter[name], filter[profileType], filter[profileState]) - use include=bundleId and match included[].attributes.identifier, or match application-identifier inside profileContent; filter[profileState]=INVALID finds profiles invalidated by a capability change.
4. Inspect/download existing: `profiles_getCollection` (filter[name], filter[profileType]) and `profiles_getInstance`.

## Pitfalls

- certificateContent and profileContent are returned only in the create/get responses; save them immediately.
- Apple limits certificates per type; delete expired ones with certificates_deleteInstance first (create + delete verified live for IOS_DEVELOPMENT). Developer ID Installer (the pkg signer), cloud-managed (Xcode) certificates and Developer ID / DriverKit provisioning profiles have no API type - portal only (see portal-only-setup); Developer ID application / kext certificates ARE creatable as DEVELOPER_ID_APPLICATION[_G2] / DEVELOPER_ID_KEXT[_G2] (type exists; creation not live-tested); Individual API keys cannot call the Provisioning endpoints. certificateType decides required relationships: APPLE_PAY_* types need merchantId (identifiers must start with 'merchant.'), pass types need passTypeId ('pass.' prefix).
- Bundle ids are registered with `bundleIds_createInstance` (attributes name, platform, identifier) if missing.
- Sparse field lists on profiles: `fields[profiles]` rejects `slug` with 400 PARAMETER_ERROR.INVALID - use name, profileState, profileType, uuid, platform, createdDate, expirationDate (profileContent only comes back without a fields filter, so fetch single profiles plainly and decode with `security cms -D` to verify Name / UUID / Entitlements before handing the file to a packaging script).
