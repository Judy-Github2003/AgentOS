"""Drive AgentOS P0 through the real MCP Python SDK and record acceptance evidence."""

import argparse
import asyncio
import base64
from collections import Counter
from contextlib import AsyncExitStack, asynccontextmanager
from datetime import timedelta
import hashlib
import importlib.metadata
import json
from pathlib import Path
import struct
import sys
import time

from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client


REPOSITORY = Path(__file__).resolve().parents[1]
TOOLS = {
    "system.info", "desktop.screenshot", "window.list", "element.tree", "element.inspect",
    "element.position", "element.invoke", "element.set_value", "input.click", "input.type",
    "event.read", "event.wait",
}
APP_TITLE = "AgentOS P0 Test App"
TEXT = "Demo Text"
CHECKBOX = "Demo Checkbox"
DROPDOWN = "Demo Dropdown"
STATUS = "Demo Status"
DYNAMIC = "Dynamic Demo Button"


def require(condition, message):
    if not condition:
        raise AssertionError(message)


def all_nodes(root):
    yield root
    for child in root.get("children", []):
        yield from all_nodes(child)


def named(root, name):
    matches = [node for node in all_nodes(root) if node.get("name") == name]
    require(len(matches) == 1, f"Expected one accessible {name!r}; saw {len(matches)}.")
    return matches[0]


def midpoint(rectangle):
    return rectangle["x"] + rectangle["width"] // 2, rectangle["y"] + rectangle["height"] // 2


async def eventually(operation, predicate, expectation, timeout=4):
    end = time.monotonic() + timeout
    start = time.monotonic()
    while True:
        value = await operation()
        if predicate(value):
            return value
        if time.monotonic() >= end:
            raise AssertionError(f"Did not observe {expectation} after {time.monotonic() - start:.2f}s.")
        await asyncio.sleep(0.05)


class Probe:
    def __init__(self, session, manifest, report, label):
        self.session = session
        self.instance_id = manifest["instance_id"]
        self.report = report
        self.label = label

    async def call(self, tool, *, error_code=None, **arguments):
        arguments = {"instance_id": self.instance_id, **arguments}
        start = time.perf_counter_ns()
        reply = await self.session.call_tool(tool, arguments=arguments)
        elapsed_us = (time.perf_counter_ns() - start) // 1_000
        document = reply.structuredContent
        self.report["calls"].append({
            "instance": self.label,
            "tool": tool,
            "arguments": arguments,
            "elapsed_us": elapsed_us,
            "is_error": reply.isError,
            "result": document,
        })
        require(isinstance(document, dict), f"{tool} did not return structured content.")
        require(document.get("instance_id") == self.instance_id, f"{tool} returned the wrong instance.")
        if error_code is not None:
            actual = document.get("error", {}).get("code")
            require(reply.isError and actual == error_code, f"{tool} expected {error_code}; got {actual}.")
            return document["error"], reply
        require(not reply.isError, f"{tool} returned {document.get('error')!r}.")
        return document["data"], reply

    async def data(self, tool, **arguments):
        data, _ = await self.call(tool, **arguments)
        return data

    async def windows(self):
        return (await self.data("window.list"))["windows"]

    async def main_window(self):
        windows = await eventually(
            self.windows, lambda value: any(item.get("title") == APP_TITLE for item in value),
            "the GTK fixture window",
        )
        matches = [window for window in windows if window.get("title") == APP_TITLE]
        require(len(matches) == 1, f"Expected one {APP_TITLE!r} window.")
        return matches[0]["window_id"]

    async def tree(self, window_id):
        tree = await self.data("element.tree", window_id=window_id)
        require(not tree["truncated"], "The initial fixture tree should fit within schema defaults.")
        return tree["root"]

    async def inspect(self, element_id):
        return (await self.data("element.inspect", element_id=element_id))["element"]

    async def invoke(self, node):
        element_id = node["element_id"]
        details = await self.inspect(element_id)
        actions = details["actions"]
        require(actions, f"The fixture has no advertised action for {node.get('name')!r}.")
        action = next(
            (item for item in actions if str(item.get("name", "")).lower() in {"click", "press", "toggle"}),
            actions[0],
        )
        outcome = await self.data("element.invoke", element_id=element_id, action_id=action["action_id"])
        require(outcome["accepted"], f"The semantic action for {node.get('name')!r} was declined.")


