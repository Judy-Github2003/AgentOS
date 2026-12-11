"""Cold ordinary-reader access to Dolibarr's frozen synthetic supplier via four read paths."""

import argparse
import asyncio
import datetime as dt
import json
import math
import os
from pathlib import Path
import resource
import statistics
import subprocess
import sys
import time
from urllib.parse import urlsplit
from urllib.request import ProxyHandler, Request, build_opener

from p1_routes import ocr

LAB = Path.home() / ".local/share/agentos-discovery-lab"
PRIVATE = LAB / "p1-dolibarr/private"
BASE = "http://127.0.0.1:18181"
PAGE = "/societe/consumption.php?socid=1"
REST = "/api/index.php/thirdparties/1"
NAME = "Juniper P1 Components"
CODE = "P1-SUP-JUNIPER"
CLOCK = time.perf_counter_ns
ROUTES = ("A", "B", "C", "D")


def validate(name, code):
    return {"name": name == NAME, "supplier_code": code == CODE}


def box_text(words, left, top, right, bottom):
    hits = []
    for word in words:
        x = int(word["left"]) + int(word["width"]) / 2
        y = int(word["top"]) + int(word["height"]) / 2
        if left <= x <= right and top <= y <= bottom:
            hits.append(word)
    return " ".join(w["text"] for w in sorted(hits, key=lambda w: int(w["left"])))


def official(mark):
    opener = build_opener(ProxyHandler({}))
    mark("client_initialized")
    key = (PRIVATE / "reader.key").read_text().strip()
    request = Request(BASE + REST, headers={"DOLAPIKEY": key})
    mark("capability_located_credentials_loaded")
    with opener.open(request, timeout=12) as response:
        mark("response_headers")
        record = json.load(response)
    mark("result_available")
    assert int(record["id"]) == 1 and int(record["fournisseur"]) == 1
    return validate(record["name"], record["code_fournisseur"])


async def mcp_read(mark):
    from mcp import ClientSession, StdioServerParameters
    from mcp.client.stdio import stdio_client

    env = {
        **os.environ,
        "AGENTOS_P1_INSTANCE": "dolibarr-p1",
        "AGENTOS_P1_ROLE": "reader",
        "AGENTOS_P1_ADAPTER": str(LAB / "p1-dolibarr/build/debug/agentos-p1-dolibarr"),
        "AGENTOS_P1_STATE": str(LAB / "p1-state"),
    }
    params = StdioServerParameters(
        command=str(LAB / "p1-build/runtime/debug/agentos-business-runtime"), env=env
    )
    async with stdio_client(params) as (rd, wr), ClientSession(rd, wr) as client:
        await client.initialize()
        mark("client_initialized")
        tools = (await client.list_tools()).tools
        assert any(t.name == "supplier.get" for t in tools)
        mark("capability_located")
        response = await client.call_tool("supplier.get", {"arguments": {"id": 1}})
        mark("result_available")
        assert not response.isError and response.structuredContent["ok"]
        record = response.structuredContent["result"]
        assert record["id"] == 1 and record["erp_instance_id"] == "dolibarr-p1"
        fields = validate(record["name"], record["code"])
        mark("result_verified")
        return fields


def browser_read(route, mark):
    from playwright.sync_api import sync_playwright

    pwd = json.loads((PRIVATE / "roles.json").read_text())["reader"]["password"]
    with sync_playwright() as p, p.chromium.launch(chromium_sandbox=True) as browser:
        ctx = browser.new_context(
            viewport={"width": 1280, "height": 800}, service_workers="block"
        )
        ctx.route(
            "**/*",
            lambda r: r.continue_()
            if urlsplit(r.request.url).netloc == "127.0.0.1:18181"
            else r.abort(),
        )
        pg = ctx.new_page()
        pg.set_default_timeout(9000)
        mark("client_initialized")
        pg.goto(BASE, wait_until="domcontentloaded")
        mark("login_available")
        if route == "A":
            assert any(r["text"] == "Dolibarr" for r in ocr(pg))
            # One-time calibration on the empty login form at this fixed viewport.
            pg.mouse.click(650, 310)
            pg.keyboard.insert_text("p1reader")
            pg.mouse.click(650, 382)
            pg.keyboard.insert_text(pwd)
            with pg.expect_navigation(wait_until="domcontentloaded"):
                pg.mouse.click(640, 474)
        else:
            pg.locator("input[name=username]").fill("p1reader")
            pg.locator("input[name=password]").fill(pwd)
            with pg.expect_navigation(wait_until="domcontentloaded"):
                pg.locator("[type=submit]").click()
        mark("authenticated")
        url = BASE + PAGE
        mark("capability_located")
        pg.goto(url, wait_until="domcontentloaded")
        mark("page_delivered")
        if route == "A":
            words = ocr(pg)
            mark("result_available")
            fields = validate(
                box_text(words, 420, 172, 900, 201), box_text(words, 548, 302, 850, 324)
            )
        else:
            name = (
                pg.locator(".refid.refidpadding > span.valignmiddle")
                .inner_text()
                .strip()
            )
            code = (
                pg.locator("tr")
                .filter(has_text="Vendor Code")
                .locator("span.clipboardCPValue")
                .inner_text()
                .strip()
            )
            mark("result_available")
            fields = validate(name, code)
        mark("result_verified")
        return fields


