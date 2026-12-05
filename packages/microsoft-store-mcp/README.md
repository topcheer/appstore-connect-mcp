# @ggaiteam/microsoft-store-mcp

MCP server for the **Microsoft Store submission API** (Partner Center,
`manage.devcenter.microsoft.com/v1.0/my`): apps, app submissions (create from
the published one, upload the package ZIP, update, commit, poll), gradual
rollout, package flights and add-ons - 32 operations exposed as 4 MCP tools
(`search_apis`, `get_tool_details`, `call_api`, `list_categories`) plus 6 task
recipes served as prompts and Agent Skills. Same binary as the `msstore-mcp`
Rust crate; this package only downloads it.

```bash
npx -y @ggaiteam/microsoft-store-mcp --check     # verify credentials against the real API
npx -y @ggaiteam/microsoft-store-mcp            # stdio MCP server
MCP_DEMO=1 npx -y @ggaiteam/microsoft-store-mcp # demo mode, no credentials needed
```

Claude Desktop / Cursor / VS Code:

```json
{ "mcpServers": { "microsoft-store": {
    "command": "npx", "args": ["-y", "@ggaiteam/microsoft-store-mcp"],
    "env": { "MICROSOFT_STORE_TENANT_ID": "...", "MICROSOFT_STORE_CLIENT_ID": "...",
             "MICROSOFT_STORE_CLIENT_SECRET": "..." } } } }
```

Credentials: an **Azure AD application** associated with the Partner Center
account (Account settings > User management > Add Azure AD application) with the
Store submission API permission, given by `MICROSOFT_STORE_TENANT_ID`,
`MICROSOFT_STORE_CLIENT_ID` and `MICROSOFT_STORE_CLIENT_SECRET`, or a
pre-minted `MICROSOFT_STORE_ACCESS_TOKEN`. Optional: `MSSTORE_UPLOAD_ROOTS`
(colon-separated directories package archives may come from), `MCP_TRANSPORT=http`,
`MCP_PORT`.

The binary comes from this repo's GitHub Release (SHA-256 verified) during
`postinstall`; `MSSTORE_MCP_SKIP_DOWNLOAD=1` skips it, `MSSTORE_MCP_BIN` points at your
own build, `MSSTORE_MCP_VERSION` pins a tag. Platforms: macOS arm64/x86_64, Linux x86_64.
