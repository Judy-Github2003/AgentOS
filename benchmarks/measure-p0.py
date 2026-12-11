#!/usr/bin/env python3
"""Measure local MCP and AT-SPI calls against a running AgentOS test desktop."""

import argparse
import asyncio
import json
import math
import statistics
import sys
from pathlib import Path
from time import perf_counter_ns

from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client


ROOT = Path(__file__).resolve().parents[1]


def percentile_summary(samples):
    ordered = sorted(samples)
    return {
        "n": len(ordered),
        "p50_ms": round(statistics.median(ordered), 3),
        "p95_ms": round(ordered[math.ceil(0.95 * len(ordered)) - 1], 3),
        "max_ms": round(ordered[-1], 3),
    }


def locate(node, name):
    if node.get("name") == name:
        return node["element_id"]
    for child in node.get("children", []):
        found = locate(child, name)
        if found:
            return found
    return None


async def collect(state_path: Path, sample_count: int) -> dict:
    state = json.loads(state_path.read_text())
    target = state["instance_id"]
    params = StdioServerParameters(
        command=sys.executable,
        args=[str(ROOT / "mcp" / "agentos_server.py"), "--state", str(state_path)],
    )
    rows = []

    async with stdio_client(params) as (read, write):
        async with ClientSession(read, write) as session:
            await session.initialize()

            async def invoke(tool, **arguments):
                result = await session.call_tool(tool, {"instance_id": target, **arguments})
                if result.isError or not result.structuredContent:
                    raise RuntimeError(f"{tool} failed: {result.structuredContent or result.content}")
                return result.structuredContent["data"]

            info = await invoke("system.info")
            stream = info["stream_id"]
            windows = (await invoke("window.list"))["windows"]
            window_id = next(
                window["window_id"] for window in windows
                if window["title"] == "AgentOS P0 Test App"
            )
            tree = await invoke("element.tree", window_id=window_id)
            input_id = locate(tree["root"], "Demo Text")
            if not input_id:
                raise RuntimeError("GTK demo text control is missing")

            cursor = (await invoke("event.read", stream_id=stream, after_seq=0))["latest_seq"]
            for index in range(sample_count + 2):
                start = perf_counter_ns()
                await invoke("element.tree", window_id=window_id)
                tree_ms = (perf_counter_ns() - start) / 1_000_000

                cursor = (await invoke("event.read", stream_id=stream, after_seq=cursor))["latest_seq"]
                value = f"p0-benchmark-{index}"
                start = perf_counter_ns()
                await invoke("element.set_value", element_id=input_id, value=value)
                inspected = (await invoke("element.inspect", element_id=input_id))["element"]
                readback_ms = (perf_counter_ns() - start) / 1_000_000
                if inspected.get("text") != value:
                    raise RuntimeError("AT-SPI did not read back the benchmark text")
                event = await invoke(
                    "event.wait",
                    stream_id=stream,
                    after_seq=cursor,
                    timeout_ms=3000,
                    filter={"type": "text.changed", "element_id": input_id},
                )
                event_ms = (perf_counter_ns() - start) / 1_000_000
                if event["timed_out"]:
                    raise RuntimeError("AT-SPI event was not observed")
                cursor = event["next_after_seq"]
                if index >= 2:
                    rows.append({
                        "tree_ms": tree_ms,
                        "set_and_readback_ms": readback_ms,
                        "set_readback_and_event_ms": event_ms,
                    })

    return {
        "measurement": "single stdio client on local Fedora WSL2",
        "warmup_iterations": 2,
        "failures": 0,
        "summary": {
            metric: percentile_summary([row[metric] for row in rows]) for metric in rows[0]
        },
        "samples": rows,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--state", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--samples", type=int, default=20, choices=range(1, 101), metavar="1..100")
    args = parser.parse_args()
    result = asyncio.run(collect(args.state.resolve(), args.samples))
    args.output.write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(result["summary"], indent=2))


if __name__ == "__main__":
    main()
