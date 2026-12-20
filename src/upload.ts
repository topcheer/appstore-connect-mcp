/**
 * upload.ts — Multi-step asset uploads that `call_api` cannot express on its own.
 *
 * The MCP server deliberately registers only 4 tools, and the raw operations for screenshots, app previews,
 * App Asset Library images and IAP review screenshots each need the same five-step dance:
 * reserve (POST with fileName/fileSize) -> PUT the bytes to Apple's upload servers (uploadOperations with
 * their own headers, sliced by offset/length) -> commit (PATCH uploaded:true + md5 checksum where the
 * resource takes one) -> wait for Apple's processing (assetDeliveryState) -> place/order (relationship
 * PATCH, placements, ordering requests). This module runs that dance from one manifest so an agent (or a
 * human) can do it in a single command instead of dozens of `call_api` round trips:
 *
 *   appstore-connect-mcp upload <manifest.json>            # dry run: validate files + show the plan
 *   appstore-connect-mcp upload <manifest.json> --apply    # upload, poll, order
 *
 * Credentials come from the same environment variables / flags as the server. Every step is idempotent:
 * assets that are already delivered (COMPLETE / PROCESSING) are skipped, stale AWAITING_UPLOAD reservations
 * are deleted and re-created, FAILED assets are replaced.
 *
 * Manifest (all sections optional; see docs/upload-manifest.md):
 * {
 *   "screenshots": { "localizations": [ { "appStoreVersionLocalizationId": "...", "locale": "en-US",
 *       "devices": [ { "screenshotDisplayType": "APP_IPHONE_67", "shots": [ { "path": "/abs/01.png" }, ... in display order ] } ] } ] },
 *   "previews":    { "localizations": [ { "appStoreVersionLocalizationId": "...", "locale": "en-US",
 *       "sets": [ { "previewType": "IPHONE_67", "files": [ { "path": "/abs/preview.mp4" } ] } ] } ] },
 *   "assetLibrary": { "appId": "...", "localizations": [ { "appStoreVersionLocalizationId": "...",
 *       "assets": [ { "placementType": "APP_SCREENSHOT", "placementGroup": "IPAD_13_PROFILE",
 *                     "category": "APP_SCREENSHOTS_AND_PREVIEWS", "files": [ { "path": "/abs/ipad.png", "referenceName": "ipad-01" } ] } ] } ] },
 *   "iapReviewScreenshots": [ { "inAppPurchaseId": "...", "path": "/abs/review.png" } ]
 * }
 */

import { createHash } from "node:crypto";
import { inflateSync, deflateSync } from "node:zlib";
import { existsSync, readFileSync, statSync } from "node:fs";
import { basename, extname } from "node:path";
import { callApi } from "./client.js";
import type { ASCCredentials } from "./types.js";

// eslint-disable-next-line @typescript-eslint/no-explicit-any
type Json = any;

export interface UploadOptions {
  apply: boolean;
  /** Polling budget for Apple's processing, per asset group (default 10 minutes). */
  pollMs?: number;
  log?: (line: string) => void;
}

interface FileSpec {
  path: string;
  referenceName?: string;
  /** Bytes actually uploaded when the source needs normalising (e.g. PNG alpha stripped). */
  data?: Buffer;
}

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

function errText(e: unknown): string {
  const err = e as { status?: number; detail?: unknown; message?: string };
  const d = err?.detail;
  const details = Array.isArray((d as { errors?: Json[] })?.errors)
    ? (d as { errors: Json[] }).errors.map((x: Json) => `${x.code ?? ""} ${x.detail ?? x.title ?? ""}`.trim()).join("; ")
    : typeof d === "string"
      ? d
      : JSON.stringify(d ?? {});
  return `${err?.status ?? ""} ${details || err?.message || String(e)}`.trim();
}

