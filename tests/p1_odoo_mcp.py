"""Verify a real Odoo write, process restart and replay using the MCP client."""

import asyncio
import datetime as dt
import json
import os
from pathlib import Path
import tempfile
import uuid

from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client

LAB = Path.home() / ".local/share/agentos-discovery-lab"


async def main():
    state = Path(tempfile.mkdtemp(prefix="mcp-", dir=LAB / "p1-odoo"))
    operation = "mcp-" + uuid.uuid4().hex
    name = "P1 MCP " + operation
    env = {
        **os.environ,
        "AGENTOS_P1_ENROLLMENT": "1",
        "AGENTOS_P1_STATE": str(state),
        "AGENTOS_P1_INSTANCE": "odoo-p1",
        "AGENTOS_P1_ROLE": "buyer",
        "AGENTOS_P1_ADAPTER": str(LAB / "p1-build/odoo/debug/agentos-p1-odoo"),
    }
    params = StdioServerParameters(
        command=str(LAB / "p1-build/runtime/debug/agentos-business-runtime"), env=env
    )
    context = {
        "operation_id": operation,
        "idempotency_key": operation,
        "expected_state": "absent",
    }
    req = {"arguments": {"name": name}, "context": context}
    receipt = {
        "utc": dt.datetime.now(dt.timezone.utc).isoformat(),
        "operation_id": operation,
        "transport": "MCP stdio",
        "expected_product_name": name,
        "sessions": [],
    }
    for i in range(2):
        async with stdio_client(params) as (rd, wr), ClientSession(rd, wr) as client:
            await client.initialize()
            available = {t.name for t in (await client.list_tools()).tools}
            assert {
                "product.create",
                "product.get",
                "operation.status",
                "operation.reconcile",
            } <= available
            result = (await client.call_tool("product.create", req)).structuredContent
            assert result["ok"] and result["state"] == "CONFIRMED", result
            pk = result["result"]["id"]
            item = (
                await client.call_tool("product.get", {"arguments": {"id": pk}})
            ).structuredContent
            assert item["ok"] and item["result"]["name"] == name
            status = (
                await client.call_tool(
                    "operation.status", {"arguments": {"operation_id": operation}}
                )
            ).structuredContent
            assert status["ok"] and status["result"]["state"] == "CONFIRMED", status
            receipt["sessions"].append(
                {
                    "session": i + 1,
                    "visible_tool_count": len(available),
                    "id": pk,
                    "standard_id": item["result"]["standard_id"],
                    "state": "CONFIRMED",
                }
            )
    assert receipt["sessions"][0]["id"] == receipt["sessions"][1]["id"]
    path = state / "receipt.json"
    path.write_text(json.dumps(receipt, indent=2) + "\n")
    print("Verified MCP write, restarted and replayed", path)


if __name__ == "__main__":
    asyncio.run(main())
