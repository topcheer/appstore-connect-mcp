---
name: enable-app-capability
description: "Use when the user wants to enable, add, turn on, configure, change or remove an app capability / app service on a bundle id (App ID): Sign in with Apple (APPLE_ID_AUTH), iCloud (ICLOUD), Push Notifications (PUSH_NOTIFICATIONS), App Groups (APP_GROUPS), Data Protection (DATA_PROTECTION), Associated Domains, Apple Pay, Wallet, HealthKit (HEALTHKIT), HomeKit (HOMEKIT), Game Center, Network Extensions, Personal VPN, System Extension Install, User Management, and the rest. Three capabilities need settings, and one of them fails silently without (live-verified)."
license: "MIT"
compatibility: "Requires the appstore-connect-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "appstore-connect-mcp"
---
# Enable, change, or remove App ID capabilities on a Bundle ID (Sign in with Apple, iCloud, Push Notifications, App Groups, Data Protection, ...)

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation. Responses are JSON:API: ids come from `data.id` / `data[].id`.

## Inputs

- `bundle_id` (optional): Bundle ID identifier (reverse-DNS, e.g. com.example.app). Looked up or registered in step 1 if omitted.
- `capability` (optional): Capability type in Apple's spelling: ICLOUD, APPLE_ID_AUTH (Sign in with Apple), DATA_PROTECTION, PUSH_NOTIFICATIONS, APP_GROUPS, ASSOCIATED_DOMAINS, APPLE_PAY, WALLET, GAME_CENTER, IN_APP_PURCHASE, HEALTHKIT, HOMEKIT, SIRIKIT, MAPS, NETWORK_EXTENSIONS, PERSONAL_VPN, SYSTEM_EXTENSION_INSTALL, USER_MANAGEMENT, ... (all 28 in get_tool_details bundleIdCapabilities_createInstance).

## Steps

