---
name: setup-game-center
description: "Use when the user wants to enable Game Center, create a group, leaderboards, leaderboard sets, achievements, activities or challenges."
license: "MIT"
compatibility: "Requires the appstore-connect-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "appstore-connect-mcp"
---
# Set up Game Center (groups, leaderboards, achievements)

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation. Responses are JSON:API: ids come from `data.id` / `data[].id`.

## Inputs

- `app_id` (required): App resource id.

## Steps

1. The app gets a gameCenterDetail automatically once Game Center is enabled; read it with `apps_gameCenterDetail_getToOneRelated` (path id=<app_id>). `gameCenterDetails_createInstance` (relationships.app, attributes.challengeEnabled) exists but answers 409 'already has a GameCenterDetail' once the app has one - which is always the case with Game Center on - so read it instead.
2. `gameCenterGroups_createInstance` with attributes { referenceName } - the create request has NO relationships (no relationships.app). Then attach the app's detail to the group: `gameCenterDetails_updateInstance` (path id=gameCenterDetailId) with relationships.gameCenterGroup = { data: { type: 'gameCenterGroups', id: groupId } }. Record `groupId`.
3. Leaderboards: `gameCenterLeaderboards_createInstance` requires a gameCenterGroup (or gameCenterDetail / gameCenterLeaderboardSets) relationship - live-verified rule: without one the request is 409 RELATIONSHIP.REQUIRED - and attributes { referenceName, vendorIdentifier, submissionType: BEST_SCORE | MOST_RECENT_SCORE, scoreSortType: ASC | DESC, defaultFormatter: INTEGER | ... } (all five required; optional scoreRangeStart / scoreRangeEnd, recurrenceStartDate / recurrenceDuration / recurrenceRule, visibility SHOW_FOR_ALL | HIDE_FOR_ALL). The older attribute names scoreSubmitType / aggregationType / bestScoreFormatType do not exist in the spec.
4. Leaderboard sets: `gameCenterLeaderboardSets_createInstance` with attributes { referenceName, vendorIdentifier } (both required) and a gameCenterGroup or gameCenterDetail relationship; then link leaderboards with `gameCenterLeaderboardSets_gameCenterLeaderboards_createToManyRelationship`.
5. Achievements / activities / challenges: each requires gameCenterDetail OR gameCenterGroup. Required attributes - achievements (`gameCenterAchievements_createInstance`): referenceName, vendorIdentifier, points, showBeforeEarned, repeatable; activities (`gameCenterActivities_createInstance`): referenceName, vendorIdentifier (optional playStyle ASYNCHRONOUS | SYNCHRONOUS, minimumPlayersCount, maximumPlayersCount, supportsPartyCode, properties); challenges (`gameCenterChallenges_createInstance`): referenceName, vendorIdentifier, challengeType LEADERBOARD (relationship leaderboard or leaderboardV2). Images (`gameCenterAchievementImages_createInstance` etc.) require fileSize, fileName and a version or localization relationship. Add localizations before images.
6. Versions and releases: leaderboard / achievement / set VERSIONS are created through the v2 endpoints - `gameCenterLeaderboardVersionsV2_createInstance` (relationships.leaderboard, required before a /v2 leaderboard create, which itself requires relationships.versions), `gameCenterAchievementVersionsV2_createInstance` (relationships.achievement), `gameCenterLeaderboardSetVersionsV2_createInstance` (relationships.leaderboardSet); activity / challenge versions: `gameCenterActivityVersions_createInstance` (relationships.activity) / `gameCenterChallengeVersions_createInstance` (relationships.challenge). Releases: `gameCenterLeaderboardReleases_createInstance` / `gameCenterAchievementReleases_createInstance` with relationships { gameCenterLeaderboard | gameCenterAchievement, gameCenterDetail } (both required; attributes.live is read-only, a release is per gameCenterDetail, not per territory); activity / challenge version releases: `gameCenterActivityVersionReleases_createInstance` / `gameCenterChallengeVersionReleases_createInstance`. Enable Game Center for an app version: `gameCenterAppVersions_createInstance` with relationships.appStoreVersion, then `gameCenterAppVersions_updateInstance` attributes.enabled = true; compatible versions via `gameCenterAppVersions_compatibilityVersions_createToManyRelationship` (`gameCenterEnabledVersions_*` only lists what Apple enabled per platform; a version cannot list itself as compatible - 409).
7. Moderation (API 4.6.1): list blocked players with `gameCenterDetails_blockedPlayers_getToManyRelated`; block / unblock with `gameCenterDetailPlayers_updateInstance` attributes.blocked (optionally bundleId); list a v2 leaderboard's score moderations with `gameCenterLeaderboardsV2_gameCenterScoreModerations_getToManyRelated` and block a score with `gameCenterScoreModerations_updateInstance` attributes.blocked.

## Pitfalls

- Most Game Center errors are 409 RELATIONSHIP.REQUIRED naming the accepted alternatives in the message itself (e.g. 'gameCenterDetail or gameCenterGroup') - read it, it tells you exactly which relationship to add.
- `No such game` on score/achievement submissions means the Game Center app version is not enabled/compatible for that build - fix with a gameCenterAppVersion linked to the appStoreVersion and enabled=true (step 6; live-verified 2026-12-19 on a first build).
- matchmaking rule sets: minPlayers must be 2..16 (live-verified range).
