"""Test origin server: Range support, redirects, Content-Disposition, no-range, flaky, slow."""
import http.server, os, sys, tarfile, zipfile, time, threading, hashlib

WWW = sys.argv[1]
PORT = int(sys.argv[2])
os.makedirs(WWW, exist_ok=True)

def make(name, size):
    base = bytes(range(251))
    data = (base * (size // 251 + 1))[:size]
    with open(os.path.join(WWW, name), "wb") as f:
        f.write(data)

make("big.bin", 40 * 1024 * 1024)
make("small.bin", 1024 * 1024)
make("norange.bin", 5 * 1024 * 1024)
make("flaky.bin", 24 * 1024 * 1024)
make("empty.bin", 0)

# archives with a nested tree, plus hostile entries
src = os.path.join(WWW, "_src"); os.makedirs(os.path.join(src, "sub/deeper"), exist_ok=True)
open(os.path.join(src, "a.txt"), "w").write("hello a\n")
open(os.path.join(src, "sub/b.txt"), "w").write("hello b\n")
open(os.path.join(src, "sub/deeper/c.txt"), "w").write("hello c\n")
with tarfile.open(os.path.join(WWW, "pack.tar.gz"), "w:gz") as t:
    t.add(src, arcname="pack")
    ti = tarfile.TarInfo("pack/link"); ti.type = tarfile.SYMTYPE; ti.linkname = "/etc/passwd"; t.addfile(ti)
    import io
    evil = tarfile.TarInfo("../evil-tar.txt"); data = b"evil"; evil.size = len(data); t.addfile(evil, io.BytesIO(data))
with zipfile.ZipFile(os.path.join(WWW, "pack.zip"), "w") as z:
    z.write(os.path.join(src, "a.txt"), "pack/a.txt")
    z.write(os.path.join(src, "sub/b.txt"), "pack/sub/b.txt")
    z.writestr("../evil-zip.txt", "evil")

flaky_count = {"n": 0}
lock = threading.Lock()

class H(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def log_message(self, *a): pass

    def do_HEAD(self): self.do_GET()

    def serve_file(self, name, ranges=True, headers=None, flaky=False, slow=False):
        path = os.path.join(WWW, name)
        size = os.path.getsize(path)
        rng = self.headers.get("Range")
        start, end, code = 0, size - 1, 200
        if rng and ranges and rng.startswith("bytes="):
            a, b = rng[6:].split("-")
            start = int(a); end = int(b) if b else size - 1
            end = min(end, size - 1)
            if size == 0 or start >= size:
                self.send_response(416); self.send_header("Content-Range", f"bytes */{size}")
                self.send_header("Content-Length", "0"); self.end_headers(); return
            code = 206
        length = end - start + 1 if size else 0
        self.send_response(code)
        self.send_header("Content-Length", str(length))
        self.send_header("Content-Type", "application/octet-stream")
        if ranges: self.send_header("Accept-Ranges", "bytes")
        if code == 206: self.send_header("Content-Range", f"bytes {start}-{end}/{size}")
        for k, v in (headers or {}).items(): self.send_header(k, v)
        self.end_headers()
        if self.command == "HEAD" or length == 0: return
        drop_after = None
        if flaky:
            with lock:
                flaky_count["n"] += 1
                if flaky_count["n"] % 3 == 0: drop_after = length // 2
        sent = 0
        with open(path, "rb") as f:
            f.seek(start)
            while sent < length:
                n = min(64 * 1024, length - sent)
                if drop_after is not None and sent >= drop_after:
                    self.close_connection = True
                    try: self.connection.shutdown(2)
                    except Exception: pass
                    return
                self.wfile.write(f.read(n)); sent += n
                if slow: time.sleep(0.1)

    def do_GET(self):
        p = self.path.split("?")[0]
        # one write() per line: handler threads must not interleave pieces of each other's lines
        sys.stdout.write("REQ %s %s %s\n" % (self.command, p, self.headers.get("Range")))
        sys.stdout.flush()
        if p == "/big.bin": return self.serve_file("big.bin")
        if p == "/small.bin": return self.serve_file("small.bin")
        if p == "/empty.bin": return self.serve_file("empty.bin")
        if p == "/norange.bin": return self.serve_file("norange.bin", ranges=False)
        if p == "/flaky.bin": return self.serve_file("flaky.bin", flaky=True)
        if p == "/slow.bin": return self.serve_file("big.bin", slow=True)
        if p == "/pack.tar.gz": return self.serve_file("pack.tar.gz")
        if p == "/pack.zip": return self.serve_file("pack.zip")
        if p == "/cd":
            return self.serve_file("small.bin", headers={"Content-Disposition": 'attachment; filename="named file.bin"'})
        if p == "/redir":
            self.send_response(302); self.send_header("Location", "/big.bin"); self.send_header("Content-Length", "0"); self.end_headers(); return
        if p == "/needs-auth":
            if self.headers.get("X-Secret") != "s3cret":
                self.send_response(403); self.send_header("Content-Length", "0"); self.end_headers(); return
            return self.serve_file("small.bin")
        self.send_response(404); self.send_header("Content-Length", "0"); self.end_headers()

http.server.ThreadingHTTPServer(("127.0.0.1", PORT), H).serve_forever()
