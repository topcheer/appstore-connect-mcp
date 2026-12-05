#!/usr/bin/env node
/**
 * microsoft-store-mcp - launcher for the Rust `msstore-mcp` binary.
 *
 * Resolution order:
 *   1. MSSTORE_MCP_BIN (absolute path to a binary you built yourself)
 *   2. the binary downloaded by postinstall into bin/msstore-mcp
 *   3. `msstore-mcp` on PATH (cargo install / install.sh BIN=msstore-mcp)
 *
 * Everything on the command line and in the environment is passed through
 * unchanged (MCP_DEMO=1 for demo mode, MICROSOFT_STORE_TENANT_ID, ...).
 */
import { spawnSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const bundled = join(here, "msstore-mcp");
const pkg = JSON.parse(readFileSync(join(here, "..", "package.json"), "utf8"));

function candidates() {
  const list = [];
  if (process.env.MSSTORE_MCP_BIN) list.push(process.env.MSSTORE_MCP_BIN);
  if (existsSync(bundled)) list.push(bundled);
  list.push("msstore-mcp");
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
  `microsoft-store-mcp ${pkg.version}: no msstore-mcp binary found (${lastError?.message ?? "not installed"}).\n` +
    "  npm run install:binary          # download the prebuilt release binary\n" +
    "  MSSTORE_MCP_BIN=/path/to/msstore-mcp  # use your own build (cd rust && cargo build --release --bin msstore-mcp)",
);
process.exit(127);
