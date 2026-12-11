"""Odoo P1 integration suite. Run with the dedicated Fedora lab and built runtime."""

import base64
import concurrent.futures
import datetime as dt
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time
import uuid
import xmlrpc.client

ROOT = Path(__file__).resolve().parents[1]
LAB = Path.home() / ".local/share/agentos-discovery-lab"
STATE = Path(tempfile.mkdtemp(prefix="odoo-acceptance-", dir=LAB / "p1-odoo"))
BIN = LAB / "p1-build/runtime/debug/agentos-business-runtime"
ADAPTER = LAB / "p1-build/odoo/debug/agentos-p1-odoo"
FAULT = STATE / "lose-reply"
shutil.copyfile(ROOT / "tests/p1_odoo_reply_loss.py", FAULT)
FAULT.chmod(0o700)
RUN = dt.datetime.now(dt.timezone.utc).strftime("%Y%m%d-%H%M%S-") + uuid.uuid4().hex[:6]
API = "http://127.0.0.1:18189/xmlrpc/2/"
DATA = b"AgentOS P1 verified attachment\n" + RUN.encode() + bytes(range(32))
B64 = base64.b64encode(DATA).decode()
EVIDENCE = {
    "run": RUN,
    "utc": dt.datetime.now(dt.timezone.utc).isoformat(),
    "database": "agentos_p1",
    "normal": [],
    "exceptions": [],
    "concurrent": [],
    "recovered": [],
}


def save():
    (STATE / "receipt.json").write_text(json.dumps(EVIDENCE, indent=2) + "\n")


def call(tool, args, op=None, role="buyer", state=None, lose=None, scope=None):
    context = (
        {}
        if not op
        else {
            "operation_id": RUN + "-" + op,
            "idempotency_key": RUN + "-" + op,
            "expected_state": state
            or ("draft" if tool == "purchase_order.confirm" else "absent"),
        }
    )
    context.update(scope or {})
    request = {"tool": tool, "arguments": args, "context": context}
    env = {
        **os.environ,
        "AGENTOS_P1_ENROLLMENT": "1",
        "AGENTOS_P1_STATE": str(STATE),
        "AGENTOS_P1_ADAPTER": str(FAULT if lose else ADAPTER),
        "AGENTOS_P1_INSTANCE": "odoo-p1",
        "AGENTOS_P1_ROLE": role,
        "P1_TEST_LOSS": lose or "",
    }
    start = time.monotonic_ns()
    raw = subprocess.run(
        [BIN, "--jsonl"],
        env=env,
        input=json.dumps(request) + "\n",
        capture_output=True,
        text=True,
        timeout=45,
        check=True,
    )
    return json.loads(raw.stdout), (time.monotonic_ns() - start) / 1e6


def success(tool, args, op=None, role="buyer"):
    reply, elapsed = call(tool, args, op, role=role)
    assert reply["ok"], (tool, reply)
    result = reply["result"]
    EVIDENCE["normal"].append(
        {
            "tool": tool,
            "id": result.get("id"),
            "operation_id": reply.get("operation_id"),
            "elapsed_ms": round(elapsed, 3),
        }
    )
    save()
    return result


def reject(tool, args, expected, op=None, **kwargs):
    r, ms = call(tool, args, op, **kwargs)
    assert not r["ok"] and r["code"].lower() == expected.lower(), (tool, r)
    EVIDENCE["exceptions"].append(
        {
            "tool": tool,
            "code": r["code"],
            "state": r.get("state"),
            "elapsed_ms": round(ms, 3),
        }
    )
    save()


def official_login(role):
    creds = json.loads((LAB / "p1-odoo/private" / (role + ".json")).read_text())
    uid = xmlrpc.client.ServerProxy(API + "common").authenticate(
        "agentos_p1", creds["login"], creds["password"], {}
    )
    assert uid
    client = xmlrpc.client.ServerProxy(API + "object")
    return lambda model, method, args, kw=None: client.execute_kw(
        "agentos_p1", uid, creds["password"], model, method, args, kw or {}
    )


def marker(op):
    packed = json.dumps(["lab", "odoo-p1", RUN + "-" + op], separators=(",", ":"))
    return "AGOS-P1-" + hashlib.sha256(packed.encode()).hexdigest()


