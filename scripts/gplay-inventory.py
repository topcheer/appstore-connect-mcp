#!/usr/bin/env python3
"""Regenerate specs/google-play-hub/api-inventory.md from the official Google Discovery documents.

Lists every method of the in-scope Google Play APIs (androidpublisher v3, gamesConfiguration,
gamesManagement, playcustomapp, playintegrity) plus the Reporting API (hand-maintained table,
Google serves no Discovery document for it) and the out-of-scope Play EMM API.

Usage:  python3 scripts/gplay-inventory.py [--out PATH]   (default: specs/google-play-hub/api-inventory.md,
       override with GPLAY_INVENTORY_OUT). Run monthly; review the diff in a PR (R-CAT-6).
"""
import json, os, re, sys, urllib.request

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.environ.get(
    "GPLAY_INVENTORY_OUT", os.path.join(REPO, "specs", "google-play-hub", "api-inventory.md")
)
if "--out" in sys.argv:
    OUT = sys.argv[sys.argv.index("--out") + 1]


def disc(url):
    return json.load(urllib.request.urlopen(url, timeout=30))


def walk(res, prefix, rows):
    for name, r in sorted(res.items()):
        path = f"{prefix}.{name}" if prefix else name
        for m, md in sorted(r.get("methods", {}).items()):
            rows.append((path, m, md.get("httpMethod"), md.get("path")))
        if "resources" in r:
            walk(r["resources"], path, rows)


def method_table(rows):
    lines = ["| Resource | Method | HTTP | Path |", "|---|---|---|---|"]
    for path, m, verb, p in rows:
        lines.append(f"| `{path}` | `{m}` | {verb} | `{p}` |")
    return lines


L = [
    "# Google Play API inventory (machine-generated)",
    "",
    "Generated 2026-12-02 from the official Discovery documents and the REST reference. Do not edit by hand -",
    "regenerate with `scripts/gplay-inventory.py` (see tasks.md). Method names are the Discovery `flatName`s;",
    "MCP operation ids use the same `resource_path_method` convention with dots turned into underscores",
    "(`edits.tracks.update` -> `edits_tracks_update`), mirroring the App Store Connect catalog.",
    "",
]

total = 0

# --- androidpublisher v3 (full table) ---
d = disc("https://androidpublisher.googleapis.com/$discovery/rest?version=v3")
rows = []
walk(d["resources"], "", rows)
groups = {}
for r in rows:
    g = r[0].split(".")[0] if "." in r[0] else r[0]
    groups[g] = groups.get(g, 0) + 1
L += [
    f"## androidpublisher v3 - Google Play Developer API ({len(rows)} methods, revision `{d.get('revision')}`)",
    "",
    "Endpoint `https://androidpublisher.googleapis.com/`  -  scope `androidpublisher` (the same scope also authorizes",
    "gamesConfiguration and playcustomapp). This is the core of the product: publishing, monetization, orders,",
    "purchases, reviews, permissions, recovery, app signing, hosted-app-store.",
    "",
    "| Resource group | Methods |",
    "|---|---|",
]
L += [f"| `{g}` | {c} |" for g, c in sorted(groups.items())]
L += ["", "<details><summary>Full method list</summary>", ""]
L += method_table(rows)
L += ["</details>", ""]
total += len(rows)

# --- playdeveloperreporting v1beta1 (REST reference; no discovery doc served) ---
rep = {
    "anomalies": {"list": ("GET", "/v1beta1/{parent=apps/*}/anomalies")},
    "apps": {
        "fetchReleaseFilterOptions": ("GET", "/v1beta1/{name=apps/*}:fetchReleaseFilterOptions"),
        "search": ("GET", "/v1beta1/apps:search"),
    },
    "vitals.anonrssandswapmemoryusage": {"get": ("GET", "/v1beta1/{name=apps/*/anonRssAndSwapMemoryUsageMetricSet}"), "query": ("POST", "/v1beta1/{name=apps/*/anonRssAndSwapMemoryUsageMetricSet}:query")},
    "vitals.anrrate": {"get": ("GET", "/v1beta1/{name=apps/*/anrRateMetricSet}"), "query": ("POST", "/v1beta1/{name=apps/*/anrRateMetricSet}:query")},
    "vitals.bitmapmemoryusage": {"get": ("GET", "/v1beta1/{name=apps/*/bitmapMemoryUsageMetricSet}"), "query": ("POST", "/v1beta1/{name=apps/*/bitmapMemoryUsageMetricSet}:query")},
    "vitals.crashrate": {"get": ("GET", "/v1beta1/{name=apps/*/crashRateMetricSet}"), "query": ("POST", "/v1beta1/{name=apps/*/crashRateMetricSet}:query")},
    "vitals.errors.counts": {"get": ("GET", "/v1beta1/{name=apps/*/errorCountMetricSet}"), "query": ("POST", "/v1beta1/{name=apps/*/errorCountMetricSet}:query")},
    "vitals.errors.issues": {"search": ("GET", "/v1beta1/{parent=apps/*}/errorIssues:search")},
    "vitals.errors.reports": {"search": ("GET", "/v1beta1/{parent=apps/*}/errorReports:search")},
    "vitals.excessivewakeuprate": {"get": ("GET", "/v1beta1/{name=apps/*/excessiveWakeupRateMetricSet}"), "query": ("POST", "/v1beta1/{name=apps/*/excessiveWakeupRateMetricSet}:query")},
    "vitals.lmkrate": {"get": ("GET", "/v1beta1/{name=apps/*/lmkRateMetricSet}"), "query": ("POST", "/v1beta1/{name=apps/*/lmkRateMetricSet}:query")},
    "vitals.slowrenderingrate": {"get": ("GET", "/v1beta1/{name=apps/*/slowRenderingRateMetricSet}"), "query": ("POST", "/v1beta1/{name=apps/*/slowRenderingRateMetricSet}:query")},
    "vitals.slowstartrate": {"get": ("GET", "/v1beta1/{name=apps/*/slowStartRateMetricSet}"), "query": ("POST", "/v1beta1/{name=apps/*/slowStartRateMetricSet}:query")},
    "vitals.stuckbackgroundwakelockrate": {"get": ("GET", "/v1beta1/{name=apps/*/stuckBackgroundWakelockRateMetricSet}"), "query": ("POST", "/v1beta1/{name=apps/*/stuckBackgroundWakelockRateMetricSet}:query")},
}
n = sum(len(v) for v in rep.values())
total += n
L += [
    f"## playdeveloperreporting v1beta1 - Play Developer Reporting API ({n} methods)",
    "",
    "Endpoint `https://playdeveloperreporting.googleapis.com/`  -  scope `playdeveloperreporting`. Google does not serve a",
    "Discovery document for this API; the list below is the official REST reference",
    "(`/play/developer/reporting/reference/rest`). v1alpha1 mirrors v1beta1 and is not catalogued.",
    "",
]
L += method_table([(r, m, v, p) for r, ms in rep.items() for m, (v, p) in ms.items()])
L.append("")

