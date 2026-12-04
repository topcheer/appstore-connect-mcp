#!/usr/bin/env node
/**
 * google-play-mcp - launcher for the Rust `play-mcp` binary.
 *
 * Resolution order:
 *   1. PLAY_MCP_BIN (absolute path to a binary you built yourself)
 *   2. the binary downloaded by postinstall into bin/play-mcp
 *   3. `play-mcp` on PATH (cargo install / install.sh BIN=play-mcp)
 *
 * Everything on the command line and in the environment is passed through
 * unchanged (MCP_DEMO=1 for demo mode, GOOGLE_PLAY_SERVICE_ACCOUNT_FILE, ...).
 */
import { spawnSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const bundled = join(here, "play-mcp");
const pkg = JSON.parse(readFileSync(join(here, "..", "package.json"), "utf8"));

function candidates() {
  const list = [];
  if (process.env.PLAY_MCP_BIN) list.push(process.env.PLAY_MCP_BIN);
  if (existsSync(bundled)) list.push(bundled);
  list.push("play-mcp");
  return list;
}

let lastError;
for (const bin of candidates()) {
  const result = spawnSync(bin, process.argv.slice(2), { stdio: "inherit", env: process.env });
  if (result.error && result.error.code === "ENOENT") {
    lastError = result.error;
    continue;
  }
  process.exit(result.status ?? 1);
}
console.error(
  `google-play-mcp ${pkg.version}: no play-mcp binary found (${lastError?.message ?? "not installed"}).\n` +
    "  npm run install:binary          # download the prebuilt release binary\n" +
    "  PLAY_MCP_BIN=/path/to/play-mcp  # use your own build (cd rust && cargo build --release --bin play-mcp)",
);
process.exit(127);
