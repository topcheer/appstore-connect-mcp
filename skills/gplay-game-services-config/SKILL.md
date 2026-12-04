---
name: gplay-game-services-config
description: "Use when the user wants to create or update achievements and leaderboards for Play Games Services, or reset a player's progress. Chains achievementConfigurations_* / leaderboardConfigurations_*; gamesManagement resets."
license: "MIT"
compatibility: "Requires the play-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "google-play-mcp"
---
# Configure Play Games Services achievements and leaderboards

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation; `_body` is the JSON body, `filePath` (or `_file`) uploads a file, collections page with `pageToken`/`token`, and dangerous operations need `confirm: true`. Responses are plain JSON: ids come from the body (editId, versionCode, reviewId...).

## Inputs

- `project` (required): Play Games Services project number (the 'parent' of the configurations).
- `player` (optional): Player id for resets / hide.

## Steps

1. Achievements: `achievementConfigurations_list` with parent=projects/<project>; create with `achievementConfigurations_insert` and `_body` { kind: 'gamesConfiguration#achievementConfiguration', token: '<id>', initialState: { kind: 'gamesConfiguration#initialAchievementState', achievementState: 'HIDDEN' }, achievementType: 'INCREMENTAL', stepsToUnlock: 10, formattedTotalSteps: '10' } and a `draft` with name/description/icon. `achievementConfigurations_update` / `achievementConfigurations_delete` edit it.
2. Leaderboards: `leaderboardConfigurations_list` / `leaderboardConfigurations_insert` with `_body` { token: '<id>', scoreOrder: 'LARGER_IS_BETTER', scoreMin: 0, scoreMax: 1000000, draft: { name, description, icon, sortRank } }; `leaderboardConfigurations_update` / `leaderboardConfigurations_delete`.
3. Player management (gamesManagement): `achievements_reset` (achievementId, playerId), `achievements_resetAllForAllPlayers`, `scores_reset`, `events_reset`, and `players_hide` / `players_unhide` to hide a player from leaderboards.

## Pitfalls

- Play Games Services must be linked to the app in Play Console (Grow > Play Games Services) before configurations take effect; these calls need the `games` scope.
- Changing a published configuration (not the draft) requires the 'Published' state - edit the draft then publish in the console.
- `achievements_resetAllForAllPlayers` and `scores_resetAllForAllPlayers` affect every player - dangerous on a live game.
