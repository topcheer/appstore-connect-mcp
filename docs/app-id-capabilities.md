# App ID capabilities through the API: the rules that are not in the spec

Apple's OpenAPI spec for `bundleIdCapabilities` carries no field descriptions, and the
developer portal documentation does not describe the API either. The rules below were
established by running every capability type against the live App Store Connect API on
throwaway bundle IDs (IOS, MAC_OS, UNIVERSAL), reading the stored state back after every
call, and deleting the bundle IDs afterwards. They are the basis of the
`enable-app-capability` recipe (MCP prompt + Agent Skill) and of the `bundleIdCapabilities`
line in the server instructions.

Verified 2026-12-13/14 with a team account that has a paid Apple Developer Program agreement.

## 1. Settings are not optional for three capabilities

| capabilityType | create without `settings` | `settings` to send |
|---|---|---|
| `ICLOUD` | 409 `ENTITY_ERROR.ATTRIBUTE.INVALID` "The identifier '<id>' cannot have the CloudkitVersion 'null'." | `[{ "key": "ICLOUD_VERSION", "options": [{ "key": "XCODE_6" }] }]` (`XCODE_5` also valid) |
| `APPLE_ID_AUTH` (Sign in with Apple) | 409 "Please select at least one configuration for Sign In with Apple." | `[{ "key": "APPLE_ID_AUTH_APP_CONSENT", "options": [{ "key": "PRIMARY_APP_CONSENT" }] }]` |
| `DATA_PROTECTION` | **201 Created - but nothing is stored** | `[{ "key": "DATA_PROTECTION_PERMISSION_LEVEL", "options": [{ "key": "COMPLETE_PROTECTION" }] }]` (or `PROTECTED_UNTIL_FIRST_USER_AUTH`, `PROTECTED_UNLESS_OPEN`) |
| the other 25 types | 201, stored | none |

`DATA_PROTECTION` is the dangerous one: the create call answers 201 and echoes what was sent,
but the capability never appears in the bundle ID's list, and a later PATCH / DELETE on
`<bundleId>_DATA_PROTECTION` answers 404. Same on all three platforms.

The 25 types that need no settings: `PUSH_NOTIFICATIONS`, `APP_GROUPS`, `ASSOCIATED_DOMAINS`,
`APPLE_PAY`, `WALLET`, `GAME_CENTER`, `IN_APP_PURCHASE`, `HEALTHKIT`, `HOMEKIT`, `SIRIKIT`,
`MAPS`, `NETWORK_EXTENSIONS`, `PERSONAL_VPN`, `SYSTEM_EXTENSION_INSTALL`, `USER_MANAGEMENT`,
`AUTOFILL_CREDENTIAL_PROVIDER`, `ACCESS_WIFI_INFORMATION`, `NETWORK_CUSTOM_PROTOCOL`,
`COREMEDIA_HLS_LOW_LATENCY`, `MULTIPATH`, `HOT_SPOT`, `NFC_TAG_READING`, `CLASSKIT`,
`INTER_APP_AUDIO`, `WIRELESS_ACCESSORY_CONFIGURATION`. Creating one of them a second time is
harmless (201 again).

## 2. The shape of `settings`

`settings` is an array of `{ "key": ..., "options": [{ "key": ... }] }`. Each setting has
exactly one key and a closed set of option keys:

| setting key | valid option keys |
|---|---|
| `ICLOUD_VERSION` | `XCODE_5`, `XCODE_6` |
| `DATA_PROTECTION_PERMISSION_LEVEL` | `COMPLETE_PROTECTION`, `PROTECTED_UNTIL_FIRST_USER_AUTH`, `PROTECTED_UNLESS_OPEN` |
| `APPLE_ID_AUTH_APP_CONSENT` | `PRIMARY_APP_CONSENT` |

- Anything else is rejected: 409 `ENTITY_ERROR.ATTRIBUTE.TYPE` "'XCODE_8' is not a valid value
  for the attribute 'settings/0/options/0/key'" - `XCODE_8`, `XCODE_10`, `DEFAULT`, `NONE` and
  `SECONDARY_APP_CONSENT` were all rejected.
