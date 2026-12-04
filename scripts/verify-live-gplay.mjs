#!/usr/bin/env node
/**
 * verify-live-gplay.mjs - Non-destructive live smoke for `play-mcp` (R-QA-2).
 *
 *   node scripts/verify-live-gplay.mjs --package <packageName> [--bin play-mcp]
 *        [--version-code 1041] [--developer 1234567890]
 *        [--out reports/live-verification-gplay.json] [--demo]
 *
 * Credentials come from the same environment as the server
 * (GOOGLE_PLAY_SERVICE_ACCOUNT_FILE / GOOGLE_PLAY_SERVICE_ACCOUNT_JSON /
 * GOOGLE_PLAY_ACCESS_TOKEN). With `--demo` the script runs the same calls with
 * MCP_DEMO=1 against the fixtures, which is how CI exercises it; the live run
 * needs a real service account with the Android Publisher and Play Developer
 * Reporting APIs enabled.
 *
 * Safety model: every call is a read or an empty edit. The edit opened at the
 * start is deleted at the end (never committed); tracks/listings are only
 * listed inside it; nothing is uploaded, no review is answered, no order
 * touched. `--force` is not implemented on purpose.
 *
 * Output: one JSON report with per-call status, latency, HTTP status and the
 * error text, so recipe steps can be diffed against real behaviour.
 */
import { spawn } from "node:child_process";
import { readFileSync, writeFileSync, mkdirSync, existsSync } from "node:fs";
import { parseArgs } from "node:util";
import { createInterface } from "node:readline";

const { values: args } = parseArgs({
  options: {
    package: { type: "string" },
    bin: { type: "string", default: process.env.PLAY_MCP_BIN || "rust/target/release/play-mcp" },
    out: { type: "string", default: "reports/live-verification-gplay.json" },
    demo: { type: "boolean", default: false },
    "version-code": { type: "string", default: "" },
    developer: { type: "string", default: "" },
  },
});
if (!args.package) {
  console.error("usage: verify-live-gplay.mjs --package <packageName> [--version-code N] [--developer ID] [--bin play-mcp] [--out file] [--demo]");
  process.exit(2);
}
if (!existsSync(args.bin)) {
  console.error(`play-mcp binary not found at ${args.bin} (cargo build --release --bin play-mcp, or pass --bin)`);
  process.exit(2);
}

// The exact operation sequence of the release recipe, read-only parts only.
const READS = [
  { name: "playdeveloperreporting_apps_search", arguments: { pageSize: 10 } },
  { name: "reviews_list", arguments: { maxResults: 5 }, pkg: true, optional: true },
  { name: "monetization_subscriptions_list", arguments: { pageSize: 5 }, pkg: true, optional: true },
  { name: "monetization_onetimeproducts_list", arguments: { pageSize: 5 }, pkg: true, optional: true },
  { name: "purchases_voidedpurchases_list", arguments: { maxResults: 5 }, pkg: true, optional: true },
  { name: "playdeveloperreporting_vitals_crashrate_get", arguments: { name: `apps/${args.package}/crashRateMetricSet` }, optional: true },
  { name: "playdeveloperreporting_anomalies_list", arguments: { parent: `apps/${args.package}`, pageSize: 5 }, optional: true },
  ...(args.versionCode ? [{ name: "generatedapks_list", arguments: { versionCode: args.versionCode }, pkg: true, optional: true }] : []),
  ...(args.developer ? [{ name: "users_list", arguments: { parent: `developers/${args.developer}`, pageSize: 10 }, optional: true }] : []),
];
const TRACK = "production";

const child = spawn(args.bin, [], {
  env: { ...process.env, ...(args.demo ? { MCP_DEMO: "1" } : {}) },
  stdio: ["pipe", "pipe", "inherit"],
});
const pending = new Map();
let nextId = 1;
const lines = createInterface({ input: child.stdout });
lines.on("line", (line) => {
  let msg;
  try {
    msg = JSON.parse(line);
  } catch {
    return;
  }
  const waiter = pending.get(msg.id);
  if (waiter) {
    pending.delete(msg.id);
    waiter(msg);
  }
});
function rpc(method, params) {
  const id = nextId++;
  return new Promise((resolve) => {
    pending.set(id, resolve);
    child.stdin.write(JSON.stringify({ jsonrpc: "2.0", id, method, params }) + "\n");
  });
}
async function call(name, arguments_) {
  const started = Date.now();
  const resp = await rpc("tools/call", { name: "call_api", arguments: { name, arguments: arguments_ } });
  const text = resp?.result?.content?.[0]?.text ?? JSON.stringify(resp?.error ?? resp);
  const isError = resp?.result?.isError === true || !!resp?.error;
  return { name, ok: !isError, ms: Date.now() - started, text: text.slice(0, 2000) };
}

const report = {
  generatedAt: new Date().toISOString(),
  mode: args.demo ? "demo" : "live",
  package: args.package,
  binary: args.bin,
  calls: [],
};
const record = (r) => {
  report.calls.push(r);
  console.log(`${r.ok ? "ok  " : "FAIL"} ${String(r.ms).padStart(5)} ms  ${r.name}${r.optional ? " (optional)" : ""}`);
};

const init = await rpc("initialize", { protocolVersion: "2025-06-18", capabilities: {} });
child.stdin.write(JSON.stringify({ jsonrpc: "2.0", method: "notifications/initialized" }) + "\n");
report.server = init?.result?.serverInfo ?? null;
report.instructionsChars = (init?.result?.instructions ?? "").length;
const tools = await rpc("tools/list", {});
report.tools = (tools?.result?.tools ?? []).map((t) => t.name);

const pkg = { packageName: args.package };
const insert = await call("edits_insert", pkg);
record(insert);
const editId = insert.ok ? (JSON.parse(insert.text).id ?? "") : "";
if (editId) {
  const withEdit = { ...pkg, editId };
  for (const [name, arguments_] of [
    ["edits_tracks_list", withEdit],
    ["edits_listings_list", withEdit],
    ["edits_countryavailability_get", { ...withEdit, track: TRACK }],
    ["edits_validate", withEdit],
  ]) {
    record(await call(name, arguments_));
  }
  record(await call("edits_delete", withEdit));
}
for (const { name, arguments: arguments_, optional, pkg: pkgScoped } of READS) {
  const a = pkgScoped ? { ...pkg, ...arguments_ } : arguments_;
  record({ ...(await call(name, a)), optional });
}
child.kill();

report.summary = {
  total: report.calls.length,
  passed: report.calls.filter((c) => c.ok).length,
  failedRequired: report.calls.filter((c) => !c.ok && !c.optional).length,
};
mkdirSync(args.out.replace(/\/[^/]+$/, ""), { recursive: true });
writeFileSync(args.out, JSON.stringify(report, null, 2));
console.log(`\n${report.summary.passed}/${report.summary.total} calls ok (${report.summary.failedRequired} required failures) -> ${args.out}`);
process.exit(report.summary.failedRequired ? 1 : 0);
