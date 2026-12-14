#!/usr/bin/env node
/**
 * build-skills.mjs - Single source of truth pipeline for task knowledge.
 *
 *   src/recipes.json ──┬─► rust/recipes.json          (Rust crate embeds it)
 *                      ├─► skills/<id>/SKILL.md       (Agent Skills format, agentskills.io)
 *                      └─► validation                 (every op name must exist in tools.json)
 *
 * Fails (exit 1) if a recipe references an operation that is not in the
 * catalog, so stale recipes can never ship.
 */
import { readFileSync, writeFileSync, mkdirSync, rmSync, existsSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const knowledge = JSON.parse(readFileSync(join(root, "src/recipes.json"), "utf-8"));
const tools = JSON.parse(readFileSync(join(root, "src/tools.json"), "utf-8"));
const names = new Set(tools.tools.map((t) => t.name));

// Google Play knowledge (specs/google-play-hub): same schema, validated against
// the Google catalog, exported as skills/gplay-<id>/SKILL.md.
const gplayPath = join(root, "src/gplay-recipes.json");
const gplay = existsSync(gplayPath) ? JSON.parse(readFileSync(gplayPath, "utf-8")) : null;
const gplayTools = JSON.parse(readFileSync(join(root, "rust/gplay-tools.json"), "utf-8"));
const gplayNames = new Set(gplayTools.tools.map((t) => t.name));

// Microsoft Store knowledge (src/msstore-recipes.json): same schema, validated
// against the curated catalog rust/msstore-tools.json, mirrored to rust/ and
// exported as skills/<id>/SKILL.md.
const msstorePath = join(root, "src/msstore-recipes.json");
const msstore = existsSync(msstorePath) ? JSON.parse(readFileSync(msstorePath, "utf-8")) : null;
const msstoreNames = new Set(JSON.parse(readFileSync(join(root, "rust/msstore-tools.json"), "utf-8")).tools.map((t) => t.name));

// ── 1. Validate operation names referenced in recipes ──────────────────────
// An operation name looks like `resource_action` in backticks, e.g.
// `apps_getCollection`. Relationship placeholders like {data:...} are skipped.
const OP_RE = /`([a-z][A-Za-z0-9]*_[a-z][A-Za-z0-9]*)`/g;
const bad = [];
for (const r of knowledge.recipes) {
  const text = [...r.steps, ...r.pitfalls].join("\n");
  for (const m of text.matchAll(OP_RE)) {
    if (!names.has(m[1])) bad.push(`${r.id}: ${m[1]}`);
  }
}
for (const [phrase, ops] of Object.entries(knowledge.phrases ?? {})) {
  for (const op of ops) if (!names.has(op)) bad.push(`phrase "${phrase}": ${op}`);
}
if (bad.length) {
  console.error("build-skills: unknown operation names in recipes:\n  " + bad.join("\n  "));
  process.exit(1);
}

// ── 1b. Validate `fields[<type>]=a,b,c` lists in recipes against the catalog ─
// Apple answers 400 PARAMETER_ERROR.INVALID for any field the resource does not
// expose. Valid names = the fields[<type>] enum on operations (schema.items.enum)
// plus attribute/relationship names from resourceSchemas.
const validFields = new Map();
for (const t of tools.tools) {
  for (const q of t.queryParams ?? []) {
    const m = /^fields\[(.+)\]$/.exec(q.name);
    if (!m) continue;
    if (!validFields.has(m[1])) validFields.set(m[1], new Set());
    for (const n of q.schema?.items?.enum ?? []) validFields.get(m[1]).add(n);
  }
}
for (const rs of Object.values(tools.resourceSchemas ?? {})) {
  const key = rs.resourceType;
  if (!key) continue;
  if (!validFields.has(key)) validFields.set(key, new Set());
  const s = validFields.get(key);
  for (const n of Object.keys(rs.attributes?.properties ?? {})) s.add(n);
  for (const n of Object.keys(rs.relationships?.properties ?? {})) s.add(n);
}
const badFields = [];
for (const r of knowledge.recipes) {
  const text = [...r.steps, ...r.pitfalls].join("\n");
  for (const m of text.matchAll(/fields\[([^\]=]+)\]=([A-Za-z0-9_,]+)/g)) {
    const allowed = validFields.get(m[1]);
    if (!allowed) { badFields.push(`${r.id}: fields[${m[1]}] - unknown resource type`); continue; }
    for (const f of m[2].split(",").filter(Boolean)) if (!allowed.has(f)) badFields.push(`${r.id}: fields[${m[1]}] has '${f}' (not a field of ${m[1]})`);
  }
}
if (badFields.length) {
  console.error("build-skills: invalid field names in recipes (Apple would return 400):\n  " + badFields.join("\n  "));
  process.exit(1);
}

// ── 2. Mirror into the Rust crate ──────────────────────────────────────────
// The Rust crate embeds rust/recipes.json (knowledge.rs), so an edit in src/ is
// invisible to the Rust server until this file is rewritten. (This write was
// dropped on 2026-12-04 and went unnoticed because src/recipes.json did not
// change until 2026-12-14; keep it right after validation.)
writeFileSync(join(root, "rust/recipes.json"), JSON.stringify(knowledge, null, 2) + "\n");