@asynccontextmanager
async def open_probe(state_path, report, label):
    manifest = json.loads(state_path.read_text(encoding="utf-8"))
    parameters = StdioServerParameters(
        command=sys.executable,
        args=[str(REPOSITORY / "mcp" / "agentos_server.py"), "--state", str(state_path.resolve())],
        cwd=REPOSITORY,
    )
    async with stdio_client(parameters) as (reader, writer):
        async with ClientSession(reader, writer, read_timeout_seconds=timedelta(seconds=12)) as session:
            initialize = await session.initialize()
            discovered = await session.list_tools()
            tools = [tool.name for tool in discovered.tools]
            require(len(tools) == len(TOOLS) and set(tools) == TOOLS, f"Unexpected discovered tools: {tools!r}")
            require(all(tool.inputSchema and tool.outputSchema for tool in discovered.tools), "Each tool needs schemas.")
            report["mcp"][label] = {
                "protocol_version": initialize.protocolVersion,
                "tool_names": tools,
                "server": initialize.serverInfo.name,
            }
            yield Probe(session, manifest, report, label)


async def read_event(probe, stream_id, cursor, event_type, element_id, *, state_name=None):
    deadline = time.monotonic() + 4
    while time.monotonic() < deadline:
        result = await probe.data(
            "event.wait", stream_id=stream_id, after_seq=cursor, timeout_ms=800,
            filter={"type": event_type, "element_id": element_id},
        )
        event = result["event"]
        cursor = result["next_after_seq"]
        if event is None:
            continue
        if state_name is None or event.get("detail", {}).get("state") == state_name:
            require(event["source"] == "at-spi", "Event was not generated by the AT-SPI observer.")
            require(event["element_id"] == element_id, "Event belongs to the wrong element.")
            require(event["app_id"] and event["window_id"], "Fixture event is missing its attribution.")
            return event
    raise AssertionError(f"Did not receive {event_type!r} from element {element_id!r}.")


