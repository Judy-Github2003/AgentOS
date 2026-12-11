"""Change only a synthetic supplier's city, repeat, restore, and compare four independent views."""

import argparse
import datetime as dt
import json
import os
from pathlib import Path
import subprocess
import tempfile
import uuid
from urllib.parse import urlsplit
import xmlrpc.client

from playwright.sync_api import sync_playwright

LAB = Path.home() / ".local/share/agentos-discovery-lab"
ORIGIN = "http://127.0.0.1:18189"
MODEL = "res.partner"
DATABASE = "agentos_p1"
PRIVATE = LAB / "p1-odoo/private"
FIELDS = ["id", "name", "city", "supplier_rank"]


def now():
    return dt.datetime.now(dt.timezone.utc).isoformat()


def account(role):
    return json.loads((PRIVATE / f"{role}.json").read_text())


def official(role):
    profile = account(role)
    uid = xmlrpc.client.ServerProxy(ORIGIN + "/xmlrpc/2/common").authenticate(
        DATABASE, profile["login"], profile["password"], {}
    )
    assert isinstance(uid, int) and uid > 0

    def call(method, args, kwargs=None, experiment_id="initialization"):
        client = xmlrpc.client.ServerProxy(
            ORIGIN + "/xmlrpc/2/object",
            headers=[("X-AgentOS-Experiment", experiment_id)],
        )
        return client.execute_kw(
            DATABASE, uid, profile["password"], MODEL, method, args, kwargs or {}
        )

    return call


def synthetic_supplier(name, city, run, directory):
    env = {
        **os.environ,
        "AGENTOS_P1_ENROLLMENT": "1",
        "AGENTOS_P1_ROLE": "buyer",
        "AGENTOS_P1_INSTANCE": "odoo-p1",
        "AGENTOS_P1_STATE": str(directory),
        "AGENTOS_P1_ADAPTER": str(LAB / "p1-build/odoo/debug/agentos-p1-odoo"),
    }
    request = {
        "tool": "supplier.create",
        "arguments": {"name": name, "city": city},
        "context": {
            "operation_id": run,
            "idempotency_key": run,
            "expected_state": "absent",
        },
    }
    response = subprocess.run(
        [LAB / "p1-build/runtime/debug/agentos-business-runtime", "--jsonl"],
        input=json.dumps(request) + "\n",
        capture_output=True,
        text=True,
        check=True,
        env=env,
        timeout=40,
    )
    reply = json.loads(response.stdout)
    assert reply["ok"] and reply["state"] == "CONFIRMED", reply
    return int(reply["result"]["id"])


def sql_read(pk):
    assert os.environ["DOCKER_HOST"] == "unix://" + str(LAB / "run/docker.sock")
    sql = f"""BEGIN READ ONLY;
    SELECT current_setting('transaction_read_only');
    SELECT json_build_object('id',id,'name',name,'city',city,'supplier_rank',supplier_rank)
      FROM res_partner WHERE id={int(pk)};
    ROLLBACK;"""
    proc = subprocess.run(
        [
            "docker",
            "exec",
            "-i",
            "agentos-p1-odoo-db-1",
            "psql",
            "-XAtq",
            "-v",
            "ON_ERROR_STOP=1",
            "-U",
            "postgres",
            "-d",
            DATABASE,
        ],
        input=sql,
        text=True,
        capture_output=True,
        check=True,
    )
    readonly, row = proc.stdout.strip().splitlines()
    assert readonly == "on"
    return json.loads(row)


def browser_read(ctx, pk, name, city, experiment_id):
    page = ctx.new_page()
    page.set_extra_http_headers({"X-AgentOS-Experiment": experiment_id})
    page.set_default_timeout(12000)
    network = []

    def business_response(response):
        path = urlsplit(response.url).path
        if path.endswith("/res.partner/web_read") and response.status == 200:
            document = response.json()
            records = document.get("result", [])
            for row in records:
                if row.get("id") == pk and "city" in row:
                    network.append(
                        {
                            "method": response.request.method,
                            "path": path,
                            "http_status": response.status,
                            "experiment_header": response.request.headers.get(
                                "x-agentos-experiment"
                            ),
                            "rpc_request_id": document.get("id"),
                            "id": row["id"],
                            "name": row.get("name"),
                            "city": row.get("city"),
                        }
                    )

    page.on("response", business_response)
    try:
        page.goto(ORIGIN + f"/odoo/res.partner/{pk}", wait_until="domcontentloaded")
        view = page.locator(".o_form_view")
        label = view.get_by_text(name, exact=True).first
        observed_city = view.get_by_text(city, exact=True).first
        label.wait_for()
        observed_city.wait_for()
        shown = {
            "name": label.inner_text().strip(),
            "city": observed_city.inner_text().strip(),
        }
        assert network and all(
            row["name"] == name
            and row["city"] == city
            and row["experiment_header"] == experiment_id
            for row in network
        ), network
        return {
            "page_path": urlsplit(page.url).path,
            "dom": shown,
            "business_responses": network,
        }
    finally:
        page.close()