if (gplay) {
  // Same validation for the Google recipes: every backticked op and phrase op
  // must exist in rust/gplay-tools.json.
  const badG = [];
  for (const r of gplay.recipes) {
    const text = [...r.steps, ...r.pitfalls].join("\n");
    for (const m of text.matchAll(OP_RE)) if (!gplayNames.has(m[1])) badG.push(`${r.id}: ${m[1]}`);
  }
  for (const [phrase, ops] of Object.entries(gplay.phrases ?? {})) {
    for (const op of ops) if (!gplayNames.has(op)) badG.push(`phrase "${phrase}": ${op}`);
  }
  if (badG.length) {
    console.error("build-skills: unknown operation names in gplay recipes:\n  " + badG.join("\n  "));
    process.exit(1);
  }
  writeFileSync(join(root, "rust/gplay-recipes.json"), JSON.stringify(gplay, null, 2) + "\n");
}

if (msstore) {
  const badM = [];
  for (const r of msstore.recipes) {
    const text = [...r.steps, ...r.pitfalls].join("\n");
    for (const m of text.matchAll(OP_RE)) if (!msstoreNames.has(m[1])) badM.push(`${r.id}: ${m[1]}`);
  }
  for (const [phrase, ops] of Object.entries(msstore.phrases ?? {})) {
    for (const op of ops) if (!msstoreNames.has(op)) badM.push(`phrase "${phrase}": ${op}`);
  }
  if (badM.length) {
    console.error("build-skills: unknown operation names in msstore recipes:\n  " + badM.join("\n  "));
    process.exit(1);
  }
  writeFileSync(join(root, "rust/msstore-recipes.json"), JSON.stringify(msstore, null, 2) + "\n");
}

// ── 3. Export Agent Skills (SKILL.md) ──────────────────────────────────────
const skillsDir = join(root, "skills");
rmSync(skillsDir, { recursive: true, force: true });

/** One SKILL.md per recipe (Apple and Google share the format). */
function writeSkill(r, { source, server, catalog }) {
  const dir = join(skillsDir, r.id);
  mkdirSync(dir, { recursive: true });
  const fm = [
    "---",
    `name: ${r.id}`,
    `description: ${JSON.stringify(r.description)}`,
    'license: "MIT"',
    `compatibility: "Requires the ${server} MCP server (search_apis, get_tool_details, call_api)."`,
    "metadata:",
    `  source: "${source}"`,
    "---",
  ];
  const intro =
    "Every operation below is called through the MCP tool `call_api` with `name` = the operation name. " +
    (catalog === "google-play"
      ? "Call `get_tool_details(name)` before the first POST/PATCH of each operation; `_body` is the JSON body, `filePath` (or `_file`) uploads a file, collections page with `pageToken`/`token`, and dangerous operations need `confirm: true`. Responses are plain JSON: ids come from the body (editId, versionCode, reviewId...)."
      : catalog === "microsoft-store"
      ? "Call `get_tool_details(name)` before the first PUT/POST; PUT takes the whole submission resource returned by create/get, `applications_submissions_uploadarchive` takes `sasUrl` + `filePath`/`contentBase64`, lists page with `@nextLink`, and dangerous operations need `confirm: true`. Responses are plain JSON: ids come from the body (id, flightId, inAppProductId...)."
      : "Call `get_tool_details(name)` before the first POST/PATCH of each operation. Responses are JSON:API: ids come from `data.id` / `data[].id`.");
  const body = [
    `# ${r.title}`,
    "",
    intro,
    "",
    ...(r.args.length
      ? ["## Inputs", "", ...r.args.map((a) => `- \`${a.name}\` (${a.required ? "required" : "optional"}): ${a.description}`), ""]
      : []),
    "## Steps",
    "",
    ...r.steps.map((s) => s.replace(/\{\{(\w+)\}\}/g, "<$1>")),
    "",
    ...(r.pitfalls.length ? ["## Pitfalls", "", ...r.pitfalls.map((p) => `- ${p}`), ""] : []),
  ];
  writeFileSync(join(dir, "SKILL.md"), fm.join("\n") + "\n" + body.join("\n"));
}

for (const r of knowledge.recipes) {
  writeSkill(r, { source: "appstore-connect-mcp", server: "appstore-connect-mcp", catalog: "appstore-connect" });
}
if (gplay) {
  for (const r of gplay.recipes) {
    writeSkill(r, { source: "google-play-mcp", server: "play-mcp", catalog: "google-play" });
  }
}
if (msstore) {
  for (const r of msstore.recipes) {
    writeSkill(r, { source: "appstore-connect-mcp", server: "msstore-mcp", catalog: "microsoft-store" });
  }
}

console.log(
  `build-skills: ${knowledge.recipes.length} recipes validated, mirrored to rust/recipes.json, exported to skills/` +
    (gplay ? `; ${gplay.recipes.length} Google Play recipes -> rust/gplay-recipes.json + skills/gplay-*` : "") +
    (msstore ? `; ${msstore.recipes.length} Microsoft Store recipes -> rust/msstore-recipes.json + skills/msstore-*` : "")
);