async function withRetry<T>(fn: () => Promise<T>, label: string, log: (s: string) => void, tries = 4): Promise<T> {
  let last: unknown;
  for (let i = 1; i <= tries; i++) {
    try {
      return await fn();
    } catch (e) {
      last = e;
      log(`  ${label}: attempt ${i} failed: ${errText(e).slice(0, 160)}`);
      await sleep(5000);
    }
  }
  throw last;
}

/** GET all pages of a JSON:API collection (follows `next` links, 200 per page). Pass `included` to collect the compound documents' included resources. */
async function getAll(creds: ASCCredentials, path: string, queryParams: Record<string, string> = {}, included?: Json[]): Promise<Json[]> {
  const out: Json[] = [];
  let url: string | null = null;
  for (let page = 0; page < 50; page++) {
    const res = (await callApi(url
      ? { method: "GET", path: url.replace("https://api.appstoreconnect.apple.com", ""), credentials: creds }
      : { method: "GET", path, queryParams: { limit: "200", ...queryParams }, credentials: creds })) as Json;
    if (Array.isArray(res?.data)) out.push(...res.data);
    if (included && Array.isArray(res?.included)) included.push(...res.included);
    url = res?.links?.next ?? null;
    if (!url) break;
  }
  return out;
}

// ---- image inspection (PNG / JPEG, no dependencies) ----
export function imageInfo(buf: Buffer): { width: number; height: number; type: "png" | "jpeg"; alpha: boolean } | null {
  if (buf.length > 24 && buf.readUInt32BE(0) === 0x89504e47) {
    const colourType = buf[25];
    let alpha = colourType === 4 || colourType === 6;
    let o = 8;
    while (o + 8 <= buf.length) {
      const len = buf.readUInt32BE(o);
      const type = buf.toString("ascii", o + 4, o + 8);
      if (type === "tRNS") alpha = true;
      if (type === "IDAT") break;
      o += 12 + len;
    }
    return { width: buf.readUInt32BE(16), height: buf.readUInt32BE(20), type: "png", alpha };
  }
  if (buf.length > 4 && buf[0] === 0xff && buf[1] === 0xd8) {
    let o = 2;
    while (o + 9 < buf.length) {
      if (buf[o] !== 0xff) { o++; continue; }
      const marker = buf[o + 1];
      const len = buf.readUInt16BE(o + 2);
      if (marker >= 0xc0 && marker <= 0xcf && marker !== 0xc4 && marker !== 0xc8 && marker !== 0xcc) {
        return { width: buf.readUInt16BE(o + 7), height: buf.readUInt16BE(o + 5), type: "jpeg", alpha: false };
      }
      o += 2 + len;
    }
  }
  return null;
}

/** Strip the alpha channel from an 8-bit RGB(A) / greyscale+alpha PNG by re-encoding it (colour type 6 -> 2, 4 -> 0).
 *  App Asset Library screenshot and creative-asset specs have alphaAllowed=false, while simulator captures are RGBA
 *  even when fully opaque; Apple rejects the upload otherwise. Rows are written with filter type 0 (None). */
