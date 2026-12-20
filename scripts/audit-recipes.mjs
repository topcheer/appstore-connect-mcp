// Audit src/recipes.json against the OpenAPI spec: op names, paths, relationships/attributes named next to an op,
// include= values, and quoted enum-like values. Prints suspicious items per recipe. Read-only.
// Usage: node scripts/audit-recipes.mjs [openapi.oas.json] [src/recipes.json]
import fs from "node:fs";
const spec = JSON.parse(fs.readFileSync(process.argv[2] || "openapi.oas.json", "utf8"));
const kb = JSON.parse(fs.readFileSync(process.argv[3] || "src/recipes.json", "utf8"));
const S = spec.components.schemas;
const opsById = new Map();
for (const [p, item] of Object.entries(spec.paths)) for (const [m, o] of Object.entries(item)) if (o.operationId) opsById.set(o.operationId, { path: p, method: m.toUpperCase(), op: o });
const resolve = (sch) => { let r = sch; let guard = 0; while (r && r.$ref && guard++ < 10) r = S[r.$ref.split("/").pop()]; return r || {}; };
const findBodySchema = (op) => resolve(op.requestBody?.content?.["application/json"]?.schema || {});
const findResponseSchemas = (op) => Object.values(op.responses || {}).flatMap(r => Object.values(r.content || {})).map(c => resolve(c.schema || {}));
// the include enum an operation declares (authoritative for include= checks; falls back to null)
const incEnumOf = (prm) => { const r = resolve(prm?.schema?.items || prm?.schema || {}); return Array.isArray(r.enum) ? new Set(r.enum.map(String)) : null; };
// relationship names that an op's request body or response can carry (data.relationships + included)
function relNames(sch) { const out = new Set(); const walk = (s, d) => { s = resolve(s); if (!s || d > 4) return; const rel = s.properties?.relationships?.properties; if (rel) for (const k of Object.keys(rel)) out.add(k); for (const v of Object.values(s.properties || {})) walk(v, d + 1); for (const alt of s.allOf || s.oneOf || []) walk(alt, d + 1); if (s.items) walk(s.items, d + 1); }; walk(sch, 0); return out; }
const attrNames = (sch) => { const out = new Set(); const walk = (s, d) => { s = resolve(s); if (!s || d > 3) return; const a = s.properties?.attributes?.properties; if (a) for (const k of Object.keys(a)) out.add(k); for (const v of Object.values(s.properties || {})) walk(v, d + 1); for (const alt of s.allOf || s.oneOf || []) walk(alt, d + 1); if (s.items) walk(s.items, d + 1); }; walk(sch, 0); return out; };
// all enum strings in the spec (for "quoted value" checks) - walks paths too, because many enum values only live in path-level parameter schemas
const enums = new Set(); (function walk(s) { if (!s || typeof s !== "object") return; if (Array.isArray(s.enum)) s.enum.forEach(x => enums.add(String(x))); for (const v of Object.values(s)) if (typeof v === "object") walk(v); })(spec);
const enumValuesOfPath = (path) => { const out = new Set(); for (const o of opsById.values()) if (o.path === path) { for (const prm of o.op.parameters || []) { const r = resolve(prm.schema || {}); (r.enum || []).forEach(x => out.add(String(x))); } for (const prm of spec.paths[path].parameters || []) { const r = resolve(prm.schema || {}); (r.enum || []).forEach(x => out.add(String(x))); } } return out; };

