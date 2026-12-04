#!/usr/bin/env node
/**
 * postinstall.mjs - download the prebuilt `play-mcp` binary for this platform
 * from the latest GitHub release of topcheer/appstore-connect-mcp and verify
 * its SHA-256. Mirrors install.sh (BIN=play-mcp).
 *
 *   node scripts/postinstall.mjs [--download] [--version v1.3.0]
 *
 * Env: PLAY_MCP_VERSION (tag), PLAY_MCP_SKIP_DOWNLOAD=1 to skip (CI),
 * PLAY_MCP_MIRROR (base URL replacing the GitHub download root).
 */
import { createWriteStream, existsSync, mkdirSync, renameSync, chmodSync, readFileSync } from "node:fs";
import { parseArgs } from "node:util";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { createHash } from "node:crypto";
import { gunzipSync } from "node:zlib";

const { values: args } = parseArgs({
  options: {
    download: { type: "boolean", default: false },
    version: { type: "string", default: process.env.PLAY_MCP_VERSION || "" },
  },
});

const REPO = "topcheer/appstore-connect-mcp";
const MIRROR = process.env.PLAY_MCP_MIRROR || `https://github.com/${REPO}/releases/download`;
const here = dirname(fileURLToPath(import.meta.url));
const binDir = join(here, "..", "bin");
const target = join(binDir, "play-mcp");

if (process.env.PLAY_MCP_SKIP_DOWNLOAD === "1") {
  console.log("google-play-mcp: PLAY_MCP_SKIP_DOWNLOAD=1, not downloading the binary (set PLAY_MCP_BIN or run npm run install:binary later).");
  process.exit(0);
}

function platformAsset() {
  const os = process.platform === "darwin" ? "darwin" : process.platform === "linux" ? "linux" : null;
  const arch = process.arch === "arm64" ? "arm64" : process.arch === "x64" ? "x86_64" : null;
  if (!os || !arch) {
    throw new Error(`no prebuilt play-mcp for ${process.platform}/${process.arch}; build it with: cd rust && cargo build --release --bin play-mcp`);
  }
  return `play-mcp-${os}-${arch}`;
}

async function resolveVersion() {
  if (args.version) return args.version;
  const res = await fetch(`https://api.github.com/repos/${REPO}/releases/latest`, { headers: { "user-agent": "google-play-mcp-npm" } });
  if (!res.ok) throw new Error(`could not resolve the latest release (HTTP ${res.status}); pass --version vX.Y.Z`);
  const tag = (await res.json()).tag_name;
  if (!tag) throw new Error("latest release has no tag_name; pass --version vX.Y.Z");
  return tag;
}

async function fetchBinary(url) {
  const res = await fetch(url, { redirect: "follow", headers: { "user-agent": "google-play-mcp-npm" } });
  if (!res.ok) throw new Error(`download failed: HTTP ${res.status} for ${url}`);
  return Buffer.from(await res.arrayBuffer());
}

function extractTarGz(buffer) {
  // The release assets are `tar czf <asset>.tar.gz play-mcp`: one entry at the root.
  // gunzip + a minimal tar reader (ustar) avoids a dependency on tar.
  const tar = gunzipSync(buffer);
  for (let off = 0; off + 512 <= tar.length; ) {
    const name = tar.subarray(off, off + 100).toString().replace(/\0.*$/s, "");
    if (!name) break;
    const size = parseInt(tar.subarray(off + 124, off + 136).toString().replace(/\0.*$/s, "").trim(), 8) || 0;
    const type = tar[off + 156];
    if (name === "play-mcp" && (type === 0 || type === 48)) {
      return Buffer.from(tar.subarray(off + 512, off + 512 + size));
    }
    off += 512 + Math.ceil(size / 512) * 512;
  }
  throw new Error("play-mcp entry not found in the release archive");
}

export async function install() {
  const asset = platformAsset();
  const version = await resolveVersion();
  const base = `${MIRROR}/${version}/${asset}.tar.gz`;
  if (!args.download) {
    console.log(`google-play-mcp: would download ${base}`);
    return;
  }
  console.log(`google-play-mcp: downloading ${base}`);
  const archive = await fetchBinary(base);
  const expectedLine = (await fetchBinary(`${base}.sha256`)).toString("utf8").trim().split(/\s+/)[0];
  const actual = createHash("sha256").update(archive).digest("hex");
  if (expectedLine && expectedLine !== actual) {
    throw new Error(`checksum mismatch for ${asset}: expected ${expectedLine}, got ${actual}`);
  }
  const binary = extractTarGz(archive);
  mkdirSync(binDir, { recursive: true });
  const tmp = `${target}.tmp`;
  createWriteStream(tmp).end(binary, () => {
    chmodSync(tmp, 0o755);
    renameSync(tmp, target);
    console.log(`google-play-mcp: installed ${target} (${version})`);
  });
}

// Run when executed directly (postinstall); importable for tests otherwise.
if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  install().catch((e) => {
    console.error(`google-play-mcp: ${e.message}`);
    process.exit(1);
  });
}