def worker(route):
    start = CLOCK()
    times = {}

    def mark(key):
        times[key] = CLOCK() - start

    fields = {"name": False, "supplier_code": False}
    error = None
    try:
        if route in ("A", "B"):
            fields = browser_read(route, mark)
        elif route == "C":
            fields = asyncio.run(mcp_read(mark))
        else:
            fields = official(mark)
            mark("result_verified")
    except Exception as exc:
        error = type(exc).__name__
    elapsed = CLOCK() - start
    own, children = [
        resource.getrusage(which)
        for which in (resource.RUSAGE_SELF, resource.RUSAGE_CHILDREN)
    ]
    return {
        "ok": all(fields.values()),
        "strict_fields": fields,
        "exception_type": error,
        "stages_from_start_ns": times,
        "elapsed_ns": elapsed,
        "cpu_s": own.ru_utime + own.ru_stime + children.ru_utime + children.ru_stime,
        "worker_peak_kib": own.ru_maxrss,
        "max_reaped_child_peak_kib": children.ru_maxrss,
    }


def pct(values, fraction):
    vals = sorted(values)
    return round(vals[math.ceil(len(vals) * fraction) - 1] / 1e6, 3) if vals else None


def benchmark(rounds, out):
    browser_root = Path(os.environ["AGENTOS_P1_BROWSER"])
    rows = []
    report = {
        "schema": "agentos.p1.route_benchmark.v1",
        "started_utc": dt.datetime.now(dt.timezone.utc).isoformat(),
        "instance": "dolibarr-p1",
        "erp_version": "24.0.4",
        "record_id": 1,
        "expected": {"name": NAME, "supplier_code": CODE},
        "ordinary_role": "reader",
        "routes": {
            "A": "screenshot, OCR and calibrated coordinates",
            "B": "Playwright structured UI",
            "C": "official MCP client to Rust runtime and Rust adapter",
            "D": "official REST GET with reader API key",
        },
        "method": "One fresh OS client per sample. Rotate route order by round. Fixed 1280x800 login and known supplier page for A/B. Client elapsed includes teardown, excludes interpreter process launch. CPU and peak RSS are client-side. Web auth has a separate navigation; API key auth and business retrieval share one request. ERP event loss and duplicates do not apply to this read-only benchmark.",
        "samples": rows,
        "complete": False,
    }
    for iteration in range(rounds):
        for offset in range(4):
            route = ROUTES[(iteration + offset) % 4]
            interpreter = (
                browser_root / "venv/bin/python"
                if route in ("A", "B")
                else sys.executable
            )
            start = CLOCK()
            r = subprocess.run(
                [str(interpreter), __file__, "--worker", route],
                capture_output=True,
                text=True,
                check=True,
                timeout=45,
            )
            sample = json.loads(r.stdout)
            sample.update(
                round=iteration, route=route, outer_elapsed_ns=CLOCK() - start
            )
            rows.append(sample)
        out.write_text(json.dumps(report, indent=2) + "\n")
    summary = {}
    for route in ROUTES:
        samples = [s for s in rows if s["route"] == route]
        good = [s for s in samples if s["ok"]]
        attempts = [s["elapsed_ns"] for s in samples]
        success = [s["elapsed_ns"] for s in good]
        summary[route] = {
            "n": len(samples),
            "strict_success": len(good),
            "correct_fields": sum(sum(s["strict_fields"].values()) for s in samples),
            "attempt_p50_ms": pct(attempts, 0.5),
            "attempt_p95_ms": pct(attempts, 0.95),
            "success_p50_ms": pct(success, 0.5),
            "success_p95_ms": pct(success, 0.95),
            "median_client_cpu_s": statistics.median(s["cpu_s"] for s in samples),
            "median_worker_peak_kib": statistics.median(
                s["worker_peak_kib"] for s in samples
            ),
            "median_max_reaped_child_peak_kib": statistics.median(
                s["max_reaped_child_peak_kib"] for s in samples
            ),
        }
    report.update(
        complete=True,
        summary=summary,
        finished_utc=dt.datetime.now(dt.timezone.utc).isoformat(),
    )
    out.write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps(summary))


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--worker", choices=ROUTES)
    parser.add_argument("--rounds", type=int, default=25)
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    if args.worker:
        print(json.dumps(worker(args.worker)))
    else:
        if args.out is None or args.rounds < 1:
            parser.error("provide a receipt path and a positive round count")
        benchmark(args.rounds, args.out)
