"""AgentOS single-turn Fedora desktop MCP server and interactive review client."""
import argparse
import asyncio
import json
import os
from pathlib import Path
import re
import sys
import textwrap

from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client
from mcp.server.fastmcp import FastMCP, Image
from portal import Portal
from receipt import inspect_turn

mcp = FastMCP("AgentOS Fedora live")
portal = opts = None
draft_started = draft = attempted = False
tried = set()
keyboard = None


def check():
    return inspect_turn(Path(opts.log), opts.thread, opts.cwd, opts.marker)


def idle():
    if attempted or check()["state"] != "READY":
        raise ValueError("Not idle, already sent, or ambiguous. Do not send.")


@mcp.tool()
def readback() -> dict:
    """Secondary read-only check of the selected thread and correlation marker."""
    return check()


@mcp.tool()
def connect() -> dict:
    """Request one nonpersistent GNOME desktop session from the local user."""
    global portal
    if portal or check()["state"] not in ("BUSY", "READY"):
        raise ValueError("Not eligible for a new share")
    portal = Portal()
    try:
        return portal.start()
    except Exception:
        portal.close()
        portal = None
        raise


@mcp.tool()
def observe() -> list:
    """Return one on-demand frame and its one-action review reference."""
    ref, jpeg = portal.observe()
    return [ref, Image(data=jpeg, format="jpeg")]


@mcp.tool()
def point(ref: str, x: int, y: int) -> str:
    """Select the reviewed conversation or focus its empty composer."""
    idle()
    if draft_started or attempted:
        raise ValueError("Navigation closed after drafting")
    portal.click(ref, x, y)
    return "Inspect again before typing"


@mcp.tool()
def prefix(ref: str, title: str, empty: bool, mode: str = "evdev") -> str:
    """Type just the marker into the visually checked empty composer. No Enter."""
    global keyboard
    idle()
    if (not empty or title != opts.title or draft_started or mode in tried
            or mode not in ("evdev", "keysym")):
        raise ValueError("Re-check the target and do not repeat input")
    tried.add(mode)
    keyboard = None
    portal.type_line(ref, opts.marker, mode)
    keyboard = mode
    return "Observe the editor. Continue only when it contains exactly the marker."


@mcp.tool()
def compose(ref: str, title: str, observed: str) -> str:
    """After verifying the exact marker and no other text, append the rest of the line."""
    global draft_started, draft
    idle()
    if draft_started or title != opts.title or not keyboard or observed != opts.marker:
        raise ValueError("Incorrect title or draft already attempted")
    draft_started = True
    portal.type_line(ref, opts.message[len(opts.marker):], keyboard)
    draft = True
    return "Review draft in the client. No submission yet."


@mcp.tool()
def submit(ref: str, title: str, observed: str) -> str:
    """Submit once only after independent visual review of the exact visible draft."""
    global attempted
    idle()
    if not draft or title != opts.title or observed != opts.message:
        raise ValueError("Draft or target differs")
    # Record before handing the keystroke to GNOME. Never resubmit on failure.
    with Path("sent-" + opts.marker).open("x") as f:
        f.write(opts.thread + "\n")
        f.flush()
        os.fsync(f.fileno())
    attempted = True
    portal.enter(ref, keyboard)
    return "UNKNOWN until a new matching user turn is observed"


@mcp.tool()
def disconnect() -> str:
    """Release PipeWire and the GNOME grant."""
    global portal
    if portal:
        portal.close()
        portal = None
    return "CLOSED"


async def cli():
    server = StdioServerParameters(command=sys.executable,
        args=["-B", __file__, *sys.argv[2:]],
        env={k:os.environ[k] for k in ("XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS",
             "WAYLAND_DISPLAY", "PYTHONPATH", "HOME", "PATH", "LANG") if k in os.environ})
    async with stdio_client(server) as (read, write), ClientSession(read, write) as client:
        await client.initialize()
        print("MCP", [t.name for t in (await client.list_tools()).tools], flush=True)
        while True:
            line = await asyncio.to_thread(sys.stdin.readline)
            try:
                if not line or line.strip() == "quit":
                    await client.call_tool("disconnect", {})
                    return
                name, params = json.loads(line)
                result = await client.call_tool(name, params)
                print("ERROR" if result.isError else "RESULT")
                for item in result.content:
                    if item.type == "image":
                        print("BEGINJPEG")
                        print("\n".join(textwrap.wrap(item.data, 64)))
                        print("ENDJPEG")
                    elif item.type == "text":
                        print(item.text)
            except (TypeError, KeyError, ValueError) as err:
                print(type(err).__name__)
            print("ENDCALL", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--client", action="store_true")
    for name in ("thread", "log", "cwd", "title", "marker", "message"):
        parser.add_argument("--"+name, required=True)
    opts = parser.parse_args()
    if (not re.fullmatch("[a-z0-9]{8,32}", opts.marker)
            or not opts.message.startswith(opts.marker+" ")
            or not re.fullmatch("[a-z0-9. ]{10,240}", opts.message)):
        parser.error("Use marker, space, then lowercase US letters, digits, spaces and periods")
    if opts.client:
        asyncio.run(cli())
    else:
        try:
            mcp.run(transport="stdio")
        finally:
            if portal:
                portal.close()
