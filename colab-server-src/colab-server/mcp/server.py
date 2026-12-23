"""Colab Server MCP: lets an AI assistant manage files and jobs on a Colab/Kaggle runtime through `cs`.

It wraps the `cs` command line client, so connection handling (auto reconnect via Gist, token,
resumable transfers) works exactly as it does in a terminal. There is deliberately no tool that runs
commands or notebook cells on the runtime: remote code execution is not what Colab Server is for and
free Colab restricts it.

Environment:
  CS_BIN             path to the cs binary (default: cs from PATH)
  CS_MCP_LOCAL_ROOT  the only local folder tools may read from or write to (default: current directory)
  CS_MCP_TIMEOUT     seconds before a transfer command is stopped (default 900)
  CS_URL / CS_TOKEN  optional, override the saved connection (same as the CLI)
"""
from __future__ import annotations

import os
import posixpath
import re
import subprocess
from pathlib import Path

from fastmcp import FastMCP
from fastmcp.exceptions import ToolError

mcp = FastMCP(
    "colab-server",
    instructions=(
        "Manage files and background jobs on a Google Colab / Kaggle runtime running Colab Server (cs). "
        "Remote paths start with '/', where '/' is the server root (Colab: /content, Kaggle: /kaggle/working) "
        "and Google Drive appears as /drive/MyDrive. Local paths must be inside the configured local root. "
        "Call cs_info first to check the connection. Use dry_run on cs_sync before syncing for real."
    ),
)

CS_BIN = os.environ.get("CS_BIN", "cs")
TIMEOUT = int(os.environ.get("CS_MCP_TIMEOUT", "900"))
PROTECTED = {"/", "/drive", "/drive/MyDrive"}
READ_ONLY = {"readOnlyHint": True, "openWorldHint": False}
WRITES = {"readOnlyHint": False, "destructiveHint": False, "openWorldHint": False}
DESTRUCTIVE = {"readOnlyHint": False, "destructiveHint": True, "openWorldHint": False}


def _local_root() -> Path:
    return Path(os.environ.get("CS_MCP_LOCAL_ROOT") or os.getcwd()).resolve()


def _local(path: str) -> Path:
    """Resolve a local path and refuse anything outside the configured local root."""
    root = _local_root()
    p = Path(path).expanduser()
    p = (root / p) if not p.is_absolute() else p
    p = p.resolve()
    if p != root and root not in p.parents:
        raise ToolError(f"local path {path!r} is outside the allowed local folder ({root}); set CS_MCP_LOCAL_ROOT to change it")
    return p


def _remote(path: str) -> str:
    if not path.startswith("/"):
        raise ToolError(f"remote path must start with '/': {path!r}")
    norm = posixpath.normpath(path)
    if norm.startswith("//"):
        norm = "/" + norm.lstrip("/")
    if ".." in path.split("/"):
        raise ToolError("'..' is not allowed in remote paths")
    # A trailing '/' means "this folder" to cs put/dl/cp/mv, so it must survive normalisation.
    return norm + "/" if path.endswith("/") and norm != "/" else norm


def _redact(s: str) -> str:
    for k in ("CS_TOKEN", "CS_GITHUB_TOKEN"):
        v = os.environ.get(k)
        if v:
            s = s.replace(v, "***")
    return re.sub(r"(--token[ =])\S+", r"\1***", re.sub(r"(ghp_|github_pat_)\w+", "***", s))


def _run(args: list[str], stdin: str | None = None, timeout: int | None = None, check: bool = True) -> str:
    try:
        r = subprocess.run([CS_BIN, *args], input=stdin, capture_output=True, text=True, errors="replace",
                           timeout=timeout or TIMEOUT)
    except FileNotFoundError:
        raise ToolError(f"cs binary not found ({CS_BIN!r}); install it or set CS_BIN")
    except subprocess.TimeoutExpired:
        raise ToolError(f"cs {args[0]} did not finish within {timeout or TIMEOUT}s; transfers resume, so run it again to continue")
    out = _redact((r.stdout or "") + (r.stderr or "")).strip()
    if check and r.returncode != 0:
        raise ToolError(out or f"cs {args[0]} failed with exit code {r.returncode}")
    return out


def _flag(cond: bool, flag: str) -> list[str]:
    return [flag] if cond else []