1. Bundle ID <bundle_id>: find it with `bundleIds_getCollection` (query `filter[identifier]` = that identifier; `filter[name]` and `filter[platform]` = IOS | MAC_OS | UNIVERSAL also work) and record its id. If it does not exist, register it with `bundleIds_createInstance` (`_body` = { data: { type: 'bundleIds', attributes: { name, platform, identifier } } }) - live-verified: the name may not contain an underscore (409 'The attribute name is invalid'); hyphens and spaces are fine. Every capability of that bundle id has the id '<bundle id id>_<CAPABILITY_TYPE>'.
2. Read what the bundle id has now: `bundleIds_bundleIdCapabilities_getToManyRelated` with path id = the bundle id id, or `bundleIds_getCollection` with include=bundleIdCapabilities. Live-verified: a single capability cannot be read (GET on /v1/bundleIdCapabilities/{id} answers 403 - the resource allows CREATE, DELETE, UPDATE only) and the related endpoint rejects a `limit` parameter (400). Each entry is capabilityType plus settings (null for most).
3. Three kinds of capability - the settings decide whether the call really works (live-verified on IOS, MAC_OS and UNIVERSAL bundle ids; same result on all three). Create <capability> with `bundleIdCapabilities_createInstance`, `_body` = { data: { type: 'bundleIdCapabilities', attributes: { capabilityType: <capability>, settings? }, relationships: { bundleId: { data: { type: 'bundleIds', id } } } } }.
4. Kind A - no settings, 25 types (PUSH_NOTIFICATIONS, APP_GROUPS, ASSOCIATED_DOMAINS, APPLE_PAY, WALLET, GAME_CENTER, IN_APP_PURCHASE, HEALTHKIT, HOMEKIT, SIRIKIT, MAPS, NETWORK_EXTENSIONS, PERSONAL_VPN, SYSTEM_EXTENSION_INSTALL, USER_MANAGEMENT, AUTOFILL_CREDENTIAL_PROVIDER, ACCESS_WIFI_INFORMATION, NETWORK_CUSTOM_PROTOCOL, COREMEDIA_HLS_LOW_LATENCY, MULTIPATH, HOT_SPOT, NFC_TAG_READING, CLASSKIT, INTER_APP_AUDIO, WIRELESS_ACCESSORY_CONFIGURATION): send capabilityType alone. Creating one that already exists is harmless (201 again).
5. Kind B - settings required, the call fails without them. ICLOUD answers 409 'cannot have the CloudkitVersion null' unless settings = [{ key: 'ICLOUD_VERSION', options: [{ key: 'XCODE_6' }] }] (XCODE_5 is the other valid key; XCODE_8, XCODE_10 and DEFAULT are rejected). APPLE_ID_AUTH (Sign in with Apple) answers 409 'Please select at least one configuration for Sign In with Apple' unless settings = [{ key: 'APPLE_ID_AUTH_APP_CONSENT', options: [{ key: 'PRIMARY_APP_CONSENT' }] }] - the only valid key (NONE and SECONDARY_APP_CONSENT are rejected).
6. Kind C - the trap: DATA_PROTECTION without settings answers 201 like a success but nothing is stored (it never appears in the list, and PATCH / DELETE on it answer 404). Always send settings = [{ key: 'DATA_PROTECTION_PERMISSION_LEVEL', options: [{ key: 'COMPLETE_PROTECTION' }] }] (or PROTECTED_UNTIL_FIRST_USER_AUTH, or PROTECTED_UNLESS_OPEN) - then it is stored.
7. Shape of settings (live-verified): an array of { key, options: [{ key }] } - one selected option per setting. 'enabled' belongs to an option; an 'enabled' on the setting object is rejected as an unknown property. An option key outside the six valid ones is rejected with a 409 that lists them.
8. Never trust the create response alone (it echoes what was sent): read the capability list again (step 2) and check that the type is there with the settings you meant.
9. Change a setting: `bundleIdCapabilities_updateInstance` with path id = '<bundle id id>_<CAPABILITY_TYPE>' and `_body` = { data: { type: 'bundleIdCapabilities', id, attributes: { settings: [...] } } }. New options replace the old ones (single choice: of two options in one call only the last is stored). For ICLOUD_VERSION and DATA_PROTECTION_PERMISSION_LEVEL an option sent with enabled: false is ignored - the key still counts - so they cannot be cleared (settings [] answers 409).
10. Remove: `bundleIdCapabilities_deleteInstance` with path id = '<bundle id id>_<CAPABILITY_TYPE>'. Live-verified: all 28 types except IN_APP_PURCHASE and GAME_CENTER delete fine; IN_APP_PURCHASE and GAME_CENTER answer 403 'does not allow changes to the ... feature' - they stay on for good and go only when the bundle id is deleted. Sign in with Apple has a second way out: PATCH its only option with enabled: false removes the capability entirely (a following DELETE answers 404).
11. What this API cannot do (live-verified: there are no endpoints): App Group ids, iCloud containers and the Associated Domains list are not resources here, so APP_GROUPS, ICLOUD and ASSOCIATED_DOMAINS can only be switched on - create the groups, containers and domains in the developer portal (see portal-only-setup for everything else the API cannot create). `merchantIds_createInstance` and `passTypeIds_createInstance` exist but have no relationship to a bundle id, so APPLE_PAY and WALLET are switched on without a merchant id / pass type id. Existing provisioning profiles do not change by themselves after a capability change: create a new one (`profiles_createInstance`, see signing-cert-device-profile) - not verified here.

## Pitfalls

- ICLOUD and APPLE_ID_AUTH without settings fail with 409; DATA_PROTECTION without settings answers 201 and stores nothing. Always re-read the capability list before reporting success.
- A single capability cannot be read (403); read through `bundleIds_bundleIdCapabilities_getToManyRelated` (no `limit`) or `bundleIds_getCollection` with include=bundleIdCapabilities.
- 'enabled' is a property of an option, not of a setting; the setting object rejects unknown properties.
- Only six option keys exist - XCODE_5, XCODE_6, COMPLETE_PROTECTION, PROTECTED_UNTIL_FIRST_USER_AUTH, PROTECTED_UNLESS_OPEN, PRIMARY_APP_CONSENT - and each setting accepts only its own.
- IN_APP_PURCHASE and GAME_CENTER cannot be removed once added (403).
- A bundle id name with an underscore is rejected (409).
- All 28 types were accepted on the test account; an account without an agreement (Network Extensions, for example) may answer differently - not verified.