export function pngWithoutAlpha(buf: Buffer): Buffer {
  const crcTable = new Int32Array(256).map((_, n) => { let c = n; for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; return c; });
  const crc32 = (data: Buffer) => { let c = -1; for (const b of data) c = crcTable[(c ^ b) & 0xff] ^ (c >>> 8); return (c ^ -1) >>> 0; };
  const chunk = (type: string, data: Buffer) => { const len = Buffer.alloc(4); len.writeUInt32BE(data.length); const td = Buffer.concat([Buffer.from(type, "ascii"), data]); const crc = Buffer.alloc(4); crc.writeUInt32BE(crc32(td)); return Buffer.concat([len, td, crc]); };
  let o = 8; let ihdr: Buffer | null = null; const idat: Buffer[] = [];
  while (o + 8 <= buf.length) { const len = buf.readUInt32BE(o); const type = buf.toString("ascii", o + 4, o + 8); const data = buf.subarray(o + 8, o + 8 + len); if (type === "IHDR") ihdr = data; if (type === "IDAT") idat.push(data); o += 12 + len; if (type === "IEND") break; }
  if (!ihdr || ihdr[8] !== 8 || (ihdr[9] !== 6 && ihdr[9] !== 4) || ihdr[12] !== 0) throw new Error("only non-interlaced 8-bit RGBA / grey+alpha PNGs can be flattened");
  const width = ihdr.readUInt32BE(0); const height = ihdr.readUInt32BE(4); const bpp = ihdr[9] === 6 ? 4 : 2; const keep = bpp - 1;
  const raw = inflateSync(Buffer.concat(idat)); const stride = width * bpp; const out = Buffer.alloc((width * keep + 1) * height);
  let prev = Buffer.alloc(stride); let p = 0;
  for (let y = 0; y < height; y++) {
    const filter = raw[p++]; const line = Buffer.from(raw.subarray(p, p + stride)); p += stride;
    for (let i = 0; i < stride; i++) {
      const a = i >= bpp ? line[i - bpp] : 0; const b = prev[i]; const c = i >= bpp ? prev[i - bpp] : 0;
      switch (filter) {
        case 1: line[i] = (line[i] + a) & 0xff; break;
        case 2: line[i] = (line[i] + b) & 0xff; break;
        case 3: line[i] = (line[i] + ((a + b) >> 1)) & 0xff; break;
        case 4: { const pa = Math.abs(b - c); const pb = Math.abs(a - c); const pc = Math.abs(a + b - 2 * c); line[i] = (line[i] + (pa <= pb && pa <= pc ? a : pb <= pc ? b : c)) & 0xff; break; }
        default: break;
      }
    }
    out[y * (width * keep + 1)] = 0; // filter None
    for (let x = 0; x < width; x++) for (let k = 0; k < keep; k++) out[y * (width * keep + 1) + 1 + x * keep + k] = line[x * bpp + k];
    prev = line;
  }
  const ihdrOut = Buffer.from(ihdr); ihdrOut[9] = ihdr[9] === 6 ? 2 : 0;
  return Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]), chunk("IHDR", ihdrOut), chunk("IDAT", deflateSync(out, { level: 9 })), chunk("IEND", Buffer.alloc(0))]);
}

/** Reserve -> PUT slices -> commit. Returns the created resource (id + attributes). */
async function uploadResource(
  creds: ASCCredentials,
  opts: UploadOptions,
  args: { endpoint: string; type: string; fileName: string; filePath: string; data?: Buffer; extraAttributes?: Record<string, Json>; relationships: Json; checksum?: boolean },
): Promise<Json> {
  const log = opts.log ?? ((s: string) => console.error(s));
  const buf = args.data ?? readFileSync(args.filePath);
  const created = (await withRetry(() => callApi({
    method: "POST", path: args.endpoint, credentials: creds,
    body: { data: { type: args.type, attributes: { fileName: args.fileName, fileSize: buf.length, ...args.extraAttributes }, relationships: args.relationships } },
  }), `reserve ${args.fileName}`, log)) as Json;
  const id = created.data.id as string;
  const ops: Json[] = created.data.attributes.uploadOperations ?? [];
  for (const op of ops) {
    const slice = op.offset !== undefined ? buf.subarray(op.offset, op.offset + op.length) : buf;
    const headers: Record<string, string> = {};
    for (const [k, v] of Object.entries(op.headers ?? {})) if (k.toLowerCase() !== "host") headers[k] = String(v);
    await withRetry(async () => {
      const up = await fetch(op.url, { method: op.method ?? "PUT", headers, body: slice, signal: AbortSignal.timeout(300_000) });
      if (!up.ok) throw new Error(`HTTP ${up.status} ${(await up.text()).slice(0, 200)}`);
    }, `PUT ${args.fileName}@${op.offset ?? 0}`, log, 3);
    log(`  ${args.fileName}: uploaded ${slice.length} bytes @${op.offset ?? 0}`);
  }
  const attributes: Json = { uploaded: true };
  if (args.checksum !== false) attributes.sourceFileChecksum = createHash("md5").update(buf).digest("hex");
  await withRetry(() => callApi({ method: "PATCH", path: `${args.endpoint}/${id}`, credentials: creds, body: { data: { type: args.type, id, attributes } } }), `commit ${args.fileName}`, log);
  return created.data;
}

