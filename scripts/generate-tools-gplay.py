#!/usr/bin/env python3
"""Generate `rust/gplay-tools.json`: the MCP catalog of every operable Google Play REST API.

Sources
  * five Discovery documents (androidpublisher v3, gamesConfiguration,
    gamesManagement, playcustomapp, playintegrity), revisions pinned in
    `scripts/gplay-discovery-revisions.json`;
  * `scripts/gplay-reporting.json`: the Play Developer Reporting API, hand
    maintained because Google publishes no Discovery document for it.

The output has the same shape as `tools.json` (App Store Connect) plus the
provider fields consumed by `rust/src/data.rs`: `api`, `quotaBucket`,
`dangerous`, `editScoped`, `upload`, `download`.

Usage
  python3 scripts/generate-tools-gplay.py            # write rust/gplay-tools.json
  python3 scripts/generate-tools-gplay.py --check    # exit 1 when the file is stale
  GPLAY_DISCOVERY_DIR=/tmp/gplay-discovery   # offline Discovery cache directory
"""

import argparse
import json
import os
import re
import sys
import urllib.request
from collections import OrderedDict

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
REVISIONS = os.path.join(REPO, "scripts", "gplay-discovery-revisions.json")
REPORTING = os.path.join(REPO, "scripts", "gplay-reporting.json")
OUT = os.path.join(REPO, "rust", "gplay-tools.json")
CACHE = os.environ.get("GPLAY_DISCOVERY_DIR", "/tmp/gplay-discovery")

# api id -> (version, discovery url or None when hand maintained)
APIS = OrderedDict(
    [
        ("androidpublisher", ("v3", "https://androidpublisher.googleapis.com/$discovery/rest?version=v3")),
        ("reporting", ("v1beta1", None)),
        ("gamesconfiguration", ("v1configuration", "https://gamesconfiguration.googleapis.com/$discovery/rest?version=v1configuration")),
        ("gamesmanagement", ("v1management", "https://gamesmanagement.googleapis.com/$discovery/rest?version=v1management")),
        ("playcustomapp", ("v1", "https://playcustomapp.googleapis.com/$discovery/rest?version=v1")),
        ("playintegrity", ("v1", "https://playintegrity.googleapis.com/$discovery/rest?version=v1")),
    ]
)

# R-CAT-5: operations that destroy data, move money or contact users. Each
# rule must match at least one catalogued operation (asserted below) so a
# renamed method cannot silently lose its flag.
DANGEROUS = [
    (r"^appsigning\..*", "Play App Signing key management: a key change cannot be undone"),
    (r"^apprecovery\.deploy$", "Sends the recovery action to every affected device"),
    (r"^systemapks\.variants\.create$", "Changes which system APK variants are available to the enterprise"),
    (r"^purchases\.subscriptions\.cancel$", "Cancels a user's subscription"),
    (r"^purchases\.subscriptionsv2\.cancel$", "Cancels a user's subscription"),
    (r"^purchases\.subscriptionsv2\.revoke$", "Revokes a user's subscription without a refund"),
    (r"^orders\.refund$", "Refunds an order: money moves, cannot be undone"),
    (r"^externaltransactions\.refundexternaltransaction$", "Refunds an external transaction: money moves"),
    (r"^monetization\.subscriptions\.basePlans\.(batch)?[Mm]igratePrices$", "Migrates prices for every subscriber of the base plan(s)"),
    (r"^edits\..*\.deleteall$", "Deletes every resource of this kind in the edit"),
    (r"^inappproducts\.(batch)?[Dd]elete$", "Deletes in-app products; a deleted product cannot be restored"),
    (r"^monetization\.onetimeproducts\.(batch)?[Dd]elete$", "Deletes one-time products; a deleted product cannot be restored"),
    (r"^monetization\.onetimeproducts\.purchaseOptions\.(batchDelete|offers\.batchDelete)$", "Deletes purchase options or their offers in bulk"),
    (r"^monetization\.subscriptions\.delete$", "Deletes a subscription; its base plans stop being sold"),
    (r"^monetization\.subscriptions\.basePlans\.(delete|offers\.delete)$", "Deletes a base plan or an offer"),
    (r"^grants\.delete$", "Revokes a user's grant on the package"),
    (r"^users\.delete$", "Removes a user's access to the developer account"),
]

