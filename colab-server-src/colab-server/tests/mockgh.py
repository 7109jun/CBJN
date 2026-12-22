"""Minimal fake of the GitHub Gist API: POST /gists, GET/PATCH /gists/<id>. Logs every request."""
import http.server, json, sys

PORT, TOKEN, LOG = int(sys.argv[1]), sys.argv[2], sys.argv[3]
gists = {}

class H(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def log_message(self, *a): pass

    def reply(self, code, obj):
        body = json.dumps(obj).encode()
        self.send_response(code); self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body))); self.end_headers(); self.wfile.write(body)

    def handle_any(self):
        n = int(self.headers.get("Content-Length") or 0)
        raw = self.rfile.read(n) if n else b""
        body = json.loads(raw) if raw else None
        ok = self.headers.get("Authorization") == f"Bearer {TOKEN}"
        with open(LOG, "a") as f:
            f.write(json.dumps({"method": self.command, "path": self.path, "auth": ok, "body": body}) + "\n")
        if not ok:
            return self.reply(401, {"message": "Bad credentials"})
        parts = self.path.strip("/").split("/")
        if self.command == "POST" and parts == ["gists"]:
            gid = f"g{len(gists) + 1}"
            gists[gid] = {n: {"content": f["content"]} for n, f in body["files"].items()}
            return self.reply(201, {"id": gid})
        if len(parts) == 2 and parts[0] == "gists" and parts[1] in gists:
            if self.command == "PATCH":
                for n, f in body["files"].items(): gists[parts[1]][n] = {"content": f["content"]}
            return self.reply(200, {"id": parts[1], "files": gists[parts[1]]})
        self.reply(404, {"message": "Not Found"})

    do_GET = do_POST = do_PATCH = handle_any

http.server.ThreadingHTTPServer(("127.0.0.1", PORT), H).serve_forever()