# ------------------------------------------------------------------ status and listing
@mcp.tool(annotations=READ_ONLY)
def cs_info() -> str:
    """Show server version, platform, root folder, free disk space and Google Drive status. Use it to check the connection."""
    return _run(["info"], timeout=60)


@mcp.tool(annotations=READ_ONLY)
def cs_ls(path: str = "/", long: bool = True) -> str:
    """List a remote folder. With long=True, shows size and modified time."""
    return _run(["ls", *_flag(long, "-l"), _remote(path)], timeout=120)


@mcp.tool(annotations=READ_ONLY)
def cs_read(path: str, max_bytes: int = 100_000) -> str:
    """Read a remote text file (first max_bytes bytes). Binary files are reported instead of printed."""
    max_bytes = max(1, min(max_bytes, 2_000_000))
    p = subprocess.Popen([CS_BIN, "cat", _remote(path)], stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    try:
        data = p.stdout.read(max_bytes + 1)
        truncated = len(data) > max_bytes
        if truncated:
            p.kill()
        else:
            p.wait(timeout=TIMEOUT)
    except subprocess.TimeoutExpired:
        p.kill()
        raise ToolError("reading timed out")
    err = p.stderr.read().decode(errors="replace") if p.poll() is not None else ""
    if p.returncode not in (0, None) and not truncated:
        raise ToolError(_redact(err.strip()) or "cs cat failed")
    data = data[:max_bytes]
    if b"\x00" in data:
        raise ToolError(f"{path} looks like a binary file; use cs_download instead")
    text = data.decode("utf-8", errors="replace")
    return text + (f"\n\n[truncated at {max_bytes} bytes]" if truncated else "")


@mcp.tool(annotations=READ_ONLY)
def cs_tail(path: str, lines: int = 50) -> str:
    """Show the last lines of a remote file, for example a training log. Does not follow; call again for newer lines."""
    return _run(["tail", "-n", str(max(1, min(lines, 2000))), _remote(path)], timeout=120)


# ------------------------------------------------------------------ changing files on the server
@mcp.tool(annotations={**WRITES, "idempotentHint": True})
def cs_write(path: str, content: str) -> str:
    """Create or overwrite a remote text file with the given content (UTF-8). Overwriting is silent, so read first if unsure."""
    return _run(["write", _remote(path)], stdin=content, timeout=120) or f"wrote {len(content.encode())} bytes to {path}"


@mcp.tool(annotations={**WRITES, "idempotentHint": True})
def cs_mkdir(path: str) -> str:
    """Create a remote folder, including missing parents."""
    return _run(["mkdir", _remote(path)], timeout=60) or f"created {path}"


@mcp.tool(annotations=WRITES)
def cs_copy(source: str, dest: str, overwrite: bool = False) -> str:
    """Copy a file or folder on the server. Large copies run as a background job; check cs_jobs."""
    return _run(["cp", *_flag(overwrite, "-f"), _remote(source), _remote(dest)], timeout=300)


@mcp.tool(annotations=WRITES)
def cs_move(source: str, dest: str, overwrite: bool = False) -> str:
    """Move or rename on the server. Moves to Google Drive are copy+delete and run as a job."""
    return _run(["mv", *_flag(overwrite, "-f"), _remote(source), _remote(dest)], timeout=300)


@mcp.tool(annotations=DESTRUCTIVE)
def cs_delete(path: str, recursive: bool = False) -> str:
    """Permanently delete a remote file or folder (no trash). Folders need recursive=True. The server root and Drive roots are refused."""
    p = _remote(path)
    if p in PROTECTED:
        raise ToolError(f"refusing to delete {p}")
    return _run(["rm", *_flag(recursive, "-r"), p], timeout=300) or f"deleted {p}"


# ------------------------------------------------------------------ transfers
@mcp.tool(annotations=WRITES)
def cs_upload(local_path: str, remote_path: str = "/", overwrite: bool = False) -> str:
    """Upload a local file or folder (inside the allowed local root). Interrupted uploads resume when repeated."""
    return _run(["put", *_flag(overwrite, "-f"), str(_local(local_path)), _remote(remote_path)])


@mcp.tool(annotations=WRITES)
def cs_download(remote_path: str, local_path: str | None = None, overwrite: bool = False, archive: bool = False) -> str:
    """Download a remote file or folder into the allowed local root. Folders are unpacked unless archive=True keeps the tar.gz."""
    args = ["get", *_flag(overwrite, "-f"), *_flag(archive, "--archive"), _remote(remote_path)]
    if local_path:
        args.append(str(_local(local_path)))
    else:
        args.append(str(_local_root()))
    return _run(args)


@mcp.tool(annotations={**WRITES, "openWorldHint": True})
def cs_download_url(url: str, dest: str = "/", sha256: str | None = None, extract: bool = False,
                    connections: int = 8, headers: list[str] | None = None, overwrite: bool = False) -> str:
    """Make the *server* download a URL (multi-connection, resumable). Returns immediately with a job id; follow it with cs_jobs or cs_wait_job.

    A trailing '/' on dest means "use the server's file name". headers are like 'Authorization: Bearer hf_xxx'.
    extract unpacks .zip/.tar/.tar.gz. Only http(s) URLs are accepted.
    """
    if not re.match(r"^https?://", url, re.I):
        raise ToolError("only http(s) URLs are allowed")
    args = ["dl", "--detach", "-c", str(max(1, min(connections, 16)))]
    if sha256:
        args += ["--sha256", sha256]
    args += _flag(extract, "-x") + _flag(overwrite, "-f")
    for h in headers or []:
        args += ["-H", h]
    args += [url, _remote(dest)]
    return _run(args, timeout=120)


# ------------------------------------------------------------------ jobs
@mcp.tool(annotations=READ_ONLY)
def cs_jobs(job_id: int | None = None) -> str:
    """List background jobs (downloads, large copies), or show one job's progress."""
    return _run(["jobs", *([str(job_id)] if job_id is not None else [])], timeout=60)


@mcp.tool(annotations=READ_ONLY)
def cs_wait_job(job_id: int, timeout_seconds: int = 60) -> str:
    """Wait up to timeout_seconds for a job to finish and report its state. If it is still running, say so and show progress."""
    timeout_seconds = max(1, min(timeout_seconds, 600))
    try:
        subprocess.run([CS_BIN, "wait", str(job_id)], capture_output=True, timeout=timeout_seconds)
    except subprocess.TimeoutExpired:
        return "still running:\n" + _run(["jobs", str(job_id)], timeout=60, check=False)
    return _run(["jobs", str(job_id)], timeout=60)


@mcp.tool(annotations=DESTRUCTIVE)
def cs_cancel_job(job_id: int) -> str:
    """Cancel a running job."""
    return _run(["cancel", str(job_id)], timeout=60)


# ------------------------------------------------------------------ sync, save, restore
@mcp.tool(annotations=WRITES)
def cs_sync(local_dir: str, remote_dir: str, pull: bool = False, delete: bool = False,
            dry_run: bool = True, exclude: list[str] | None = None) -> str:
    """Mirror a folder: local -> server by default, server -> local with pull=True. Only changed files move (size + mtime).

    dry_run defaults to True and only lists what would change; set dry_run=False to apply.
    delete=True also removes files that exist only on the destination, so preview it first.
    """
    args = ["sync", *_flag(pull, "--pull"), *_flag(delete, "--delete"), *_flag(dry_run, "-n")]
    for g in exclude or []:
        args += ["--exclude", g]
    args += [str(_local(local_dir)), _remote(remote_dir)]
    return _run(args)


@mcp.tool(annotations=WRITES)
def cs_save(remote_path: str, out_file: str | None = None, format: str = "tar.gz", overwrite: bool = False) -> str:
    """Save a remote folder or file as one local archive (tar.gz or zip) so work can continue on a new runtime."""
    if format not in ("tar.gz", "zip"):
        raise ToolError("format must be 'tar.gz' or 'zip'")
    args = ["save", "--format", format, *_flag(overwrite, "-f")]
    args += ["-o", str(_local(out_file) if out_file else _local_root())]
    return _run(args + [_remote(remote_path)])


@mcp.tool(annotations=WRITES)
def cs_restore(archive: str, dest: str = "/", keep_archive: bool = False) -> str:
    """Upload an archive made by cs_save and unpack it on the server."""
    return _run(["restore", *_flag(keep_archive, "--keep"), str(_local(archive)), _remote(dest)])


def main() -> None:
    mcp.run(show_banner=False)


if __name__ == "__main__":
    main()
