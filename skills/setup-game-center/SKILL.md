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

1. The app gets a gameCenterDetail automatically once Game Center is enabled; read it with `apps_gameCenterDetail_getToOneRelated` (path id=<app_id>). Do NOT try to create it - 409 'already has a GameCenterDetail'.
2. `gameCenterGroups_createInstance` with attributes { referenceName } and relationships.app (live-verified OK). Record `groupId`.
3. Leaderboards: `gameCenterLeaderboards_createInstance` requires a gameCenterGroup (or gameCenterDetail/gameCenterLeaderboardSets) relationship; attributes { referenceName, scoreSubmitType, aggregationType, bestScoreFormatType ... } per get_tool_details. Live-verified rule: without one of those relationships the request is 409 RELATIONSHIP.REQUIRED.
4. Leaderboard sets: `gameCenterLeaderboardSets_createInstance` needs gameCenterGroup or gameCenterDetail; then link leaderboards with `gameCenterLeaderboardSets_gameCenterLeaderboards_createToManyRelationship`.
5. Achievements / activities / challenges: each requires gameCenterDetail OR gameCenterGroup; images (`gameCenterAchievementImages_createInstance` etc.) require a version or localization relationship. Add localizations before images.
6. Releases: there are no create operations for leaderboard/achievement versions in this API (they exist per Game Center app version); release per territory with `gameCenterLeaderboardReleases_createInstance` / `gameCenterAchievementReleases_createInstance` (relationships: leaderboard/achievement + gameCenterDetail + territory). Compatibility versions via `gameCenterEnabledVersions_*` (a version cannot list itself as compatible - 409).

## Pitfalls

- Most Game Center errors are 409 RELATIONSHIP.REQUIRED naming the accepted alternatives in the message itself (e.g. 'gameCenterDetail or gameCenterGroup') - read it, it tells you exactly which relationship to add.
- `No such game` on score/achievement submissions means the Game Center app version is not enabled/compatible for that build.
- matchmaking rule sets: minPlayers must be 2..16 (live-verified range).
