"""Serve AgentOS P0 tools over the official MCP SDK stdio transport."""

import argparse
import asyncio
import base64
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timezone
import hashlib
import json
import logging
import os
from pathlib import Path
import platform
import re
import shutil
import struct
import subprocess
import sys
from threading import Event

from jsonschema import Draft202012Validator, ValidationError
from mcp import types
from mcp.server import Server
from mcp.server.stdio import stdio_server


REPOSITORY = Path(__file__).resolve().parents[1]
LOGGER = logging.getLogger("agentos.mcp")
IDENTIFIER = {"type": "string", "minLength": 1, "maxLength": 256}
COORDINATE = {"type": "integer", "minimum": 0}
EVENT_TYPES = ["text.changed", "state.changed", "element.added", "element.removed"]
CURSOR = {"type": "integer", "minimum": 0, "maximum": (2**53) - 1}


def object_schema(properties, required=()):
    return {
        "type": "object",
        "properties": properties,
        "required": list(required),
        "additionalProperties": False,
    }


def bounded_integer(minimum, maximum, default=None):
    schema = {"type": "integer", "minimum": minimum, "maximum": maximum}
    if default is not None:
        schema["default"] = default
    return schema


POINT = object_schema({"x": COORDINATE, "y": COORDINATE}, ("x", "y"))
FILTER = object_schema({
    "type": {"type": "string", "enum": EVENT_TYPES},
    "app_id": IDENTIFIER,
    "window_id": IDENTIFIER,
    "element_id": IDENTIFIER,
})
EVENT_QUERY = {"stream_id": IDENTIFIER, "after_seq": CURSOR, "filter": FILTER}
EVENT_REQUIRED = ("stream_id", "after_seq")
OUTPUT = {
    "oneOf": [
        object_schema({"instance_id": IDENTIFIER, "data": {"type": "object"}}, ("instance_id", "data")),
        object_schema(
            {
                "instance_id": IDENTIFIER,
                "error": object_schema(
                    {
                        "code": IDENTIFIER,
                        "message": {"type": "string"},
                        "details": {"type": "object"},
                    },
                    ("code", "message"),
                ),
            },
            ("instance_id", "error"),
        ),
    ],
    "type": "object",
}
TOOLS = {}
VALIDATORS = {}


def register_tool(name, description, properties=None, required=(), *, schema=None, mutates=False):
    if schema is None:
        schema = object_schema(
            {"instance_id": IDENTIFIER, **(properties or {})},
            ("instance_id", *required),
        )
    Draft202012Validator.check_schema(schema)
    TOOLS[name] = types.Tool(
        name=name,
        description=description,
        inputSchema=schema,
        outputSchema=OUTPUT,
        annotations=types.ToolAnnotations(readOnlyHint=not mutates),
    )
    VALIDATORS[name] = Draft202012Validator(schema)