/** Poll a resource until its assetDeliveryState leaves the processing states (or the budget ends). */
async function pollState(creds: ASCCredentials, endpoint: string, id: string, opts: UploadOptions, label: string): Promise<{ state: string; errors?: Json[] }> {
  const log = opts.log ?? ((s: string) => console.error(s));
  const deadline = Date.now() + (opts.pollMs ?? 600_000);
  let last: { state: string; errors?: Json[] } = { state: "?" };
  do {
    const res = (await callApi({ method: "GET", path: `${endpoint}/${id}`, credentials: creds })) as Json;
    const a = res?.data?.attributes ?? {};
    const state = a.assetDeliveryState?.state ?? a.state ?? "?";
    last = { state, errors: a.assetDeliveryState?.errors ?? a.stateDetails ?? undefined };
    if (!["AWAITING_UPLOAD", "UPLOAD_COMPLETE", "ASSET_PROCESSING"].includes(state) || Date.now() > deadline) break;
    await sleep(15_000);
  } while (true);
  log(`  ${label}: ${last.state}${last.errors?.length ? " " + JSON.stringify(last.errors).slice(0, 200) : ""}`);
  return last;
}

const DELIVERED = new Set(["COMPLETE", "PROCESSING"]);

// ---- screenshots ----
async function uploadScreenshots(creds: ASCCredentials, manifest: Json, opts: UploadOptions): Promise<void> {
  const log = opts.log ?? ((s: string) => console.error(s));
  for (const loc of manifest.screenshots?.localizations ?? []) {
    for (const dev of loc.devices ?? []) {
      let set = (await getAll(creds, `/v1/appStoreVersionLocalizations/${loc.appStoreVersionLocalizationId}/appScreenshotSets`, { "fields[appScreenshotSets]": "screenshotDisplayType" }))
        .find((s) => s.attributes.screenshotDisplayType === dev.screenshotDisplayType);
      if (!set) {
        if (!opts.apply) { log(`DRY ${loc.locale}: would create screenshot set ${dev.screenshotDisplayType} with ${dev.shots.length} shots`); continue; }
        set = ((await callApi({ method: "POST", path: "/v1/appScreenshotSets", credentials: creds, body: { data: { type: "appScreenshotSets", attributes: { screenshotDisplayType: dev.screenshotDisplayType }, relationships: { appStoreVersionLocalization: { data: { type: "appStoreVersionLocalizations", id: loc.appStoreVersionLocalizationId } } } } } })) as Json).data;
        log(`${loc.locale}: created set ${set.id} (${dev.screenshotDisplayType})`);
      } else log(`${loc.locale}: reusing set ${set.id} (${dev.screenshotDisplayType})`);
      const existing = await getAll(creds, `/v1/appScreenshotSets/${set.id}/appScreenshots`, { "fields[appScreenshots]": "fileName,assetDeliveryState" });
      const byName = new Map(existing.map((x: Json) => [x.attributes.fileName as string, x]));
      for (const shot of dev.shots as FileSpec[]) {
        const fileName = basename(shot.path);
        const prev = byName.get(fileName);
        if (prev && DELIVERED.has(prev.attributes.assetDeliveryState?.state)) { log(`  ${fileName}: already ${prev.attributes.assetDeliveryState.state}, skipped`); continue; }
        if (!opts.apply) { log(`DRY ${loc.locale}: would upload ${fileName}`); continue; }
        if (prev) { await callApi({ method: "DELETE", path: `/v1/appScreenshots/${prev.id}`, credentials: creds }); log(`  ${fileName}: stale ${prev.attributes.assetDeliveryState?.state} reservation deleted`); }
        const created = await uploadResource(creds, opts, { endpoint: "/v1/appScreenshots", type: "appScreenshots", fileName, filePath: shot.path, relationships: { appScreenshotSet: { data: { type: "appScreenshotSets", id: set.id } } } });
        log(`  ${fileName}: uploaded (${created.attributes.fileSize} bytes)`);
      }
      if (!opts.apply) continue;
      // display order = creation order; re-apply the manifest order by file name
      const shots = await getAll(creds, `/v1/appScreenshotSets/${set.id}/appScreenshots`, { "fields[appScreenshots]": "fileName,assetDeliveryState" });
      const wanted = (dev.shots as FileSpec[]).map((s) => basename(s.path));
      const sorted = [...shots].sort((a, b) => wanted.indexOf(a.attributes.fileName) - wanted.indexOf(b.attributes.fileName));
      if (sorted.some((x, i) => x.id !== shots[i]?.id)) {
        await callApi({ method: "PATCH", path: `/v1/appScreenshotSets/${set.id}/relationships/appScreenshots`, credentials: creds, body: { data: sorted.map((x) => ({ type: "appScreenshots", id: x.id })) } });
        log(`${loc.locale}: order set to ${wanted.join(", ")}`);
      }
      for (const s of shots) await pollState(creds, "/v1/appScreenshots", s.id, { ...opts, pollMs: 240_000 }, `${s.attributes.fileName}`);
    }
  }
}