- `enabled` is a property of an **option**. `enabled` on the setting object: 409 "The attribute
  'settings/0' contains additional unknown property 'enabled'".
- An empty options array is rejected: 409 "There are no options selected for setting -
  'APPLE_ID_AUTH_APP_CONSENT'. At least 1 option ..." (for iCloud the CloudkitVersion message).

## 3. Reading

- A single capability cannot be read: `GET /v1/bundleIdCapabilities/{id}` answers 403 "The
  resource 'bundleIdCapabilities' does not allow 'GET_INSTANCE'. Allowed operations are:
  CREATE, DELETE, UPDATE".
- Read the whole list with `bundleIds_bundleIdCapabilities_getToManyRelated` (a `limit` query
  parameter is rejected with 400 although the catalog lists it as optional) or with
  `bundleIds_getCollection` + `include=bundleIdCapabilities`.
- Create and PATCH responses echo the request, so they prove nothing. Read back.

## 4. Updating

- `bundleIdCapabilities_updateInstance`, path id = `<bundleId id>_<CAPABILITY_TYPE>`;
  `attributes.settings` replaces the settings.
- Single choice: PATCH with two options stores only the last one (`XCODE_5` + `XCODE_6` ends
  up as `XCODE_6`).
- `enabled: false` on an option: `ICLOUD` and `DATA_PROTECTION` ignore it (the option is still
  stored); `APPLE_ID_AUTH` obeys it and the whole capability disappears (a following DELETE
  answers 404).
- The 25 settings-less capabilities have nothing to update.

## 5. Removing

- `bundleIdCapabilities_deleteInstance` works for 25 types (`ICLOUD` and `APPLE_ID_AUTH`
  included).
- `IN_APP_PURCHASE` and `GAME_CENTER`: 403 `FORBIDDEN_ERROR` "... AppId '<id>' does not allow
  changes to the 'In-App Purchase' feature." (same wording for `'GAME_CENTER'`). They are on by
  default and cannot be removed; they go only with the bundle ID.
- That message says "UNIVERSAL AppId" even for an IOS bundle ID - ignore the word.

## 6. What this API cannot do

- `APP_GROUPS`, `ICLOUD` and `ASSOCIATED_DOMAINS` can only be switched on. App Group IDs,
  iCloud containers and the associated-domain list are not resources in this API; create them
  in the developer portal (Identifiers).
- `merchantIds_createInstance` / `passTypeIds_createInstance` exist, but there is no
  relationship between a bundle ID and a merchant ID / pass type ID: `APPLE_PAY` and `WALLET`
  are switched on without one.

The complete list of resources the API cannot create, with the place to do it instead, is the
`portal-only-setup` recipe - see `docs/portal-only-resources.md`.

## 7. Bundle IDs

- The name may not contain an underscore: 409 "The attribute 'name' is invalid" (a hyphen or a
  space is fine).
- A capability id is always `<bundleId id>_<CAPABILITY_TYPE>`.

## Not verified

- Accounts without the related agreement (Network Extensions, for example) may answer
  differently. All 28 types were accepted on the test account.
- Whether existing provisioning profiles keep working after a capability change: portal
  behaviour (profiles are marked for regeneration), not measured here.
- The effect on the Xcode entitlements file.

## Method

Three passes of throwaway scripts (`/tmp/e2e/asc-capabilities-experiment*.mjs`, not in the
repo; logs `capcheck*-report.json`, 231 logged calls). "Really stored" always means the bundle
ID's capability list read after the call, never the write response.

1. IOS + UNIVERSAL: all 28 types created without settings; the three special ones then with
   settings; invalid option keys; `enabled` on the setting; delete.
2. MAC_OS (+ the bundle ID name rule): create / PATCH / read back for `ICLOUD`,
   `DATA_PROTECTION`, `APPLE_ID_AUTH`; two options in one PATCH; `enabled: false` on an option;
   delete.
3. IOS + UNIVERSAL: empty options array on `APPLE_ID_AUTH`; `enabled: false` on its option;
   delete.

A real app on the same account (`dev.pocketgopher.app`) carries the same shape in production:
`APPLE_ID_AUTH` with `APPLE_ID_AUTH_APP_CONSENT` / `PRIMARY_APP_CONSENT`.