const suspicious = [];
const skipValue = /^(GET|POST|PATCH|DELETE|PUT|App Store Connect|Apple|iOS|mac|MD5|JPEG|PNG|H\.264|PRO|HTTP|JSON|API)$|^v?\d/i;
// UPPER_SNAKE tokens that are legitimate without being spec enums (each entry is live-verified or a placeholder):
// 406 NOT_ACCEPTABLE = HTTP reason phrase; <CAPABILITY_TYPE> = id placeholder; SECONDARY_APP_CONSENT = a value the live API REJECTS (named so nobody tries it);
// APP_STORE_REVIEW_REQUESTED / TESTFLIGHT_BETA_TESTER_CONFIRMATION = NOT webhook event types (live 409 on 2026-12-20); they stay here only because set-up-webhooks names them as rejected examples.
const KNOWN_LIVE = new Set(["NOT_ACCEPTABLE", "CAPABILITY_TYPE", "SECONDARY_APP_CONSENT", "APP_STORE_REVIEW_REQUESTED", "TESTFLIGHT_BETA_TESTER_CONFIRMATION", "IPHONE_DUO_PROFILE", "DEFAULT_PROFILE"]); // *_PROFILE = App Asset Library placementGroup values (they live in appAssetLibraryRefData, not in the static enum set);
const PREFIX_OK = /^(JSON|API|URL|MD5|HTTP|HTTPS|PNG|JPG|JPEG|HEIC|PRO|UUID|ASCII|CSV|SDK|OS|UI|US|UK|EU|LLC|IOU|TODO|TBD|NA|OK|WWDC|EOF|ENTITLEMENT|AA|APNS|CRASH|ANR|APP|DEVICE|BUILD|BUNDLE|TESTFLIGHT|XCODE|SWIFT|OBJC|GIT|CI|PR|ASC|MAC|IOS|TVOS|WATCHOS|IPHONE|IPAD|MACOS|APPSTORE|REVIEW|SUBMISSION|VERSION|PRE|POST|NON|UN|DE|EN|ZH)_/; // prefix must be followed by an underscore - a bare alternative like 'RE' would hide REPLACED_WITH_NEW_DEVELOPER_REJECTED_VERSION
const ERROR_CODE_OK = /_(NOT_ALLOWED|INVALID|REQUIRED|ERROR|ERRORS|MISMATCH|DUPLICATE|EXISTS|REJECTED|NOT_FOUND|TOO_LONG|TOO_SHORT|DIMENSIONS|DATA|ON_VERSION|ID)$|_V[12]_/; // live 409/422 error codes quoted in pitfalls
for (const r of kb.recipes) {
  const notes = [];
  for (const step of r.steps || []) {
    const text = typeof step === "string" ? step : JSON.stringify(step);
    // paths
    for (const m of text.matchAll(/`(\/v[123][^`\s?]*)/g)) { const p = m[1].replace(/\{[^}]+\}/g, "{}"); const hit = [...opsById.values()].some(o => o.path.replace(/\{[^}]+\}/g, "{}") === p); if (!hit) notes.push(`path not in spec: ${m[1]}`); }
    for (const m of text.matchAll(/\b(POST|GET|PATCH|DELETE) (\/v[123][^\s,;)'"]*)/g)) { const p = m[2].split("?")[0].replace(/\{[^}]+\}/g, "{}"); const hit = [...opsById.values()].some(o => o.path.replace(/\{[^}]+\}/g, "{}") === p); if (!hit) notes.push(`path not in spec: ${m[1]} ${m[2]}`); }
    // op names and the relationship/attribute names mentioned right after them
    const opRe = /`([a-zA-Z0-9]+_[a-zA-Z0-9_]+)`/g; let m2; const opsInStep = [];
    while ((m2 = opRe.exec(text))) { const id = m2[1]; const o = opsById.get(id); if (!o) { notes.push(`op not in spec: ${id}`); continue; } opsInStep.push({ id, o, idx: m2.index }); }
    for (const { id, o, idx } of opsInStep) {
      const window = text.slice(idx, idx + 900); const untilNext = window.slice(0, window.indexOf("`", 1) > 0 ? (opsInStep.find(x => x.idx > idx) ? opsInStep.find(x => x.idx > idx).idx - idx : 900) : 900);
      const body = findBodySchema(o.op); const resp = findResponseSchemas(o.op);
      const rels = new Set([...relNames(body), ...resp.flatMap(x => [...relNames(x)])]); const attrs = new Set([...attrNames(body), ...resp.flatMap(x => [...attrNames(x)])]);
      const params = [...(o.op.parameters || []), ...(spec.paths[o.path].parameters || [])].map(p => p.name);
      for (const rm of untilNext.matchAll(/relationships\.([A-Za-z0-9]+)/g)) if (rels.size && !rels.has(rm[1])) notes.push(`${id}: relationships.${rm[1]} not in its body/response schema (has: ${[...rels].slice(0, 12).join(",")})`);
      for (const am of untilNext.matchAll(/attributes\.([A-Za-z0-9]+)/g)) if (attrs.size && !attrs.has(am[1])) notes.push(`${id}: attributes.${am[1]} not in its schema (has: ${[...attrs].slice(0, 25).join(",")})`);
      for (const im of untilNext.matchAll(/include=([A-Za-z0-9,]+)/g)) { const incParam = [...(o.op.parameters || []), ...(spec.paths[o.path].parameters || [])].find(p => p.name === "include"); const incEnum = incEnumOf(incParam); for (const inc of im[1].split(",").filter(Boolean)) if (incEnum ? !incEnum.has(inc) : (rels.size && !rels.has(inc))) notes.push(`${id}: include=${inc} is not in its include enum/relationships (has: ${[...(incEnum || rels)].slice(0, 20).join(",")})`); }
      for (const fm of untilNext.matchAll(/filter\[([A-Za-z0-9]+)\]/g)) { if (o.method === "GET" && !params.includes(`filter[${fm[1]}]`)) { const before = untilNext.slice(Math.max(0, fm.index - 40), fm.index); if (/\bNOT\b|not a parameter|rejected|invalid|does not/i.test(before)) continue; notes.push(`${id}: filter[${fm[1]}] not a declared parameter (params: ${params.filter(p => p.startsWith("filter")).slice(0, 10).join(", ") || "none"})`); } }
      for (const fm of untilNext.matchAll(/fields\[([A-Za-z0-9]+)=([A-Za-z0-9,]+)/g)) { const type = fm[1]; const names = fm[2].split(","); const sch = resolve({ $ref: `#/components/schemas/${type[0].toUpperCase() + type.slice(1)}` }); const known = new Set([...attrNames(sch), ...relNames(sch)]); if (known.size) for (const n of names) if (!known.has(n)) notes.push(`${id}: fields[${type}]=${n} not a field of ${type}`); }
    }
    // quoted enum-like values (UPPER_SNAKE) not found anywhere in the spec
    // live error codes quoted after an HTTP status (409 'FOO_BAR', 422 FOO_BAR) are not spec enums either
    const errorCodes = new Set(); for (const m of text.matchAll(/\b4\d\d\s+'?([A-Z][A-Z0-9_]*(?:\.[A-Z][A-Z0-9_]*)*)'?/g)) for (const seg of m[1].split(".")) errorCodes.add(seg); for (const m of text.matchAll(/\b4\d\d\s+([A-Z][A-Z0-9_]{3,})/g)) errorCodes.add(m[1]);
    for (const m of text.matchAll(/['"`]([A-Z][A-Z0-9]+(?:_[A-Z0-9]+)+)['"`]/g)) { if (!enums.has(m[1]) && !KNOWN_LIVE.has(m[1]) && !errorCodes.has(m[1])) notes.push(`enum-like value not in spec: ${m[1]}`); }
    for (const m of text.matchAll(/\b([A-Z]{2,}(?:_[A-Z0-9]+){1,})\b/g)) { const tok = m[1]; if (enums.has(tok) || KNOWN_LIVE.has(tok) || PREFIX_OK.test(tok) || ERROR_CODE_OK.test(tok) || errorCodes.has(tok)) continue; notes.push(`UPPER_SNAKE token not in any spec enum: ${tok}`); }
  }
  if (notes.length) suspicious.push({ id: r.id, notes: [...new Set(notes)] });
}
for (const s of suspicious) { console.log(`\n## ${s.id} (${s.notes.length})`); for (const n of s.notes) console.log("  - " + n.slice(0, 300)); }
console.log(`\nrecipes: ${kb.recipes.length}, with findings: ${suspicious.length}`);
