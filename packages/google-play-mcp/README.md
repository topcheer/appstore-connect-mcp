# @ggaiteam/google-play-mcp

MCP server for the **Google Play Developer API**: `androidpublisher` v3 (edits, tracks,
store listing, reviews, in-app products, subscriptions, orders), Play Developer
Reporting (vitals, crashes, ANRs, error reports), Play Games Services and Play
Integrity - 206 operations exposed as 4 MCP tools (`search_apis`,
`get_tool_details`, `call_api`, `list_categories`) plus 27 task recipes served as
prompts and Agent Skills. Same binary as the `play-mcp` Rust crate; this package
only downloads it.

```bash
npx -y @ggaiteam/google-play-mcp --check     # verify credentials against the real API
npx -y @ggaiteam/google-play-mcp            # stdio MCP server
MCP_DEMO=1 npx -y @ggaiteam/google-play-mcp # demo mode, no credentials needed
```

Claude Desktop / Cursor / VS Code:

```json
{ "mcpServers": { "google-play": {
    "command": "npx", "args": ["-y", "@ggaiteam/google-play-mcp"],
    "env": { "GOOGLE_PLAY_SERVICE_ACCOUNT_FILE": "/path/service-account.json" } } } }
```

Credentials: a Google Cloud **service account** JSON key with the Play Console
permissions below, or `GOOGLE_PLAY_ACCESS_TOKEN`. Optional: `GPLAY_UPLOAD_ROOTS`
(colon-separated directories uploads may come from), `GOOGLE_PLAY_DOWNLOAD_DIR`,
`GOOGLE_PLAY_SCOPES`, `GOOGLE_PLAY_QPM_<BUCKET>`, `MCP_TRANSPORT=http`, `MCP_PORT`.

The binary comes from this repo's GitHub Release (SHA-256 verified) during
`postinstall`; `PLAY_MCP_SKIP_DOWNLOAD=1` skips it, `PLAY_MCP_BIN` points at your
own build, `PLAY_MCP_VERSION` pins a tag. Platforms: macOS arm64/x86_64, Linux x86_64.