async def verify_semantics(probe, evidence, width, height):
    info = await probe.data("system.info")
    stream = info["stream_id"]
    cursor = (await probe.data("event.read", stream_id=stream, after_seq=0))["latest_seq"]
    window = await probe.main_window()
    tree = await probe.tree(window)
    controls = {name: named(tree, name) for name in (
        TEXT, CHECKBOX, DROPDOWN, STATUS, "Add Dynamic Control",
        "Remove Dynamic Control", "Open Demo Dialog",
    )}
    text_id = controls[TEXT]["element_id"]
    initial_text = await probe.inspect(text_id)
    require(initial_text["text"] == "", "The P0 fixture must start with an empty entry.")
    dropdown = await probe.inspect(controls[DROPDOWN]["element_id"])
    require(any(item.get("name") == "Alpha" for item in dropdown.get("selected_items", [])), "Dropdown default is not Alpha.")

    rect = (await probe.data("element.position", element_id=text_id))["rect"]
    x, y = midpoint(rect)
    require(0 <= x < width and 0 <= y < height, "Entry coordinates fall outside the isolated display.")
    hit = await probe.data("element.inspect", window_id=window, point={"x": x, "y": y})
    require(hit["element"]["element_id"] == text_id, "AT-SPI hit-testing did not locate the text entry.")

    before = len(probe.report["calls"])
    sample = "AgentOS P0 语义测试"
    edited = await probe.data("element.set_value", element_id=text_id, value=sample)
    require(edited["after"] == sample, "Semantic write did not apply the Unicode test value.")
    require((await probe.inspect(text_id))["text"] == sample, "AT-SPI text readback mismatch.")
    await asyncio.sleep(0.25)
    observed = await probe.data(
        "event.read", stream_id=stream, after_seq=cursor,
        filter={"type": "text.changed", "element_id": text_id},
    )
    text_events = observed["events"]
    require(text_events, "The independent listener retained no text event during the quiet interval.")
    require(all(event["source"] == "at-spi" for event in text_events), "Invalid observer event source.")
    require(not any(call["tool"].startswith("event.") for call in probe.report["calls"][before:-1]),
            "The client queried the event stream during the quiet interval.")
    evidence.extend(text_events)
    cursor = observed["next_after_seq"]

    checkbox_id = controls[CHECKBOX]["element_id"]
    unchecked = await probe.inspect(checkbox_id)
    require("checked" not in unchecked["states"], "The checkbox should start unchecked.")
    await probe.invoke(controls[CHECKBOX])
    await eventually(
        lambda: probe.inspect(checkbox_id), lambda item: "checked" in item["states"],
        "a checked checkbox",
    )
    event = await read_event(probe, stream, cursor, "state.changed", checkbox_id, state_name="checked")
    require(event.get("after") is True, "The checkbox event did not report the checked state.")
    evidence.append(event)
    cursor = event["seq"]

    await probe.invoke(controls["Add Dynamic Control"])
    added_tree = await eventually(
        lambda: probe.tree(window), lambda root: any(node.get("name") == DYNAMIC for node in all_nodes(root)),
        "a newly added dynamic button",
    )
    button_id = named(added_tree, DYNAMIC)["element_id"]
    event = await read_event(probe, stream, cursor, "element.added", button_id)
    evidence.append(event)
    await probe.invoke(controls["Remove Dynamic Control"])
    await eventually(
        lambda: probe.tree(window), lambda root: all(node.get("name") != DYNAMIC for node in all_nodes(root)),
        "removal of the dynamic button",
    )
    removed = await read_event(probe, stream, event["seq"], "element.removed", button_id)
    evidence.append(removed)
    await probe.call("element.inspect", element_id=button_id, error_code="ELEMENT_NOT_FOUND")

    await probe.invoke(controls["Open Demo Dialog"])
    dialog_windows = await eventually(
        probe.windows, lambda items: any(item.get("title") == "Demo Dialog" for item in items),
        "the modal test dialogue",
    )
    dialog = next(item for item in dialog_windows if item.get("title") == "Demo Dialog")
    await probe.invoke(named(await probe.tree(dialog["window_id"]), "Close Demo Dialog"))
    await eventually(
        probe.windows, lambda items: all(item.get("title") != "Demo Dialog" for item in items),
        "the modal test dialogue to close",
    )

    latest = (await probe.data("event.read", stream_id=stream, after_seq=removed["seq"]))["latest_seq"]
    timeout = await probe.data(
        "event.wait", stream_id=stream, after_seq=latest, timeout_ms=150,
        filter={"element_id": "fixture-never-emits-this-id"},
    )
    require(timeout["timed_out"] and timeout["event"] is None, "The wait did not report an empty timeout.")
    await probe.call("element.position", element_id=text_id, surprise=True, error_code="INVALID_ARGUMENT")
    await probe.call("system.info", instance_id="fixture-wrong-instance", error_code="OUT_OF_SCOPE")
    semantic_calls = Counter(call["tool"] for call in probe.report["calls"] if call["instance"] == probe.label)
    measure = {
        "screenshots": semantic_calls["desktop.screenshot"],
        "coordinate_actions": semantic_calls["input.click"] + semantic_calls["input.type"],
        "model_polls": 0,
        "quiet_event_capture_ms": 250,
        "verified_event_types": sorted({item["type"] for item in evidence}),
    }
    require(measure["screenshots"] == measure["coordinate_actions"] == 0, "Semantic phase used coordinate tools.")
    probe.report["semantic_phase"] = measure
    return window, text_id