def run(out):
    directory = Path(tempfile.mkdtemp(prefix="field-", dir=LAB / "p1-odoo"))
    run_id = "field-" + uuid.uuid4().hex[:12]
    name, original = "P1 Field " + run_id, "P1 Anchor"
    writer, observer = official("buyer"), official("reader")
    pk = synthetic_supplier(name, original, run_id, directory)
    report = {
        "schema": "agentos.p1.field-experiment.v1",
        "run": run_id,
        "started_utc": now(),
        "erp_instance_id": "odoo-p1",
        "entity": "Supplier",
        "native_id": pk,
        "standard_id": f"urn:agentos:lab:odoo-p1:Supplier:{pk}",
        "changed_field": "city",
        "control_fields": ["id", "name", "supplier_rank"],
        "writer": "buyer via official XML-RPC",
        "observer": "separate reader via XML-RPC and Chromium plus read-only SQL",
        "scope": "Only this generated local record; automatic ERP audit fields may also change.",
        "erp_file_events": {
            "status": "unavailable",
            "reason": "No filesystem event observer was attached.",
        },
        "steps": [],
    }
    with sync_playwright() as pw, pw.chromium.launch(chromium_sandbox=True) as browser:
        ctx = browser.new_context(service_workers="block")
        ctx.route(
            "**/*",
            lambda r: r.continue_()
            if urlsplit(r.request.url).netloc == "127.0.0.1:18189"
            else r.abort(),
        )
        login = ctx.new_page()
        login.goto(ORIGIN + "/web/login?db=" + DATABASE)
        profile = account("reader")
        login.locator("input[name=login]").fill(profile["login"])
        login.locator("input[name=password]").fill(profile["password"])
        login.locator("button[type=submit]").click()
        login.wait_for_url("**/odoo**", timeout=12000)
        login.close()

        def observe(city, experiment_id):
            (row,) = observer(
                "read", [[pk]], {"fields": FIELDS}, experiment_id=experiment_id
            )
            expected = {"id": pk, "name": name, "city": city, "supplier_rank": 1}
            sql_row = sql_read(pk)
            assert row == expected and sql_row == expected
            web = browser_read(ctx, pk, name, city, experiment_id)
            return {
                "utc": now(),
                "experiment_id": experiment_id,
                "official_api": row,
                "sql_readonly": sql_row,
                "browser": web,
            }

        observed = observe(original, run_id + "-baseline")
        report["baseline"] = observed
        try:
            for i, city in enumerate(
                ["P1 Delta One", original, "P1 Delta Two", original], start=1
            ):
                experiment_id = f"{run_id}-{i}"
                before = observe(observed["official_api"]["city"], experiment_id)
                step = {
                    "experiment_id": experiment_id,
                    "before": before,
                    "single_field_write": {
                        "model": MODEL,
                        "id": pk,
                        "values": {"city": city},
                    },
                    "issued_utc": now(),
                }
                assert (
                    writer("write", [[pk], {"city": city}], experiment_id=experiment_id)
                    is True
                )
                observed = observe(city, experiment_id)
                step["after"] = observed
                report["steps"].append(step)
        finally:
            (current,) = observer("read", [[pk]], {"fields": ["city"]})
            if current["city"] != original:
                assert writer("write", [[pk], {"city": original}]) is True
            (restored,) = observer("read", [[pk]], {"fields": ["city"]})
            assert restored["city"] == original
        report["restored"] = (
            observed["official_api"] == report["baseline"]["official_api"]
        )
        assert report["restored"] and len(report["steps"]) == 4
        report["finished_utc"] = now()
        ctx.close()
    out.write_text(json.dumps(report, indent=2) + "\n")
    print(
        f"Verified two changes and two restorations on res.partner/{pk}. Receipt {out}"
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--out", type=Path, required=True)
    run(parser.parse_args().out)
