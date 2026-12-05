#!/usr/bin/env python3
"""Live-transport rehearsal of msstore-mcp against a local mock of Azure AD, the
Store API and the Azure Blob upload (no demo mode).

Proves what demo mode cannot: the client-credentials grant, bearer auth, the
401 re-mint, 429/5xx backoff, the PUT to the SAS URL, error normalisation and
the upload-root guard. Exit code 0 only when every assertion holds.
"""
import json, os, subprocess, sys, tempfile, threading, zipfile
from http.server import BaseHTTPRequestHandler, HTTPServer

root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
binary = sys.argv[1] if len(sys.argv) > 1 else os.path.join(root, "rust/target/debug/msstore-mcp")

class State:
    mints = 0
    tokens = []
    auth_fail_once = True
    rate_limit_once = True
    uploads = []
    status_calls = 0
state = State()

class Handler(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass
    def reply(self, code, body=None, ctype="application/json"):
        data = b"" if body is None else (body if isinstance(body, bytes) else json.dumps(body).encode())
        self.send_response(code)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        if data:
            self.wfile.write(data)
    def read_body(self):
        n = int(self.headers.get("Content-Length") or 0)
        return self.rfile.read(n) if n else b""
    def do_POST(self):
        if self.path.startswith("/tenant/oauth2/token"):
            form = self.read_body().decode()
            state.mints += 1
            if "client_id=good" not in form or "client_secret=s3cret" not in form:
                return self.reply(200, {"error": "invalid_client", "error_description": "AADSTS7000215: Invalid client secret is provided."})
            if "resource=" not in form:
                return self.reply(400, {"error": "invalid_request"})
            state.tokens.append(f"tok-{state.mints}")
            return self.reply(200, {"access_token": state.tokens[-1], "token_type": "Bearer", "expires_in": 3599})
        return self.reply(404, {"error": {"code": "NotFound"}})
    def do_PUT(self):
        if self.path.startswith("/upload?sv="):
            data = self.read_body()
            state.uploads.append({"bytes": len(data), "blob": self.headers.get("x-ms-blob-type"), "ctype": self.headers.get("Content-Type")})
            return self.reply(201)
        return self.reply(404)
    def do_GET(self):
        auth = self.headers.get("Authorization", "")
        if self.path == "/v1.0/my/applications?top=5":
            # First call: the cached token is rejected -> the client must re-mint once.
            if state.auth_fail_once:
                state.auth_fail_once = False
                return self.reply(401, {"error": {"code": "Unauthorized", "message": "token expired"}})
            if auth != f"Bearer {state.tokens[-1]}" or len(state.tokens) < 2:
                return self.reply(401, {"error": {"code": "Unauthorized", "message": f"stale token ({state.mints} mints)"}})
            # Then a 429 that must be retried with backoff.
            if state.rate_limit_once:
                state.rate_limit_once = False
                self.send_response(429)
                self.send_header("Retry-After", "1")
                self.send_header("Content-Length", "0")
                self.end_headers()
                return
            return self.reply(200, {"value": [{"id": "9NBLGGH4R315", "primaryName": "Mock app"}], "totalCount": 1})
        if self.path == "/v1.0/my/applications/9NBLGGH4R315/submissions/115/status":
            state.status_calls += 1
            if state.status_calls == 1:
                return self.reply(503, "<html>busy</html>", "text/html")
            return self.reply(200, {"status": "Certification", "statusDetails": {"errors": [], "warnings": []}})
        if self.path == "/v1.0/my/applications/9NZZZZZZZZZZ":
            return self.reply(404, {"code": "NotFound", "message": "Application '9NZZZZZZZZZZ' was not found"})
        if self.path == "/v1.0/my/applications/9NBLGGH4R315/submissions/115":
            return self.reply(409, {"code": "InvalidState", "message": "Submission is in an invalid state."})
        return self.reply(404, {"error": {"code": "NotFound", "message": self.path}})

server = HTTPServer(("127.0.0.1", 0), Handler)
port = server.server_address[1]
threading.Thread(target=server.serve_forever, daemon=True).start()

tmp = tempfile.mkdtemp(prefix="msstore-mock-")
zpath = os.path.join(tmp, "pkg.zip")
with zipfile.ZipFile(zpath, "w") as z:
    z.writestr("Contoso_1.1.0.0_x64.msix", "x" * 1200)
outside = os.path.join(tempfile.mkdtemp(prefix="msstore-outside-"), "evil.zip")
with zipfile.ZipFile(outside, "w") as z:
    z.writestr("evil.appx", "nope")

env = dict(
    os.environ,
    MICROSOFT_STORE_TENANT_ID="tenant", MICROSOFT_STORE_CLIENT_ID="good", MICROSOFT_STORE_CLIENT_SECRET="s3cret",
    MSSTORE_AUTH_BASE=f"http://127.0.0.1:{port}", MSSTORE_API_BASE=f"http://127.0.0.1:{port}/v1.0/my",
    MSSTORE_UPLOAD_ROOTS=tmp, MCP_VERBOSE="",
)
env.pop("MCP_DEMO", None)
proc = subprocess.Popen([binary, "--transport", "stdio"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=env)
counter = [0]
fails = []

def rpc(method, params=None):
    counter[0] += 1
    rid = counter[0]
    proc.stdin.write((json.dumps({"jsonrpc": "2.0", "id": rid, "method": method, "params": params or {}}) + "\n").encode())
    proc.stdin.flush()
    while True:
        line = proc.stdout.readline()
        if not line:
            raise SystemExit("server closed stdout: " + proc.stderr.read().decode())
        msg = json.loads(line)
        if msg.get("id") == rid:
            return msg.get("result") or msg.get("error")

def api(op, **args):
    r = rpc("tools/call", {"name": "call_api", "arguments": {"name": op, "arguments": args}})
    text = r["content"][0]["text"]
    try:
        return json.loads(text), bool(r.get("isError"))
    except json.JSONDecodeError:
        return text, bool(r.get("isError"))

def check(cond, what):
    print(("PASS " if cond else "FAIL ") + what)
    if not cond:
        fails.append(what)

rpc("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "mock-e2e", "version": "0"}})
# Startup mints once (the server proves the key before serving).
check(state.mints == 1 and state.tokens == ["tok-1"], f"startup mints one token ({state.tokens})")

apps, err = api("applications_list", top=5)
check(not err and apps["value"][0]["id"] == "9NBLGGH4R315", "applications_list over the live transport after 401 re-mint + 429 retry")
check(state.mints == 3, f"exactly one re-mint after 401 ({state.mints} mints: startup, first call, re-mint)")
apps2, err = api("applications_list", top=5)
check(not err and state.mints == 3, "cached token reused (no extra mint)")

st, err = api("applications_submissions_status", applicationId="9NBLGGH4R315", submissionId="115")
check(not err and st["status"] == "Certification" and state.status_calls == 2, "503 retried once with backoff")

nf, err = api("applications_get", applicationId="9NZZZZZZZZZZ")
check(err and "HTTP 404 NotFound" in nf and "Hint:" in nf, f"404 normalised with a hint: {nf[:120]!r}")
inv, err = api("applications_submissions_get", applicationId="9NBLGGH4R315", submissionId="115")
check(err and "HTTP 409 InvalidState" in inv and "pending submission" in inv, "409 InvalidState carries the pending-submission hint")

bad, err = api("flights_delete", applicationId="9NBLGGH4R315", flightId="7bfc11d5-f710-47c5-8a98-e04bb5aad310")
check(err and "confirm: true" in bad, "dangerous call refused without confirm (live)")

blocked, err = api("applications_submissions_uploadarchive", applicationId="9NBLGGH4R315", submissionId="115", sasUrl=f"http://127.0.0.1:{port}/upload?sv=demo", filePath=outside)
check(err and "PATH_NOT_ALLOWED" in blocked, "a file outside MSSTORE_UPLOAD_ROOTS is refused")
nosas, err = api("applications_submissions_uploadarchive", applicationId="9NBLGGH4R315", submissionId="115", filePath=zpath)
check(err and "sasUrl" in nosas, "upload without sasUrl is refused")
up, err = api("applications_submissions_uploadarchive", applicationId="9NBLGGH4R315", submissionId="115", sasUrl=f"http://127.0.0.1:{port}/upload?sv=demo", filePath=zpath)
check(not err and up["ok"] and up["httpStatus"] == 201 and up["files"] == ["Contoso_1.1.0.0_x64.msix"], f"SAS upload PUT succeeded: {up}")
check(state.uploads and state.uploads[0]["blob"] == "BlockBlob" and state.uploads[0]["ctype"] == "application/zip", f"PUT carried x-ms-blob-type BlockBlob: {state.uploads}")

import base64
b64 = base64.b64encode(open(zpath, "rb").read()).decode()
up2, err = api("applications_submissions_uploadarchive", applicationId="9NBLGGH4R315", submissionId="115", sasUrl=f"http://127.0.0.1:{port}/upload?sv=demo", contentBase64=b64)
check(not err and up2["fileName"] == "archive.zip" and up2["bytes"] == up["bytes"], "contentBase64 upload takes the same path")

proc.stdin.close()
try:
    proc.wait(timeout=10)
except subprocess.TimeoutExpired:
    proc.kill()
server.shutdown()
print(f"\n{'ALL PASSED' if not fails else str(len(fails)) + ' FAILED'}")
sys.exit(1 if fails else 0)