register_tool("system.info", "Read the runtime and display of the bound test instance.")
register_tool("desktop.screenshot", "Capture the isolated Xvfb display as a PNG.")
register_tool(
    "window.list", "List windows of the GTK test application.",
    {"include_hidden": {"type": "boolean", "default": False}},
)
register_tool(
    "element.tree", "Read an AT-SPI tree for a test window.",
    {
        "window_id": IDENTIFIER,
        "root_element_id": IDENTIFIER,
        "max_depth": bounded_integer(1, 32, 16),
        "max_nodes": bounded_integer(1, 2048, 512),
    },
    ("window_id",),
)
register_tool(
    "element.inspect", "Inspect a test element by ID or hit-test virtual screen coordinates.",
    schema={
        **object_schema(
            {
                "instance_id": IDENTIFIER,
                "element_id": IDENTIFIER,
                "window_id": IDENTIFIER,
                "point": POINT,
            },
            ("instance_id",),
        ),
        "oneOf": [
            {"required": ["element_id"], "not": {"anyOf": [
                {"required": ["window_id"]}, {"required": ["point"]}
            ]}},
            {"required": ["window_id", "point"], "not": {"required": ["element_id"]}},
        ],
    },
)
register_tool(
    "element.position", "Read the AT-SPI rectangle of a visible test element.",
    {"element_id": IDENTIFIER}, ("element_id",),
)
register_tool(
    "element.invoke", "Invoke a semantic action advertised by a test element.",
    {"element_id": IDENTIFIER, "action_id": IDENTIFIER}, ("element_id", "action_id"), mutates=True,
)
register_tool(
    "element.set_value", "Replace and read back the text of an accessible test element.",
    {"element_id": IDENTIFIER, "value": {"type": "string", "maxLength": 4096}},
    ("element_id", "value"), mutates=True,
)
register_tool(
    "input.click", "Send a left click to a test application on the isolated Xvfb display.",
    {
        "window_id": IDENTIFIER, "x": COORDINATE, "y": COORDINATE,
        "button": {"type": "string", "enum": ["left"], "default": "left"},
        "click_count": bounded_integer(1, 2, 1),
    },
    ("window_id", "x", "y"), mutates=True,
)
register_tool(
    "input.type", "Send printable ASCII to a focused editable test control on Xvfb.",
    {
        "window_id": IDENTIFIER,
        "text": {"type": "string", "minLength": 1, "maxLength": 1024, "not": {"pattern": "[^ -~]"}},
        "expected_element_id": IDENTIFIER,
    },
    ("window_id", "text"), mutates=True,
)
register_tool(
    "event.read", "Read retained AT-SPI events after a given cursor.",
    {**EVENT_QUERY, "limit": bounded_integer(1, 500, 100)}, EVENT_REQUIRED,
)
register_tool(
    "event.wait", "Wait for one matching AT-SPI event with a bounded timeout.",
    {**EVENT_QUERY, "timeout_ms": bounded_integer(0, 30_000)}, (*EVENT_REQUIRED, "timeout_ms"),
)


def load_manifest(path):
    state = json.loads(path.read_text(encoding="utf-8"))
    needed = {
        "instance_id", "display", "xauthority", "dbus_session_bus_address",
        "atspi_bus_address", "event_db",
    }
    if not isinstance(state, dict) or any(
        not isinstance(state.get(key), str) or not state[key] for key in needed
    ):
        raise ValueError("Desktop manifest is missing required nonempty string fields.")
    if not re.fullmatch(r":[0-9]+(?:\.0)?", state["display"]):
        raise ValueError("Desktop manifest must identify a local Xvfb display.")
    for key in ("width", "height"):
        if type(state.get(key)) is not int or not 1 <= state[key] <= 4096:
            raise ValueError(f"Invalid desktop dimension: {key}.")
    for key in ("xauthority", "event_db"):
        target = Path(state[key])
        if not target.is_absolute() or not target.is_file():
            raise ValueError(f"Desktop manifest has no existing absolute {key} file.")
    return state


def bind_environment(state):
    for name in ("WAYLAND_DISPLAY", "WAYLAND_SOCKET", "SESSION_MANAGER", "NO_AT_BRIDGE"):
        os.environ.pop(name, None)
    os.environ.update({
        "DISPLAY": state["display"],
        "XAUTHORITY": state["xauthority"],
        "DBUS_SESSION_BUS_ADDRESS": state["dbus_session_bus_address"],
        "AT_SPI_BUS_ADDRESS": state["atspi_bus_address"],
        "GDK_BACKEND": "x11",
    })


def tool_result(instance_id, payload, *, error=False, image=None):
    document = {"instance_id": instance_id, "error" if error else "data": payload}
    content = [types.TextContent(type="text", text=json.dumps(document, ensure_ascii=False))]
    if image is not None:
        content.append(types.ImageContent(
            type="image", mimeType="image/png", data=base64.b64encode(image).decode("ascii"),
        ))
    return types.CallToolResult(content=content, structuredContent=document, isError=error)


def screenshot(state):
    captured_at = datetime.now(timezone.utc).isoformat()
    convert = shutil.which("magick") or shutil.which("convert")
    if convert is None:
        raise FileNotFoundError("ImageMagick is unavailable.")
    raw = subprocess.run(
        ["xwd", "-silent", "-root"], capture_output=True, check=True, timeout=5,
    ).stdout
    png = subprocess.run(
        [convert, "xwd:-", "-strip", "png:-"],
        input=raw, capture_output=True, check=True, timeout=5,
    ).stdout
    if not png.startswith(b"\x89PNG\r\n\x1a\n") or len(png) < 24:
        raise ValueError("Renderer returned no complete PNG header.")
    width, height = struct.unpack(">II", png[16:24])
    if (width, height) != (state["width"], state["height"]):
        raise ValueError("PNG geometry does not match the bound display.")
    return {
        "mime_type": "image/png",
        "width": width,
        "height": height,
        "sha256": hashlib.sha256(png).hexdigest(),
        "captured_at": captured_at,
    }, png