def run():
    print("Private receipt directory", STATE, flush=True)
    state = success("erp.capabilities", {}, role="reader")
    assert state["erp_version"] == "19.0.20261203"
    vendor_name = "P1 supplier " + RUN
    product_name = "P1 product " + RUN
    supplier = success(
        "supplier.create", {"name": vendor_name, "city": "P1 Harbor"}, "vendor"
    )["id"]
    product = success("product.create", {"name": product_name}, "product")["id"]
    verified = success("supplier.verify", {"id": supplier}, role="reader")
    assert (
        verified["verification_status"] == "verified" and verified["supplier_rank"] > 0
    )
    assert (
        success("supplier.get", {"id": supplier}, role="reader")["name"] == vendor_name
    )
    assert (
        success("supplier.search", {"query": vendor_name}, role="reader")["items"][0][
            "id"
        ]
        == supplier
    )
    assert (
        success("product.search", {"query": product_name}, role="reader")["items"][0][
            "id"
        ]
        == product
    )
    assert success("product.get", {"id": product}, role="reader")["purchase_ok"]
    order_args = {
        "supplier_id": supplier,
        "lines": [
            {"product_id": product, "quantity": 2, "unit_price": 12.50, "tax_rate": 15}
        ],
    }
    draft = success("purchase_order.create_draft", order_args, "main-draft")
    oid = draft["id"]
    assert draft["state"] == "draft"
    confirmed = success(
        "purchase_order.confirm", {"id": oid}, "main-confirm", role="approver"
    )
    assert confirmed["state"] == "purchase"
    v = success(
        "purchase_order.verify",
        {"id": oid, "expected_state": "purchase", "expected_total": 28.75},
        role="reader",
    )
    assert (
        v["amount_tax"] == 3.75 and v["amount_untaxed"] == 25.0 and len(v["lines"]) == 1
    )
    assert (
        success("purchase_order.get", {"id": oid}, role="reader")["name"]
        == confirmed["name"]
    )
    attachment_args = {
        "order_id": oid,
        "name": "P1-" + RUN + ".bin",
        "content_base64": B64,
    }
    aid = success("attachment.upload", attachment_args, "main-attachment")["id"]
    assert (
        base64.b64decode(
            success("attachment.get", {"id": aid}, role="reader")["content_base64"],
            validate=True,
        )
        == DATA
    )
    assert (
        success("attachment.verify", {"id": aid, "content_base64": B64}, role="reader")[
            "sha256"
        ]
        == hashlib.sha256(DATA).hexdigest()
    )

    keys = [
        ("supplier.create", "vendor", supplier),
        ("product.create", "product", product),
        ("purchase_order.create_draft", "main-draft", oid),
        ("attachment.upload", "main-attachment", aid),
    ]

    # Ten genuinely distinct keys are admitted concurrently, independent of races on the duplicate keys below.
    def independent(i):
        op = "parallel-" + str(i)
        result, ms = call(
            "product.create", {"name": "P1 parallel " + RUN + " " + str(i)}, op
        )
        assert result["ok"], result
        return op, result["result"]["id"], round(ms, 3)

    with concurrent.futures.ThreadPoolExecutor(max_workers=5) as ex:
        many = list(ex.map(independent, range(10)))
    assert len({pk for _, pk, _ in many}) == 10
    EVIDENCE["distinct_parallel_keys"] = many
    keys.extend(("product.create", k, pk) for k, pk, _ in many)
    for i in range(10):
        op = "duplicate-" + str(i)
        args = {"name": "P1 duplicate " + RUN + " " + str(i)}
        with concurrent.futures.ThreadPoolExecutor(max_workers=4) as ex:
            replies = list(
                ex.map(lambda _: call("supplier.create", args, op), range(4))
            )
        assert all(r["ok"] for r, _ in replies), replies
        ids = {r["result"]["id"] for r, _ in replies}
        assert len(ids) == 1
        pk = ids.pop()
        keys.append(("supplier.create", op, pk))
        EVIDENCE["concurrent"].append(
            {
                "operation": op,
                "requests": 4,
                "record_ids": [r["result"]["id"] for r, _ in replies],
                "duration_ms": [round(ms, 3) for _, ms in replies],
            }
        )
    confirm_targets = []
    for i in range(2):
        op = f"recovery-draft-{i}"
        pk = success("purchase_order.create_draft", order_args, op)["id"]
        confirm_targets.append(pk)
        keys.append(("purchase_order.create_draft", op, pk))
    for i in range(10):
        case = i % 5
        tool, args, role = [
            (
                "supplier.create",
                {"name": "P1 reply-loss " + RUN + " " + str(i)},
                "buyer",
            ),
            (
                "product.create",
                {"name": "P1 reply-loss " + RUN + " " + str(i)},
                "buyer",
            ),
            ("purchase_order.create_draft", order_args, "buyer"),
            ("attachment.upload", attachment_args, "buyer"),
            ("purchase_order.confirm", {"id": confirm_targets[i // 5]}, "approver"),
        ][case]
        op = "lost-" + str(i)
        r, _ = call(tool, args, op, role=role, lose="after")
        assert r["state"] == "UNKNOWN" and not r["ok"], r
        # New runtime process after response loss. A normal repeat may not dispatch another write.
        replay, _ = call(tool, args, op, role=role)
        assert not replay["ok"] and replay["state"] == "UNKNOWN", replay
        found = success(
            "operation.reconcile", {"operation_id": RUN + "-" + op}, role=role
        )
        pk = found["id"]
        if tool != "purchase_order.confirm":
            keys.append((tool, op, pk))
        expected, _ = call(tool, args, op, role=role)
        assert (
            expected["ok"]
            and expected["state"] == "CONFIRMED"
            and expected["result"]["id"] == pk
        )
        EVIDENCE["recovered"].append(
            {
                "tool": tool,
                "op": op,
                "id": pk,
                "before": "UNKNOWN",
                "blind_repeat": "UNKNOWN",
                "after": "CONFIRMED",
                "replayed_id": pk,
            }
        )

    # Permanent absence stays UNKNOWN, separate from a successful-but-disconnected write.
    op = "pre-dispatch-loss"
    lost, _ = call("supplier.create", {"name": "P1 no write " + RUN}, op, lose="before")
    assert lost["state"] == "UNKNOWN"
    indeterminate, _ = call("operation.reconcile", {"operation_id": RUN + "-" + op})
    assert not indeterminate["ok"] and indeterminate["state"] == "UNKNOWN"
    EVIDENCE["absent_after_loss"] = "UNKNOWN"
    # The same final state on the target is insufficient to credit a different operation.
    other = "before-confirm-already-closed"
    incomplete, _ = call(
        "purchase_order.confirm", {"id": oid}, other, role="approver", lose="before"
    )
    assert incomplete["state"] == "UNKNOWN"
    checked, _ = call(
        "operation.reconcile", {"operation_id": RUN + "-" + other}, role="approver"
    )
    assert checked["state"] == "UNKNOWN" and not checked["ok"]
    EVIDENCE["foreign_confirmation"] = {
        "order_id": oid,
        "state": "purchase",
        "unrelated_operation_state": "UNKNOWN",
    }
    contended = success("purchase_order.create_draft", order_args, "confirmation-race")[
        "id"
    ]
    keys.append(("purchase_order.create_draft", "confirmation-race", contended))
    with concurrent.futures.ThreadPoolExecutor(max_workers=2) as ex:
        contenders = list(
            ex.map(
                lambda i: call(
                    "purchase_order.confirm",
                    {"id": contended},
                    "confirm-with-key-" + str(i),
                    role="approver",
                )[0],
                range(2),
            )
        )
    assert sorted(r["state"] for r in contenders) == ["CONFIRMED", "FAILED"], contenders
    winner = next(i for i, r in enumerate(contenders) if r["ok"])
    assert contenders[winner]["result"]["origin"] == marker(
        "confirm-with-key-" + str(winner)
    )
    EVIDENCE["different_keys_same_confirmation"] = {
        "order_id": contended,
        "results": [r["state"] for r in contenders],
    }
    bad_lines = {**order_args, "lines": [{**order_args["lines"][0], "quantity": 0}]}
    for i in range(3):
        reject(
            "supplier.create",
            {"name": "forbidden"},
            "forbidden",
            f"reader-write-{i}",
            role="reader",
        )
        reject("purchase_order.confirm", {"id": oid}, "forbidden", f"buyer-confirm-{i}")
        reject(
            "purchase_order.create_draft",
            bad_lines,
            "BUSINESS_RULE",
            f"bad-quantity-{i}",
        )
        reject(
            "purchase_order.create_draft",
            {**order_args, "supplier_id": 2147483000},
            "NOT_FOUND",
            f"missing-supplier-{i}",
        )
        reject(
            "purchase_order.verify", {"id": oid, "expected_total": 10}, "BUSINESS_RULE"
        )
        reject(
            "attachment.verify",
            {"id": aid, "content_base64": "eA=="},
            "VERIFICATION_FAILED",
        )
        reject(
            "supplier.create", {"name": "field drift"}, "idempotency_conflict", "vendor"
        )
    reject(
        "supplier.create",
        {"name": "P1 impersonation"},
        "forbidden",
        "role-lie",
        role="reader",
        scope={"role": "buyer"},
    )
    reject(
        "attachment.upload",
        {**attachment_args, "content_base64": "invalid!"},
        "INVALID_ARGUMENT",
        "bad-attachment",
    )
    reject(
        "purchase_order.confirm",
        {"id": oid},
        "BUSINESS_RULE",
        "confirm-twice",
        role="approver",
    )
    EVIDENCE["negative_total"] = len(EVIDENCE["exceptions"])
    reader = official_login("reader")
    assert not reader("purchase.order", "has_access", [[], "write"])
    assert not reader("res.partner", "has_access", [[], "create"])
    try:
        reader("res.partner", "create", [{"name": "P1 Reader negative " + RUN}])
    except xmlrpc.client.Fault as failure:
        assert (
            "Access Denied" in failure.faultString
            or "not allowed" in failure.faultString
        )
    else:
        raise AssertionError("ERP unexpectedly allowed a reader write")
    EVIDENCE["native_role_checks"] = {
        "can_write_order": False,
        "can_create_partner": False,
        "actual_create_refused": True,
    }
    independent = official_login("approver")
    (order,) = independent(
        "purchase.order",
        "read",
        [[oid]],
        {
            "fields": [
                "id",
                "name",
                "state",
                "origin",
                "amount_total",
                "amount_tax",
                "amount_untaxed",
                "partner_id",
                "order_line",
            ]
        },
    )
    assert (
        order["origin"] == marker("main-confirm")
        and order["state"] == "purchase"
        and order["amount_total"] == 28.75
        and order["partner_id"][0] == supplier
    )
    (line,) = independent(
        "purchase.order.line",
        "read",
        [order["order_line"]],
        {"fields": ["product_id", "product_qty", "price_unit", "price_subtotal"]},
    )
    assert (
        line["product_id"][0],
        line["product_qty"],
        line["price_unit"],
        line["price_subtotal"],
    ) == (product, 2, 12.5, 25)
    (att,) = independent(
        "ir.attachment",
        "read",
        [[aid]],
        {"fields": ["datas", "res_id", "res_model", "file_size"]},
    )
    raw = base64.b64decode(att["datas"], validate=True)
    assert raw == DATA and att["res_model"] == "purchase.order" and att["res_id"] == oid
    EVIDENCE["official_verify"] = {
        "order": order,
        "line": line,
        "attachment_bytes": len(raw),
        "attachment_sha256": hashlib.sha256(raw).hexdigest(),
    }
    # Read-only SQL verifies exact one-row cardinality for each distinct external marker.
    spec = {
        "supplier.create": ("res_partner", "ref"),
        "product.create": ("product_product", "default_code"),
        "purchase_order.create_draft": ("purchase_order", "partner_ref"),
        "attachment.upload": ("ir_attachment", "description"),
    }
    sessions = ["BEGIN READ ONLY;", "SELECT current_setting('transaction_read_only');"]
    for t, key, pk in keys:
        tbl, col = spec[t]
        m = marker(key)
        sessions.append(
            f"SELECT count(*) || ':' || min(id) FROM {tbl} WHERE {col}='{m}';"
        )
    sessions.extend(
        [
            f"SELECT state || ':' || amount_total::text || ':' || partner_id::text FROM purchase_order WHERE id={int(oid)};",
            f"SELECT res_id::text || ':' || file_size::text || ':' || checksum FROM ir_attachment WHERE id={int(aid)};",
            "ROLLBACK;",
        ]
    )
    assert os.environ["DOCKER_HOST"] == "unix://" + str(LAB / "run/docker.sock")
    dbcmd = [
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
        "agentos_p1",
    ]
    answers = subprocess.check_output(
        dbcmd, input="\n".join(sessions), text=True
    ).splitlines()
    assert answers[0] == "on" and len(answers) == len(keys) + 3
    for row, (_, _, pk) in zip(answers[1:], keys):
        assert row == "1:" + str(pk), (row, pk)
    state, amount, vendor = answers[-2].split(":")
    assert state == "purchase" and float(amount) == 28.75 and int(vendor) == supplier
    assert answers[-1] == f"{oid}:{len(DATA)}:{hashlib.sha1(DATA).hexdigest()}"
    EVIDENCE["sql_readonly"] = {
        "transaction_read_only": True,
        "markers": [
            {"tool": t, "key_suffix": key, "id": pk, "count": 1} for t, key, pk in keys
        ],
        "order": {
            "id": oid,
            "state": state,
            "amount_total": float(amount),
            "vendor_id": supplier,
        },
        "attachment_sha1": hashlib.sha1(DATA).hexdigest(),
    }
    EVIDENCE["independent_created_records"] = len(keys)
    assert len(keys) >= 30 and len(EVIDENCE["normal"]) + len(many) >= 20
    save()
    print(
        "COMPLETE",
        {
            "normal": len(EVIDENCE["normal"]),
            "exception": len(EVIDENCE["exceptions"]),
            "unique_created": len(keys),
            "duplicate_groups": 10,
            "recovered_groups": 10,
        },
        flush=True,
    )


if __name__ == "__main__":
    try:
        run()
    finally:
        save()