# --- small APIs ---
small = [
    ("gamesConfiguration v1configuration - Play Games Services Configuration", "https://gamesconfiguration.googleapis.com/$discovery/rest?version=v1configuration", "androidpublisher", "Phase C"),
    ("gamesManagement v1management - Play Games Services Management", "https://gamesmanagement.googleapis.com/$discovery/rest?version=v1management", "games", "Phase C"),
    ("playcustomapp v1 - Custom App Publishing (managed Google Play)", "https://playcustomapp.googleapis.com/$discovery/rest?version=v1", "androidpublisher", "Phase C, catalog-only"),
    ("playintegrity v1 - Play Integrity", "https://playintegrity.googleapis.com/$discovery/rest?version=v1", "playintegrity", "Phase C"),
]
for title, url, scope, status in small:
    d = disc(url)
    rows = []
    walk(d["resources"], "", rows)
    host = url.split("/$discovery")[0].replace("https://", "")
    L += [f"## {title} ({len(rows)} methods)", "", f"Endpoint `https://{host}/`  -  scope `{scope}`  -  status in this project: **{status}**", ""]
    L += method_table(rows)
    L.append("")
    total += len(rows)

# --- EMM (excluded) ---
d = disc("https://androidenterprise.googleapis.com/$discovery/rest?version=v1")
rows = []
walk(d["resources"], "", rows)
groups = {}
for r in rows:
    g = r[0].split(".")[0] if "." in r[0] else r[0]
    groups[g] = groups.get(g, 0) + 1
L += [
    f"## androidenterprise v1 - Google Play EMM API ({len(rows)} methods) - OUT OF SCOPE",
    "",
    "Scope `androidenterprise`. Only usable by an EMM vendor inside a managed-Google-Play enterprise (enterprise",
    "signup, DPC tokens, device policies). Different customer, different auth model; excluded. Listed for completeness:",
    "",
    "Resource groups: " + ", ".join(f"`{g}` ({c})" for g, c in sorted(groups.items())),
    "",
]

L += [
    "## Totals",
    "",
    f"- Methods in scope for this project (androidpublisher + Reporting + gamesConfiguration + gamesManagement + playcustomapp + playintegrity): **{total}**",
    f"- Excluded: androidenterprise ({len(rows)} methods).",
    "",
    "## Console-only capabilities (no public API) - surfaced by the app as deep links, never as tools",
    "",
    "| Capability | Where it lives |",
    "|---|---|",
    "| Create an app (new package) | Play Console -> All apps -> Create app |",
    "| Content rating questionnaire (IARC), target audience & content, ads, news, health/AI/financial declarations | Play Console -> App content |",
    "| Privacy policy URL, app access instructions | Play Console -> App content |",
    "| Standard Play App Signing enrolment and key rotation (the API covers self-hosted Cloud KMS keys only) | Play Console -> Integrity -> App signing |",
    "| Store listing experiments (A/B tests) | Play Console -> Store listing -> experiments |",
    "| App pre-registration | Play Console -> Production |",
    "| Managed publishing on/off | Play Console -> Publishing overview |",
    "| Review status of a release in the pipeline | Play Console -> Publishing overview |",
    "| Statistics and earnings reports (downloaded from the `pubsite_prod_rev_*` Cloud Storage bucket, not a Developer API method) | Cloud Storage - phase-2 recipe |",
]
open(OUT, "w").write("\n".join(L) + "\n")
print(f"wrote {OUT}: in-scope methods = {total}; lines = {len(L)}")
