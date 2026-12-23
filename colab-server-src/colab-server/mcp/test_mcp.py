"""End-to-end test: starts a real `cs serve` (no tunnel) and drives every tool through an MCP client.

Run:  CS_BIN=../target/debug/cs python3 test_mcp.py
"""
import asyncio, os, shutil, socket, subprocess, sys, tempfile, time
from pathlib import Path

HERE = Path(__file__).parent
CS_BIN = os.path.abspath(os.environ.get("CS_BIN", "cs"))
tmp = Path(tempfile.mkdtemp(prefix="cs-mcp-test-"))
remote_root, local_root = tmp / "remote", tmp / "local"
remote_root.mkdir(); local_root.mkdir()
(local_root / "proj").mkdir()
(local_root / "proj" / "a.py").write_text("print('hi')\n")
(remote_root / "logs").mkdir()
(remote_root / "logs" / "t.log").write_text("".join(f"line {i}\n" for i in range(100)))
(remote_root / "bin.dat").write_bytes(b"\x00\x01\x02" * 10)

s = socket.socket(); s.bind(("127.0.0.1", 0)); port = s.getsockname()[1]; s.close()
TOKEN = "mcp-test-token-0123456789"
os.environ.update(CS_BIN=CS_BIN, CS_URL=f"http://127.0.0.1:{port}", CS_TOKEN=TOKEN,
                  CS_MCP_LOCAL_ROOT=str(local_root), HOME=str(tmp / "home"), XDG_CONFIG_HOME=str(tmp / "cfg"),
                  APPDATA=str(tmp / "cfg"))
srv = subprocess.Popen([CS_BIN, "serve", "--tunnel", "none", "--platform", "generic", "--root", str(remote_root),
                        "--port", str(port), "--token", TOKEN, "--publish", "none"],
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
for _ in range(100):
    try:
        socket.create_connection(("127.0.0.1", port), 0.2).close(); break
    except OSError:
        time.sleep(0.1)

sys.path.insert(0, str(HERE))
from fastmcp import Client  # noqa: E402
from fastmcp.exceptions import ToolError  # noqa: E402
import server  # noqa: E402


async def main():
    ok = 0
    def check(name, cond, extra=""):
        nonlocal ok
        print(("PASS " if cond else "FAIL ") + name + (f"  {extra}" if not cond else ""))
        if not cond:
            raise SystemExit(1)
        ok += 1
    async with Client(server.mcp) as c:
        async def call(name, **kw):
            r = await c.call_tool(name, kw)
            return r.content[0].text if r.content else ""
        async def fails(name, **kw):
            try:
                await c.call_tool(name, kw)
            except ToolError as e:
                return str(e)
            return None

        names = {t.name for t in await c.list_tools()}
        check("tools registered", {"cs_info", "cs_ls", "cs_read", "cs_write", "cs_delete", "cs_sync", "cs_save"} <= names)
        check("no shell/exec tool", not any("exec" in n or "shell" in n or "run" in n for n in names))
        check("info", "cs " in await call("cs_info"))
        check("ls", "logs/" in await call("cs_ls", path="/"))
        check("write+read", "hello" in (await call("cs_write", path="/notes/a.txt", content="hello\n") and await call("cs_read", path="/notes/a.txt")))
        check("write unicode", "한글" in (await call("cs_write", path="/notes/k.txt", content="한글 메모\n") and await call("cs_read", path="/notes/k.txt")))
        check("read truncates", "[truncated" in await call("cs_read", path="/logs/t.log", max_bytes=20))
        check("read refuses binary", "binary" in (await fails("cs_read", path="/bin.dat") or ""))
        check("tail", (await call("cs_tail", path="/logs/t.log", lines=3)).strip().splitlines()[-1] == "line 99")
        await call("cs_mkdir", path="/d1/d2")
        await call("cs_copy", source="/notes/a.txt", dest="/d1/d2/a.txt")
        check("copy", (remote_root / "d1/d2/a.txt").exists())
        await call("cs_move", source="/d1/d2/a.txt", dest="/d1/b.txt")
        check("move", (remote_root / "d1/b.txt").exists() and not (remote_root / "d1/d2/a.txt").exists())
        # upload / download
        await call("cs_upload", local_path="proj", remote_path="/up/")
        check("upload folder", (remote_root / "up/proj/a.py").exists(), str(sorted(p.relative_to(remote_root).as_posix() for p in remote_root.rglob("*"))))
        await call("cs_download", remote_path="/logs/t.log", local_path="got.log")
        check("download", (local_root / "got.log").read_text().startswith("line 0"))
        # sync
        dry = await call("cs_sync", local_dir="proj", remote_dir="/synced")
        check("sync dry run changes nothing", "dry run" in dry and not (remote_root / "synced").exists())
        await call("cs_sync", local_dir="proj", remote_dir="/synced", dry_run=False)
        check("sync applies", (remote_root / "synced/a.py").exists())
        # save / restore
        await call("cs_save", remote_path="/synced", out_file="synced.tar.gz")
        check("save", (local_root / "synced.tar.gz").exists())
        await call("cs_restore", archive="synced.tar.gz", dest="/restored")
        check("restore", (remote_root / "restored/synced/a.py").exists())
        # delete
        check("delete folder needs -r", await fails("cs_delete", path="/d1") is not None)
        await call("cs_delete", path="/d1", recursive=True)
        check("delete", not (remote_root / "d1").exists())
        for p in ["/", "/drive", "/drive/MyDrive"]:
            check(f"delete refuses {p}", "refusing" in (await fails("cs_delete", path=p, recursive=True) or ""))
        # jobs: server downloads a local http file
        (tmp / "web").mkdir(); (tmp / "web" / "f.bin").write_bytes(os.urandom(300_000))
        web = subprocess.Popen([sys.executable, "-m", "http.server", "0", "--bind", "127.0.0.1", "-d", str(tmp / "web")],
                               stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
        try:
            wport = None
            import re as _re
            line = web.stdout.readline()
            wport = _re.search(r"port (\d+)", line).group(1)
            out = await call("cs_download_url", url=f"http://127.0.0.1:{wport}/f.bin", dest="/dl/")
            check("download_url returns a job", "job" in out.lower())
            jid = int(_re.search(r"job (\d+)", out, _re.I).group(1))
            res = await call("cs_wait_job", job_id=jid, timeout_seconds=30)
            check("job finished", (remote_root / "dl/f.bin").exists() and (remote_root / "dl/f.bin").stat().st_size == 300_000, res)
            check("jobs list", "f.bin" in await call("cs_jobs"))
        finally:
            web.kill()
        check("download_url rejects non-http", await fails("cs_download_url", url="file:///etc/passwd") is not None)
        # safety
        check("local path escape refused", "outside" in (await fails("cs_upload", local_path="/etc/passwd") or ""))
        check("local .. escape refused", "outside" in (await fails("cs_download", remote_path="/notes/a.txt", local_path="../x") or ""))
        check("remote path needs /", await fails("cs_ls", path="relative") is not None)
        check("remote .. refused", await fails("cs_read", path="/a/../../etc/passwd") is not None)
        check("token never in output", TOKEN not in (await call("cs_info")))
    print(f"\n{ok} checks passed")

try:
    asyncio.run(main())
finally:
    srv.kill()
    shutil.rmtree(tmp, ignore_errors=True)