// ---- app previews (videos) ----
// Apple's accepted preview dimensions per slot do not follow the device resolution (preview-specifications page).
const PREVIEW_SIZES: Record<string, string[]> = {
  IPHONE_67: ["886x1920", "1920x886"], IPHONE_65: ["886x1920", "1920x886"], IPHONE_61: ["886x1920", "1920x886"],
  IPHONE_58: ["886x1920", "1920x886"], IPHONE_55: ["886x1920", "1920x886"], IPHONE_47: ["750x1334", "1334x750"], IPHONE_40: ["1080x1920", "1920x1080"],
  IPAD_PRO_3GEN_129: ["1200x1600", "1600x1200"], IPAD_PRO_3GEN_11: ["1200x1600", "1600x1200"], IPAD_PRO_129: ["1200x1600", "1600x1200"], IPAD_105: ["1200x1600", "1600x1200"], IPAD_97: ["900x1200", "1200x900"],
  DESKTOP: ["1920x1080"],
};

async function uploadPreviews(creds: ASCCredentials, manifest: Json, opts: UploadOptions): Promise<void> {
  const log = opts.log ?? ((s: string) => console.error(s));
  for (const loc of manifest.previews?.localizations ?? []) {
    for (const group of loc.sets ?? []) {
      let set = (await getAll(creds, `/v1/appStoreVersionLocalizations/${loc.appStoreVersionLocalizationId}/appPreviewSets`, { "fields[appPreviewSets]": "previewType" }))
        .find((s) => s.attributes.previewType === group.previewType);
      if (!set) {
        if (!opts.apply) { log(`DRY ${loc.locale}: would create preview set ${group.previewType}`); continue; }
        set = ((await callApi({ method: "POST", path: "/v1/appPreviewSets", credentials: creds, body: { data: { type: "appPreviewSets", attributes: { previewType: group.previewType }, relationships: { appStoreVersionLocalization: { data: { type: "appStoreVersionLocalizations", id: loc.appStoreVersionLocalizationId } } } } } })) as Json).data;
        log(`${loc.locale}: created preview set ${set.id} (${group.previewType})`);
      } else log(`${loc.locale}: reusing preview set ${set.id} (${group.previewType})`);
      const existing = await getAll(creds, `/v1/appPreviewSets/${set.id}/appPreviews`);
      const live = existing.filter((x: Json) => DELIVERED.has(x.attributes.assetDeliveryState?.state) && x.attributes.fileName);
      for (const stale of existing.filter((x: Json) => !DELIVERED.has(x.attributes.assetDeliveryState?.state))) {
        if (!opts.apply) { log(`DRY ${loc.locale}: would replace ${stale.attributes.fileName} (${stale.attributes.assetDeliveryState?.state})`); continue; }
        await callApi({ method: "DELETE", path: `/v1/appPreviews/${stale.id}`, credentials: creds });
        log(`  ${stale.attributes.fileName}: ${stale.attributes.assetDeliveryState?.state} preview deleted`);
      }
      for (const file of group.files as FileSpec[]) {
        const fileName = basename(file.path);
        if (live.some((x: Json) => x.attributes.fileName === fileName)) { log(`  ${fileName}: already delivered, skipped`); continue; }
        if (!opts.apply) { log(`DRY ${loc.locale}: would upload ${fileName} (${PREVIEW_SIZES[group.previewType]?.join(" / ") ?? "?"} expected)`); continue; }
        const created = await uploadResource(creds, opts, { endpoint: "/v1/appPreviews", type: "appPreviews", fileName, filePath: file.path, extraAttributes: { mimeType: "video/mp4" }, relationships: { appPreviewSet: { data: { type: "appPreviewSets", id: set.id } } } });
        log(`  ${fileName}: uploaded (${created.attributes.fileSize} bytes; accepted sizes ${PREVIEW_SIZES[group.previewType]?.join(" / ") ?? "?"})`);
        await pollState(creds, "/v1/appPreviews", created.id, opts, fileName);
      }
    }
  }
}