def system_info(state, event_store):
    release = platform.freedesktop_os_release()
    return {
        "contract_version": "agentos.p0.v1",
        "os_id": release.get("ID", "unknown"),
        "os_version": release.get("VERSION_ID", "unknown"),
        "arch": platform.machine(),
        "kernel_release": platform.release(),
        "backend": "Xvfb+AT-SPI2",
        "stream_id": event_store.stream_id,
        "display_width": state["width"],
        "display_height": state["height"],
        "capabilities": list(TOOLS),
        "limits": {"max_depth": 32, "max_nodes": 2048, "max_wait_ms": 30_000},
    }


async def wait_event(event_store, arguments):
    cancelled = Event()
    try:
        return await asyncio.to_thread(event_store.wait, arguments, cancelled)
    finally:
        cancelled.set()


async def serve(state):
    # The SDK is the installed "mcp" package. The repository's mcp directory has no __init__.py.
    sys.path.insert(0, str(REPOSITORY))
    from adapters.atspi_backend import AtspiBackend, ToolError
    from observer.atspi_events import EventStore

    instance_id = state["instance_id"]
    server = Server("agentos-p0", version="0.1.0")
    events = EventStore(state)

    with ThreadPoolExecutor(max_workers=1, thread_name_prefix="agentos-atspi") as worker:
        loop = asyncio.get_running_loop()
        backend = None

        def backend_call(name, arguments):
            nonlocal backend
            if backend is None:
                backend = AtspiBackend(state)
            return backend.call(name, arguments)

        @server.list_tools()
        async def list_tools():
            return list(TOOLS.values())

        @server.call_tool(validate_input=False)
        async def call_tool(name, arguments):
            image = None
            try:
                if name not in TOOLS:
                    raise ToolError("UNKNOWN_TOOL", "The requested tool is not registered.")
                VALIDATORS[name].validate(arguments)
                if arguments["instance_id"] != instance_id:
                    raise ToolError("OUT_OF_SCOPE", "The request identifies another desktop instance.")
                args = {key: value for key, value in arguments.items() if key != "instance_id"}
                if name == "system.info":
                    data = await asyncio.to_thread(system_info, state, events)
                elif name == "desktop.screenshot":
                    try:
                        data, image = await asyncio.to_thread(screenshot, state)
                    except (OSError, ValueError, subprocess.SubprocessError) as error:
                        LOGGER.warning("Virtual screenshot failed: %s", type(error).__name__)
                        raise ToolError("CAPTURE_FAILED", "The isolated display could not be captured.") from error
                elif name == "event.read":
                    data = await asyncio.to_thread(events.read, args)
                elif name == "event.wait":
                    data = await wait_event(events, args)
                else:
                    data = await loop.run_in_executor(worker, backend_call, name, args)
                if not isinstance(data, dict):
                    raise TypeError("Tool backend returned a non-object.")
                return tool_result(instance_id, data, image=image)
            except ValidationError as error:
                field = ".".join(map(str, error.absolute_path)) or "arguments"
                return tool_result(instance_id, {
                    "code": "INVALID_ARGUMENT",
                    "message": "Tool arguments do not match the input schema.",
                    "details": {"field": field, "rule": error.validator},
                }, error=True)
            except ToolError as error:
                result = {"code": error.code, "message": error.message}
                if error.details is not None:
                    result["details"] = error.details
                return tool_result(instance_id, result, error=True)
            except Exception:
                LOGGER.exception("AgentOS tool failed: %s", name)
                return tool_result(instance_id, {
                    "code": "BACKEND_UNAVAILABLE",
                    "message": "The local tool backend could not complete the request.",
                }, error=True)

        async with stdio_server() as (reader, writer):
            await server.run(reader, writer, server.create_initialization_options())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--state", required=True, type=Path, help="An existing desktop session.json")
    args = parser.parse_args()
    logging.basicConfig(stream=sys.stderr, level=logging.WARNING)
    try:
        state = load_manifest(args.state.resolve())
    except (OSError, ValueError) as error:
        parser.error(str(error))
    bind_environment(state)
    asyncio.run(serve(state))


if __name__ == "__main__":
    main()