# Downloads are derived from Discovery's useMediaDownloadService; these two must be present.
EXPECTED_DOWNLOADS = {"generatedapks_download", "systemapks_variants_download"}

# Google publishes one quota per named bucket. Unknown operations count
# against "publishing" (the Publishing quota).
QUOTA_RULES = [
    (r"^purchases\.subscriptions(v2)?\.(cancel|defer|revoke)$", "subscription_updates"),
    (r"^purchases\.subscriptions\..*", "subscriptions"),
    (r"^purchases\.products(v2)?\..*", "one_time_purchases"),
    (r"^orders\..*", "orders"),
    (r"^purchases\.voidedpurchases\..*", "voided_purchases"),
    (r"^externaltransactions\..*", "external_transactions"),
]

MAX_PROPS = 60
MAX_ENUM = 40
NAME_RE = re.compile(r"^[a-z][A-Za-z0-9_]*$")
EXPECTED_TOTAL = 206


def load_discovery(api, url, check):
    """Fetch (or read from CACHE) a Discovery document; fail when its revision
    differs from the pinned one unless `--update-revisions`."""
    path = os.path.join(CACHE, f"{api}.json")
    if not os.path.exists(path):
        os.makedirs(CACHE, exist_ok=True)
        doc = json.load(urllib.request.urlopen(url, timeout=60))
        with open(path, "w") as f:
            json.dump(doc, f)
    with open(path) as f:
        doc = json.load(f)
    return doc


def op_name(disc_id):
    """`edits.tracks.update` -> `edits_tracks_update`: resource segments keep
    their camelCase (they mirror the URL), the method is lower-camel."""
    parts = disc_id.split(".")
    parts[-1] = parts[-1][0].lower() + parts[-1][1:]
    return "_".join(parts)


def first_sentence(text, limit=140):
    text = re.sub(r"\s+", " ", (text or "").replace("**", "")).strip()
    m = re.match(r"^(.*?[\.\!\?])(\s|$)", text)
    s = m.group(1) if m else text
    if not s:
        return ""
    return s if len(s) <= limit else s[: limit - 1].rstrip() + "..."


def simplify_schema(schema):
    """Parameter schema in the compact form `ToolParam.schema` understands."""
    if not isinstance(schema, dict) or not schema:
        return {"type": "string"}
    t = schema.get("type", "string")
    if t == "array":
        return {"type": "array", "items": simplify_schema(schema.get("items", {}))}
    if t == "object":
        return {"type": "object"}
    if "enum" in schema:
        return {"type": "string", "enum": schema["enum"][:MAX_ENUM]}
    return {"type": t}


def compact(schema, schemas, depth=0):
    """Body/resource schema with $refs expanded up to `depth` 3."""
    if not isinstance(schema, dict):
        return schema
    if "$ref" in schema:
        name = schema["$ref"].split("/")[-1]
        target = schemas.get(name, {})
        if depth >= 3:
            out = {"$ref": name}
            if target.get("description"):
                out["description"] = target["description"]
            return out
        out = compact(target, schemas, depth + 1)
        if isinstance(out, dict):
            out = OrderedDict(out)
            out.setdefault("id", name)
        return out
    out = OrderedDict()
    if "description" in schema:
        out["description"] = schema["description"]
    t = schema.get("type", "object")
    out["type"] = t
    if "enum" in schema:
        out["enum"] = schema["enum"][:MAX_ENUM]
        if len(schema["enum"]) > MAX_ENUM:
            out["enumTruncated"] = True
    if t == "array":
        out["items"] = compact(schema.get("items", {}), schemas, depth + 1)
    if t == "object" and "properties" in schema:
        props = OrderedDict()
        for i, (pname, pdef) in enumerate(schema["properties"].items()):
            if i >= MAX_PROPS:
                out["propertiesTruncated"] = True
                break
            props[pname] = compact(pdef, schemas, depth + 1)
        out["properties"] = props
        if schema.get("required"):
            out["required"] = schema["required"]
    return out


def walk(resources, prefix, rows):
    for rname, r in sorted(resources.items()):
        path = f"{prefix}.{rname}" if prefix else rname
        for mname, md in sorted(r.get("methods", {}).items()):
            rows.append((path, mname, md))
        if "resources" in r:
            walk(r["resources"], path, rows)
    return rows


def discovery_rows(doc):
    """Top-level methods (rare) plus every nested resource method."""
    rows = []
    for mname, md in sorted(doc.get("methods", {}).items()):
        rows.append(("", mname, md))
    return walk(doc.get("resources", {}), "", rows)