// ---- App Asset Library (4.6+): new display classes + creative assets ----
async function uploadAssetLibrary(creds: ASCCredentials, manifest: Json, opts: UploadOptions): Promise<void> {
  const log = opts.log ?? ((s: string) => console.error(s));
  const appId = manifest.assetLibrary.appId as string;
  const refRes = (await callApi({ method: "GET", path: "/v1/appAssetLibraryRefData", credentials: creds })) as Json;
  const ref = refRes.data[0].attributes;
  const specById = new Map<string, Json>((ref.imageSpecs as Json[]).map((s) => [s.specId, s]));
  let problems = 0;
  for (const loc of manifest.assetLibrary.localizations ?? []) {
    for (const group of loc.assets ?? []) {
      const pt = (ref.placementTypes as Json[]).find((p) => p.placementTypeId === group.placementType);
      if (!pt) { log(`UNKNOWN placementType ${group.placementType}`); problems++; continue; }
      if (!pt.acceptsAssetCategories.includes(group.category)) { log(`${group.placementType}: category ${group.category} not accepted (${pt.acceptsAssetCategories.join(", ")})`); problems++; }
      const specs: Json[] = ((group.placementGroup ? pt.specMappings.find((m: Json) => m.placementGroupId === group.placementGroup) : pt.specMappings[0])?.specs ?? []).map((id: string) => specById.get(id)).filter(Boolean);
      for (const f of group.files as FileSpec[]) {
        const info = imageInfo(readFileSync(f.path));
        const spec = info && specs.find((s) => info.width >= s.dimensions.minWidth && info.width <= s.dimensions.maxWidth && info.height >= s.dimensions.minHeight && info.height <= s.dimensions.maxHeight && s.fileExtensions.includes(extname(f.path).toLowerCase()));
        if (!info || !spec) { log(`${basename(f.path)}: ${info ? `${info.width}x${info.height}` : "not PNG/JPEG"} matches none of ${group.placementType}/${group.placementGroup ?? "*"} [${specs.map((s) => s.shortName).join("; ")}]`); problems++; continue; }
        if (spec.alphaAllowed === false && info.alpha) {
          const src = readFileSync(f.path);
          const colourType = info.type === "png" ? src[25] : 0;
          if (info.type === "png" && (colourType === 6 || colourType === 4)) { f.data = pngWithoutAlpha(src); log(`  ${basename(f.path)}: alpha channel stripped for ${spec.shortName} (${src.length} -> ${f.data.length} bytes)`); }
          else { log(`${basename(f.path)}: alpha channel not allowed for ${spec.shortName}`); problems++; }
        }
        f.referenceName = f.referenceName ?? basename(f.path, extname(f.path));
      }
    }
  }
  if (problems) throw new Error(`${problems} asset file(s) do not match Apple's specs (see above)`);
  if (!opts.apply) { log("DRY: asset library files match the official specs; use --apply to upload"); return; }
  const libraryId = ((await callApi({ method: "GET", path: `/v1/apps/${appId}/assetLibrary`, credentials: creds })) as Json).data.id as string;
  for (const loc of manifest.assetLibrary.localizations ?? []) {
    // Live 2026-12-20: Apple answers GET /v1/appAssetLibraryPlacements/{id}/image with 403 FORBIDDEN_ERROR "The
    // relationship 'image' has no allowed operations defined" - read the placements with include=image instead
    // (one compound list, N+1 -> 1 call).
    const included: Json[] = [];
    const existing = await getAll(creds, `/v1/appStoreVersionLocalizations/${loc.appStoreVersionLocalizationId}/placements`, { include: "image", "fields[appAssetLibraryImages]": "referenceName,state" }, included);
    const imageById = new Map<string, Json>(included.filter((r) => r?.type === "appAssetLibraryImages").map((r) => [r.id as string, r]));
    const placed = new Map<string, Json>();
    for (const pl of existing) {
      const imgId = pl.relationships?.image?.data?.id as string | undefined;
      const img = imgId ? imageById.get(imgId) : undefined;
      if (img?.attributes) placed.set(`${pl.attributes.placementType}|${pl.attributes.placementGroup ?? ""}|${img.attributes.referenceName}`, pl);
    }
    for (const group of loc.assets ?? []) {
      const ordered: Json[] = [];
      for (const f of group.files as (FileSpec & { referenceName: string })[]) {
        const prev = placed.get(`${group.placementType}|${group.placementGroup ?? ""}|${f.referenceName}`);
        if (prev) { log(`  ${f.referenceName}: already placed, skipped`); ordered.push({ type: "appAssetLibraryPlacements", id: prev.id }); continue; }
        const img = await uploadResource(creds, opts, { endpoint: "/v1/appAssetLibraryImages", type: "appAssetLibraryImages", fileName: basename(f.path), filePath: f.path, data: f.data, checksum: false, extraAttributes: { category: group.category, referenceName: f.referenceName }, relationships: { assetLibrary: { data: { type: "appAssetLibraries", id: libraryId } } } });
        const placement = (await callApi({ method: "POST", path: "/v1/appAssetLibraryPlacements", credentials: creds, body: { data: { type: "appAssetLibraryPlacements", attributes: { placementType: group.placementType, placementGroup: group.placementGroup }, relationships: { image: { data: { type: "appAssetLibraryImages", id: img.id } }, appStoreVersionLocalization: { data: { type: "appStoreVersionLocalizations", id: loc.appStoreVersionLocalizationId } } } } } })) as Json;
        ordered.push({ type: "appAssetLibraryPlacements", id: placement.data.id });
        log(`  ${f.referenceName}: image ${img.id} -> placement ${placement.data.id}`);
      }
      if (ordered.length > 1 && group.placementGroup) {
        await callApi({ method: "POST", path: "/v1/appAssetLibraryPlacementOrderingRequests", credentials: creds, body: { data: { type: "appAssetLibraryPlacementOrderingRequests", attributes: { placementGroup: group.placementGroup }, relationships: { orderedPlacements: { data: ordered }, appStoreVersionLocalization: { data: { type: "appStoreVersionLocalizations", id: loc.appStoreVersionLocalizationId } } } } } });
        log(`${group.placementGroup}: order of ${ordered.length} placements set`);
      }
    }
  }
}

