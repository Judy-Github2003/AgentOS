"""Read a pinned synthetic event through MCP and a short-lived isolated Radicale copy."""
import asyncio
import hashlib
import json
import os
from pathlib import Path
import re
import secrets
import socket
import subprocess
import sys
import tempfile
from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client
from mcp.server.fastmcp import FastMCP
from calendar_mcp import calendar_read
from verify import check, start, stop


def sha(blob):
    return hashlib.sha256(blob).hexdigest()


async def inspect(root, uid, digest):
    check(re.fullmatch("visit-[0-9a-f]{10}", uid), "only local synthetic visit IDs")
    check(re.fullmatch("[0-9a-f]{64}", digest), "expected SHA-256")
    base = Path.cwd().resolve()
    relative = Path("storage/collection-root/aos054/visits")
    candidates = list(base.glob("radicale054-*/" + str(relative) + "/" + uid + ".ics"))
    check(len(candidates) == 1, "missing or ambiguous source")
    source = candidates[0]
    props = source.parent / ".Radicale.props"
    for entry in (source, props):
        check(entry.resolve(strict=True) == entry and entry.stat().st_size < 8192,
              "unsupported ledger")
    raw = source.read_bytes()
    check(sha(raw) == digest, "saved file changed; refusing replay")
    # Only the ICS and collection metadata enter the disposable data tree.
    folder = root / relative
    folder.mkdir(parents=True)
    (folder / source.name).write_bytes(raw)
    (folder / props.name).write_bytes(props.read_bytes())
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        port = s.getsockname()[1]
    secret = secrets.token_urlsafe(32)
    creds = root / "users"
    subprocess.run(["htpasswd", "-i", "-c", "-5", str(creds), "aos054"],
                   input=(secret + "\n").encode(), check=True, capture_output=True)
    config = root / "config"
    config.write_text(f"""[server]
hosts = 127.0.0.1:{port}
[auth]
type = htpasswd
htpasswd_filename = {creds}
htpasswd_encryption = autodetect
[storage]
filesystem_folder = {root}/storage
[rights]
type = owner_only
""")
    with (root / "service.log").open("w") as log:
        child = start(base / "venv/bin/radicale", config, port, log)
        try:
            args = StdioServerParameters(command=sys.executable,
                     args=[str(Path(__file__).resolve()), "--reader"],
                     env={"AOS_DAV_PORT": str(port), "AOS_DAV_SECRET": secret})
            async with stdio_client(args) as (r, w), ClientSession(r, w) as session:
                await session.initialize()
                names = [tool.name for tool in (await session.list_tools()).tools]
                check(names == ["calendar_read"], "unexpected tool exposed")
                result = await session.call_tool("calendar_read", {"key": uid})
                state = result.structuredContent
                check(not result.isError and state["status"] == "ACK" and state["key"] == uid,
                      "MCP read failed")
        finally:
            stop(child)
    check(sha(source.read_bytes()) == digest == sha((folder / source.name).read_bytes()),
          "source or copy changed")
    return dict(mode="read-only MCP on a disposable copy", tools=names,
                code=state["code"], key=uid, title=state["title"], day=state["day"],
                sha256=digest, originalUnchanged=True, stopped=child.poll() is not None)


if __name__ == "__main__":
    os.umask(0o077)
    if sys.argv[1:] == ["--reader"]:
        reader = FastMCP("agentos-calendar-read-only")
        reader.add_tool(calendar_read, structured_output=True)
        reader.run(transport="stdio")
    else:
        check(len(sys.argv) == 3 and os.getuid() != 0, "supply visit UID and file hash, non-root")
        with tempfile.TemporaryDirectory(prefix="readback054-", dir=Path.cwd()) as temp:
            answer = asyncio.run(inspect(Path(temp), sys.argv[1], sys.argv[2]))
        print(json.dumps(answer))