async def verify_coordinate_input(probe, window, text_id, width, height, output):
    await probe.data("element.set_value", element_id=text_id, value="")
    rect = (await probe.data("element.position", element_id=text_id))["rect"]
    x, y = midpoint(rect)
    click = await probe.data("input.click", window_id=window, x=x, y=y)
    require(click["sent"], "No coordinate click was sent to Xvfb.")
    await eventually(
        lambda: probe.inspect(text_id), lambda item: "focused" in item["states"],
        "virtual input focus on the test text entry",
    )
    sample = "virtual coordinate input"
    typed = await probe.data("input.type", window_id=window, expected_element_id=text_id, text=sample)
    require(typed["sent"], "No coordinate text was sent to Xvfb.")
    await eventually(
        lambda: probe.inspect(text_id), lambda item: item["text"] == sample,
        "the text entered using the isolated display",
    )
    screenshot_data, reply = await probe.call("desktop.screenshot")
    images = [content for content in reply.content if content.type == "image"]
    require(len(images) == 1 and images[0].mimeType == "image/png", "Expected exactly one MCP PNG.")
    png = base64.b64decode(images[0].data, validate=True)
    require(png[:8] == b"\x89PNG\r\n\x1a\n" and png[12:16] == b"IHDR", "Invalid PNG signature.")
    require(struct.unpack(">II", png[16:24]) == (width, height), "PNG geometry mismatch.")
    require(hashlib.sha256(png).hexdigest() == screenshot_data["sha256"], "PNG digest mismatch.")
    (output / "desktop.png").write_bytes(png)
    probe.report["screenshot"] = screenshot_data


async def run(args, report, evidence):
    manifest = json.loads(args.state.read_text(encoding="utf-8"))
    async with AsyncExitStack() as stack:
        primary = await stack.enter_async_context(open_probe(args.state, report, "primary"))
        other = None
        if args.other_state:
            other = await stack.enter_async_context(open_probe(args.other_state, report, "secondary"))
            require(primary.instance_id != other.instance_id, "The two probes share an instance ID.")
            other_window = await other.main_window()
            other_text = named(await other.tree(other_window), TEXT)["element_id"]
            other_info = await other.data("system.info")
            other_stream = other_info["stream_id"]
            other_seq = (await other.data("event.read", stream_id=other_stream, after_seq=0))["latest_seq"]
            other_initial = (await other.inspect(other_text))["text"]

        window, text_id = await verify_semantics(primary, evidence, manifest["width"], manifest["height"])
        await verify_coordinate_input(primary, window, text_id, manifest["width"], manifest["height"], args.output_dir)
        if other is not None:
            info = await primary.data("system.info")
            require(info["stream_id"] != other_stream, "The instances share an event stream.")
            await other.call("system.info", instance_id=primary.instance_id, error_code="OUT_OF_SCOPE")
            require((await other.inspect(other_text))["text"] == other_initial, "The secondary text changed.")
            independent = await other.data(
                "event.read", stream_id=other_stream, after_seq=other_seq, filter={"type": "text.changed"},
            )
            require(not independent["events"], "A primary text event appeared in the second instance.")
            report["second_instance"] = {
                "separate_stream": True, "cross_instance_rejected": True,
                "initial_text_preserved": True, "text_events": len(independent["events"]),
            }
    report["client_transport_closed"] = True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--state", required=True, type=Path)
    parser.add_argument("--other-state", type=Path)
    parser.add_argument("--output-dir", required=True, type=Path)
    args = parser.parse_args()
    args.output_dir.mkdir(parents=True, exist_ok=True)
    report = {"sdk_version": importlib.metadata.version("mcp"), "mcp": {}, "calls": [], "passed": False}
    evidence = []
    try:
        asyncio.run(run(args, report, evidence))
        report["passed"] = True
    except BaseException as error:
        report["failure"] = {"type": type(error).__name__, "message": str(error)}
        raise
    finally:
        report["call_count"] = len(report["calls"])
        (args.output_dir / "mcp_calls.json").write_text(
            json.dumps(report, indent=2, ensure_ascii=False) + "\n", encoding="utf-8",
        )
        event_records = sorted({event["seq"]: event for event in evidence}.values(), key=lambda event: event["seq"])
        with (args.output_dir / "events.jsonl").open("w", encoding="utf-8") as target:
            for event in event_records:
                target.write(json.dumps(event, ensure_ascii=False) + "\n")
    print(f"MCP smoke passed ({report['call_count']} tool calls). Evidence: {args.output_dir}")


if __name__ == "__main__":
    main()