// ---- IAP review screenshots (640x920) ----
async function uploadIapReviewShots(creds: ASCCredentials, manifest: Json, opts: UploadOptions): Promise<void> {
  const log = opts.log ?? ((s: string) => console.error(s));
  for (const item of manifest.iapReviewScreenshots ?? []) {
    const res = (await callApi({ method: "GET", path: `/v2/inAppPurchases/${item.inAppPurchaseId}`, queryParams: { include: "appStoreReviewScreenshot", "fields[inAppPurchaseAppStoreReviewScreenshots]": "assetDeliveryState" }, credentials: creds })) as Json;
    const current = (res.included ?? []).find((x: Json) => x.type === "inAppPurchaseAppStoreReviewScreenshots");
    if (current && DELIVERED.has(current.attributes.assetDeliveryState?.state)) { log(`${item.inAppPurchaseId}: review screenshot already ${current.attributes.assetDeliveryState.state}, skipped`); continue; }
    if (!opts.apply) { log(`DRY: would upload ${basename(item.path)} as the review screenshot of IAP ${item.inAppPurchaseId}`); continue; }
    if (current) { await callApi({ method: "DELETE", path: `/v1/inAppPurchaseAppStoreReviewScreenshots/${current.id}`, credentials: creds }); log(`  ${item.inAppPurchaseId}: ${current.attributes.assetDeliveryState?.state} screenshot deleted`); }
    const info = imageInfo(readFileSync(item.path));
    if (!info || info.width !== 640 || info.height !== 920) throw new Error(`${basename(item.path)}: IAP review screenshots must be 640x920 px, got ${info ? `${info.width}x${info.height}` : "not an image"}`);
    const shot = await uploadResource(creds, opts, { endpoint: "/v1/inAppPurchaseAppStoreReviewScreenshots", type: "inAppPurchaseAppStoreReviewScreenshots", fileName: basename(item.path), filePath: item.path, relationships: { inAppPurchaseV2: { data: { type: "inAppPurchases", id: item.inAppPurchaseId } } } });
    await pollState(creds, "/v1/inAppPurchaseAppStoreReviewScreenshots", shot.id, opts, `IAP ${item.inAppPurchaseId} review screenshot`);
  }
}

