#!/usr/bin/env python3
"""End-to-end rehearsal of msstore-mcp over stdio in demo mode (MCP_DEMO=1).

Drives the real binary through initialize -> tools/list -> prompts/list ->
search_apis -> get_tool_details -> the full app submission workflow
(create -> uploadarchive (real ZIP) -> update -> commit -> status polls) ->
flight + add-on flows -> a destructive call without/with confirm.
Exit code 0 only when every assertion holds.
"""
import json, os, subprocess, sys, tempfile, zipfile

root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
binary = sys.argv[1] if len(sys.argv) > 1 else os.path.join(root, "rust/target/debug/msstore-mcp")
tmp = tempfile.mkdtemp(prefix="msstore-e2e-")
zpath = os.path.join(tmp, "newpkg.zip")
with zipfile.ZipFile(zpath, "w") as z:
    z.writestr("Contoso_1.1.0.0_x64.msix", "fake package bytes")
    z.writestr("images/screenshot2.png", "fake png")

env = dict(os.environ, MCP_DEMO="1", MSSTORE_UPLOAD_ROOTS=tmp)
proc = subprocess.Popen([binary, "--transport", "stdio"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, env=env)
counter = [0]

def rpc(method, params=None, notify=False):
    if notify:
        proc.stdin.write((json.dumps({"jsonrpc": "2.0", "method": method, "params": params or {}}) + "\n").encode())
        proc.stdin.flush()
        return None
    counter[0] += 1
    rid = counter[0]
    proc.stdin.write((json.dumps({"jsonrpc": "2.0", "id": rid, "method": method, "params": params or {}}) + "\n").encode())
    proc.stdin.flush()
    while True:
        line = proc.stdout.readline()
        if not line:
            raise SystemExit("server closed stdout")
        msg = json.loads(line)
        if msg.get("id") == rid:
            if "error" in msg:
                raise SystemExit(f"rpc error for {method}: {msg['error']}")
            return msg["result"]

def call_tool(name, arguments):
    r = rpc("tools/call", {"name": name, "arguments": arguments})
    text = r["content"][0]["text"]
    is_error = bool(r.get("isError"))
    try:
        return json.loads(text), is_error
    except json.JSONDecodeError:
        return text, is_error

def api(op, **args):
    body, is_error = call_tool("call_api", {"name": op, "arguments": args})
    return body, is_error

def etext(body):
    """Error payload as text (isError content is plain text, not JSON)."""
    return body if isinstance(body, str) else json.dumps(body)

fails = []
def check(cond, what):
    print(("PASS " if cond else "FAIL ") + what)
    if not cond:
        fails.append(what)

init = rpc("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "e2e", "version": "0"}})
check(init["serverInfo"]["name"].endswith("msstore-mcp"), f"initialize: serverInfo {init['serverInfo']}")
check("Microsoft Store" in init["instructions"] and "msstore-submit-app" in init["instructions"], "instructions carry the Microsoft recipes")
rpc("notifications/initialized", notify=True)

tools = rpc("tools/list")["tools"]
check([t["name"] for t in tools] == ["search_apis", "get_tool_details", "call_api", "list_categories"], "tools/list = the 4 tools")
check("microsoft-store" in tools[0]["inputSchema"]["properties"]["provider"]["enum"], "search_apis knows the microsoft-store provider")
check("MSSTORE_UPLOAD_ROOTS" in tools[2]["inputSchema"]["properties"]["arguments"]["description"], "call_api describes the Store arguments")

prompts = rpc("prompts/list")["prompts"]
ids = [p["name"] for p in prompts]
check(ids == ["msstore-submit-app", "msstore-update-listing", "msstore-gradual-rollout", "msstore-manage-flight", "msstore-create-addon", "msstore-submission-status"], f"prompts/list = 6 msstore recipes: {ids}")
recipe = rpc("prompts/get", {"name": "msstore-submit-app", "arguments": {"application_id": "9NBLGGH4R315", "file": zpath, "package_file": "Contoso_1.1.0.0_x64.msix"}})
rtext = recipe["messages"][0]["content"]["text"]
check("applications_submissions_uploadarchive" in rtext and zpath in rtext and "fileUploadUrl" in rtext, "prompts/get renders the submit recipe with args")

cats, _ = call_tool("list_categories", {})
check(cats["totalTools"] == 32, f"list_categories counts 32 operations ({cats['totalTools']})")

search, _ = call_tool("search_apis", {"query": "upload package"})
check(search["results"][0]["name"] == "applications_submissions_uploadarchive", f"search ranks the archive upload first: {search['results'][0]['name']}")
search2, _ = call_tool("search_apis", {"query": "beta testers"})
names2 = [r["name"] for r in search2["results"]]
check("flights_create" in names2[:3], f"synonym 'beta testers' finds flights: {names2[:3]}")

details, _ = call_tool("get_tool_details", {"name": "applications_submissions_update"})
check(details["method"] == "PUT" and details["hasBody"] and "microsoftStore" in details and details["bodySchema"], "get_tool_details: PUT + bodySchema + microsoftStore block")
details_up, _ = call_tool("get_tool_details", {"name": "applications_submissions_uploadarchive"})
check(details_up["microsoftStore"]["uploadArgs"]["sasUrl"], "get_tool_details: archive upload arguments")
details_del, _ = call_tool("get_tool_details", {"name": "flights_delete"})
check(details_del["microsoftStore"]["dangerous"] is True, "get_tool_details: dangerous flag on flights_delete")

# ── app submission workflow ────────────────────────────────────────────────
apps, err = api("applications_list", top=10)
check(not err and apps["totalCount"] == 2 and apps["value"][0]["id"] == "9NBLGGH4R315", "applications_list returns the fixture apps")

app, err = api("applications_get", applicationId="9NBLGGH4R315")
check(not err and app["primaryName"] == "Contoso sample app" and app["pendingApplicationSubmission"] is None, "applications_get before the draft")

created, err = api("applications_submissions_create", applicationId="9NBLGGH4R315")
sid = created["id"]
check(not err and created["status"] == "PendingCommit" and "fileUploadUrl" in created and "sv=demo-sig" in created["fileUploadUrl"], "submissions_create: PendingCommit + fileUploadUrl")
check(created["applicationPackages"][0]["fileName"] == "contoso_1.0.2.0.appx", "create copies the published packages")

app, _ = api("applications_get", applicationId="9NBLGGH4R315")
check(app["pendingApplicationSubmission"]["id"] == sid, "pendingApplicationSubmission points at the draft")

dup, err = api("applications_submissions_create", applicationId="9NBLGGH4R315")
check(err and "HTTP 409" in etext(dup) and "pending submission already exists" in etext(dup), "second create -> 409 (pending exists)")

status_early, err = api("applications_submissions_status", applicationId="9NBLGGH4R315", submissionId=sid)
check(err and "HTTP 409" in etext(status_early) and "not been committed" in etext(status_early), "status before commit -> 409 InvalidOperation")

up, err = api("applications_submissions_uploadarchive", applicationId="9NBLGGH4R315", submissionId=sid, sasUrl=created["fileUploadUrl"], filePath=zpath)
check(not err and up["ok"] and up["demo"] and up["files"] == ["Contoso_1.1.0.0_x64.msix", "images/screenshot2.png"] and len(up["sha256"]) == 64, f"uploadarchive (demo) lists the zip entries: {up}")

created["applicationPackages"] = [{"fileName": "Contoso_1.1.0.0_x64.msix", "fileStatus": "PendingUpload", "minimumDirectXVersion": "None", "minimumSystemRam": "None"}]
updated, err = api("applications_submissions_update", applicationId="9NBLGGH4R315", submissionId=sid, _body=created)
check(not err and updated["applicationPackages"][0]["fileStatus"] == "PendingUpload" and updated["id"] == sid, "submissions_update keeps the id and takes the new package")

committed, err = api("applications_submissions_commit", applicationId="9NBLGGH4R315", submissionId=sid)
check(not err and committed["errors"] == [], "submissions_commit")

statuses = []
for _ in range(5):
    st, err = api("applications_submissions_status", applicationId="9NBLGGH4R315", submissionId=sid)
    statuses.append(st["status"])
check(statuses == ["CommitStarted", "PreProcessing", "Certification", "Publishing", "Published"], f"status walks to Published: {statuses}")

app, _ = api("applications_get", applicationId="9NBLGGH4R315")
check(app["lastPublishedApplicationSubmission"]["id"] == sid and app["pendingApplicationSubmission"] is None, "published slot updated, pending cleared")

# MissingFiles path: new draft with a package never uploaded
c2, _ = api("applications_submissions_create", applicationId="9NBLGGH4R315")
c2["applicationPackages"] = [{"fileName": "never_uploaded.appx", "fileStatus": "PendingUpload", "minimumDirectXVersion": "None", "minimumSystemRam": "None"}]
api("applications_submissions_update", applicationId="9NBLGGH4R315", submissionId=c2["id"], _body=c2)
api("applications_submissions_commit", applicationId="9NBLGGH4R315", submissionId=c2["id"])
api("applications_submissions_status", applicationId="9NBLGGH4R315", submissionId=c2["id"])
st, _ = api("applications_submissions_status", applicationId="9NBLGGH4R315", submissionId=c2["id"])
check(st["status"] == "PreProcessingFailed" and st["statusDetails"]["errors"][0]["code"] == "MissingFiles", "ingestion fails with MissingFiles for a never-uploaded package")
upd_err, err = api("applications_submissions_update", applicationId="9NBLGGH4R315", submissionId=c2["id"], _body=c2)
check(err and "already been committed" in etext(upd_err), "committed draft cannot be updated")

# ── flights and add-ons ────────────────────────────────────────────────────
flights, _ = api("applications_listflights", applicationId="9NBLGGH4R315")
check(flights["totalCount"] == 1 and flights["value"][0]["friendlyName"] == "Beta testers", "listflights")
fid = flights["value"][0]["flightId"]
fsub, err = api("flights_submissions_create", applicationId="9NBLGGH4R315", flightId=fid)
check(not err and fsub["flightPackages"][0]["fileName"] == "contoso_1.0.3.0.appx", "flight submission copies the published flight packages")

addons, _ = api("inappproducts_list")
check(addons["totalCount"] == 2, "inappproducts_list")
new_addon, err = api("inappproducts_create", _body={"applicationIds": ["9NBLGGH29DM8"], "productId": "TipJar", "productType": "Consumable"})
check(not err and new_addon["productId"] == "TipJar" and new_addon["applications"]["value"][0]["id"] == "9NBLGGH29DM8", "inappproducts_create")
aid = new_addon["id"]
asub, err = api("inappproducts_submissions_create", inAppProductId=aid)
check(not err and asub["status"] == "PendingCommit" and asub["listings"]["en-us"]["baseListing"]["title"] == "New add-on", "add-on first submission template")
bad_addon, err = api("inappproducts_create", _body={"applicationIds": ["9NBLGGH29DM8"], "productId": "X", "productType": "StoreManaged"})
check(err and "Durable or Consumable" in etext(bad_addon) and "Hint:" in etext(bad_addon), "bad productType -> 400 with a hint")

# ── destructive gate ───────────────────────────────────────────────────────
denied, err = api("flights_delete", applicationId="9NBLGGH4R315", flightId=fid)
check(err and "confirm: true" in etext(denied), "flights_delete without confirm is refused")
done, err = api("flights_delete", applicationId="9NBLGGH4R315", flightId=fid, confirm=True)
check(not err and done == "(204 No Content)", f"flights_delete with confirm -> {done!r}")

# ── paging + unknown op + arg validation ───────────────────────────────────
page, _ = api("applications_list", top=1)
check(page["totalCount"] == 2 and len(page["value"]) == 1 and page["@nextLink"].startswith("applications?skip=1"), "paging returns @nextLink")
unknown, err = api("nope_nothing")
check(err and "unknown operation" in etext(unknown).lower() and "search_apis" in etext(unknown), "unknown operation -> error pointing at search_apis")
missing, err = api("applications_get")
check(err and "applicationId" in etext(missing), "missing path parameter -> error")

proc.stdin.close()
proc.wait(timeout=10)
print(f"\n{'ALL PASSED' if not fails else str(len(fails)) + ' FAILED'} ({tmp})")
sys.exit(1 if fails else 0)