def quota_bucket(api, disc_id):
    if api == "reporting":
        return "reporting"
    for pattern, bucket in QUOTA_RULES:
        if re.match(pattern, disc_id):
            return bucket
    return "publishing"


# Scope short names per API for the hand-written Reporting catalog (the
# Discovery documents carry scopes per method).
API_SCOPES = {"reporting": ["playdeveloperreporting"]}


def method_scopes(api, scopes):
    """Short scope names (the last URL segment) an operation needs, deduplicated.

    Kept short so the catalog stays compact; `get_tool_details` expands them to
    the full `https://www.googleapis.com/auth/<name>` URLs.
    """
    names = []
    for s in scopes or API_SCOPES.get(api, []):
        name = s.rsplit("/", 1)[-1].removeprefix("auth.")
        if name and name not in names:
            names.append(name)
    return names


def danger_reason(disc_id):
    for pattern, reason in DANGEROUS:
        if re.match(pattern, disc_id):
            return pattern, reason
    return None


def extract_param(name, p):
    return {
        "name": name,
        "required": bool(p.get("required", False)),
        "description": ("Deprecated. " if p.get("deprecated") else "") + (p.get("description", "") or ""),
        "schema": simplify_schema(p),
    }


def generate(check_only=False):
    revisions = {}
    with open(REVISIONS) as f:
        revisions = json.load(f)

    tools = []
    body_schemas = OrderedDict()
    resource_schemas = OrderedDict()
    stats = {"total": 0, "by_method": {}}
    matched_rules = set()
    uploads, downloads, edit_scoped = [], [], 0
    api_revisions = OrderedDict()

    for api, (version, url) in APIS.items():
        if api == "reporting":
            with open(REPORTING) as f:
                src = json.load(f)
            doc_schemas = src["schemas"]
            rows = []
            for md in src["methods"]:
                rpath, mname = md["id"].rsplit(".", 1)
                rows.append((rpath, mname, md))
            api_revisions[api] = "hand-maintained (" + src["reference"] + ")"
        else:
            doc = load_discovery(api, url, check_only)
            if doc.get("revision") != revisions.get(api):
                sys.exit(
                    f"{api}: Discovery revision {doc.get('revision')} differs from pinned "
                    f"{revisions.get(api)}; review the diff and update scripts/gplay-discovery-revisions.json"
                )
            doc_schemas = doc.get("schemas", {})
            rows = discovery_rows(doc)
            api_revisions[api] = doc.get("revision")

        for rpath, mname, md in rows:
            disc_id = f"{rpath}.{mname}" if rpath else mname
            name = op_name(disc_id)
            if not NAME_RE.match(name):
                sys.exit(f"operation id {name!r} fails {NAME_RE.pattern}")
            # Discovery paths are relative to the service root (`androidpublisher/v3/...`);
            # the catalog stores them rooted so `join_path` composes with the base URL.
            path = "/" + md["path"].lstrip("/")
            method = md["httpMethod"].upper()

            params = md.get("parameters", {})
            path_params = [extract_param(n, p) for n, p in params.items() if p.get("location") == "path"]
            query_params = [extract_param(n, p) for n, p in params.items() if p.get("location") == "query"]
            # `{+parent}` / `{resourceId+}` are Discovery's "unordered" syntax for the same params.
            missing = [
                seg.strip("{}+")
                for seg in re.findall(r"\{[^}]+\}", path)
                if "=" not in seg and seg.strip("{}+") not in params
            ]
            if missing:
                sys.exit(f"{name}: path params {missing} not documented")

            summary = first_sentence(md.get("description")) or f"{method} {path}"

            tool = OrderedDict()
            tool["name"] = name
            tool["summary"] = summary
            tool["description"] = summary
            tool["method"] = method
            tool["path"] = path
            tool["category"] = f"{api}.{rpath}" if rpath else api
            tool["pathParams"] = path_params
            tool["queryParams"] = query_params
            has_body = "request" in md
            tool["hasBody"] = has_body
            tool["api"] = api
            tool["quotaBucket"] = quota_bucket(api, disc_id)
            tool["scopes"] = method_scopes(
                api, API_SCOPES.get(api) or md.get("scopes") or list(doc.get("auth", {}).get("oauth2", {}).get("scopes", {}).keys())
            )

            if has_body:
                ref = md["request"]["$ref"]
                key = f"gplay:{api}:{ref.split('/')[-1]}"
                body_schemas[key] = compact(md["request"], doc_schemas)
                tool["bodySchemaRef"] = key
            if "response" in md and "$ref" in md["response"]:
                ref = md["response"]["$ref"]
                rname = ref.split("/")[-1]
                key = f"gplay:{api}:{rname}"
                if key not in resource_schemas:
                    resource_schemas[key] = compact(md["response"], doc_schemas)
                tool["responseSchema"] = {"kind": "json", "data": {"resourceRef": key, "resourceType": rname}}
            if "metricSet" in md:
                tool["metricSet"] = md["metricSet"]

            media = md.get("mediaUpload", {})
            simple = media.get("protocols", {}).get("simple", {})
            if md.get("supportsMediaUpload") and simple.get("multipart"):
                tool["upload"] = OrderedDict(
                    [
                        ("kind", "multipart"),
                        ("mediaTypes", media.get("accept", [])),
                        ("maxSize", int(media.get("maxSize", 0)) or None),
                        ("uploadPath", "/" + simple["path"].lstrip("/")),
                    ]
                )
                uploads.append(name)
            if md.get("useMediaDownloadService"):
                # Served by the media-download service: `{rootUrl}download/{servicePath}{flatPath}`.
                tool["download"] = True
                tool["downloadPath"] = "/download/" + md.get("flatPath", path.lstrip("/")).lstrip("/")
                downloads.append(name)
            if "{editId}" in path:
                tool["editScoped"] = True
                edit_scoped += 1
            hit = danger_reason(disc_id)
            if hit:
                matched_rules.add(hit[0])
                tool["dangerous"] = hit[1]

            tools.append(tool)
            stats["total"] += 1
            stats["by_method"][method] = stats["by_method"].get(method, 0) + 1

    names = [t["name"] for t in tools]
    dupes = sorted({n for n in names if names.count(n) > 1})
    if dupes:
        sys.exit(f"duplicate operation ids across APIs: {dupes}")
    stale = [p for p, _ in DANGEROUS if p not in matched_rules]
    if stale:
        sys.exit(f"dangerous rules match nothing (method renamed?): {stale}")
    if not EXPECTED_DOWNLOADS <= set(downloads):
        sys.exit(f"expected the generatedApks/systemApk download methods, got {downloads}")
    if stats["total"] != EXPECTED_TOTAL:
        sys.exit(f"expected {EXPECTED_TOTAL} operations, got {stats['total']}")

    tools.sort(key=lambda t: (t["category"], t["name"]))
    by_api = OrderedDict((api, sum(1 for t in tools if t["api"] == api)) for api in APIS)
    output = OrderedDict(
        [
            ("$comment", "Auto-generated by scripts/generate-tools-gplay.py from Google Discovery documents. Do not edit by hand."),
            ("provider", "google-play"),
            ("apiVersion", "v3#" + (api_revisions.get("androidpublisher") or "")),
            ("apiRevisions", api_revisions),
            ("baseUrl", "https://androidpublisher.googleapis.com"),
            ("baseUrls", {api: url.split("/$discovery")[0] + "/" for api, (_, url) in APIS.items() if url}),
            ("stats", dict(stats, by_api=by_api)),
            ("categories", sorted({t["category"] for t in tools})),
            ("bodySchemas", body_schemas),
            ("resourceSchemas", resource_schemas),
            ("tools", tools),
        ]
    )
    text = json.dumps(output, separators=(",", ":"), ensure_ascii=True) + "\n"
    if check_only:
        with open(OUT) as f:
            if f.read() != text:
                sys.exit(f"{OUT} is stale; run scripts/generate-tools-gplay.py")
        print(f"up to date: {stats['total']} ops")
        return
    with open(OUT, "w") as f:
        f.write(text)
    print(
        f"wrote {OUT}: {stats['total']} ops ({', '.join(f'{k}={v}' for k, v in by_api.items())}); "
        f"uploads={len(uploads)} downloads={len(downloads)} editScoped={edit_scoped} "
        f"dangerous={sum(1 for t in tools if 'dangerous' in t)}"
    )
    print("uploads:", ", ".join(uploads))


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--check", action="store_true", help="exit 1 when rust/gplay-tools.json is stale")
    args = ap.parse_args()
    generate(check_only=args.check)