/** Validate every referenced file up front so a dry run never half-surprises. */
function checkFiles(manifest: Json): number {
  let n = 0;
  const check = (p: string) => { if (!p || !existsSync(p)) throw new Error(`file not found: ${p}`); n++; };
  for (const loc of manifest.screenshots?.localizations ?? []) for (const d of loc.devices ?? []) for (const s of d.shots ?? []) check(s.path);
  for (const loc of manifest.previews?.localizations ?? []) for (const g of loc.sets ?? []) for (const f of g.files ?? []) check(f.path);
  for (const loc of manifest.assetLibrary?.localizations ?? []) for (const g of loc.assets ?? []) for (const f of g.files ?? []) check(f.path);
  for (const i of manifest.iapReviewScreenshots ?? []) check(i.path);
  return n;
}

/** Entry point of `appstore-connect-mcp upload <manifest.json> [--apply]`. Throws on the first hard failure. */
export async function runUpload(manifestPath: string, creds: ASCCredentials, opts: UploadOptions): Promise<void> {
  const log = opts.log ?? ((s: string) => console.error(s));
  const manifest = JSON.parse(readFileSync(manifestPath, "utf8")) as Json;
  const files = checkFiles(manifest);
  const sections = ["screenshots", "previews", "assetLibrary", "iapReviewScreenshots"].filter((k) => manifest[k]);
  log(`manifest ${manifestPath}: ${files} file(s); sections: ${sections.join(", ") || "(none)"}; mode: ${opts.apply ? "APPLY" : "dry run"}`);
  for (const shot of manifest.screenshots?.localizations?.flatMap((l: Json) => l.devices ?? []).flatMap((d: Json) => d.shots ?? []) ?? []) {
    if (statSync(shot.path).size > 500 * 1024 * 1024) throw new Error(`${basename(shot.path)}: screenshots must be under 500 MB`);
  }
  await uploadScreenshots(creds, manifest, opts);
  await uploadPreviews(creds, manifest, opts);
  if (manifest.assetLibrary) await uploadAssetLibrary(creds, manifest, opts);
  await uploadIapReviewShots(creds, manifest, opts);
  log(opts.apply ? "DONE" : "DRY RUN OK (use --apply to upload)");
}
