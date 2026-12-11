"""Thirty fresh single-submission writes, independently verified in the ERP and SQL."""

import datetime as dt
import json
import math
import os
import statistics
import subprocess

from p1_odoo_acceptance import LAB, RUN, STATE, call, marker, official_login


def main():
    reader = official_login("reader")
    cases = []
    postgres_checks = []

    def create(tool, args, suffix, model, table, field):
        result, ms = call(tool, args, suffix)
        assert result["ok"] and result["state"] == "CONFIRMED", result
        pk = result["result"]["id"]
        key = marker(suffix)
        rows = reader(
            model,
            "search_read",
            [[[field, "=", key]]],
            {"fields": ["id", field], "limit": 2},
        )
        assert len(rows) == 1 and rows[0]["id"] == pk and rows[0][field] == key
        postgres_checks.append(
            f"SELECT count(*) || ':' || min(id) FROM {table} WHERE {field}='{key}';"
        )
        cases.append(
            {
                "tool": tool,
                "operation_id": result["operation_id"],
                "id": pk,
                "api_matching_records": len(rows),
                "elapsed_ms": round(ms, 3),
            }
        )
        return pk

    for i in range(10):
        scope = f"{RUN}-{i}"
        vendor = create(
            "supplier.create",
            {"name": "P1 solo vendor " + scope},
            "sup-" + str(i),
            "res.partner",
            "res_partner",
            "ref",
        )
        product = create(
            "product.create",
            {"name": "P1 solo product " + scope},
            "sku-" + str(i),
            "product.product",
            "product_product",
            "default_code",
        )
        order = create(
            "purchase_order.create_draft",
            {
                "supplier_id": vendor,
                "lines": [
                    {
                        "product_id": product,
                        "quantity": 2,
                        "unit_price": 12.50,
                        "tax_rate": 15,
                    }
                ],
            },
            "po-" + str(i),
            "purchase.order",
            "purchase_order",
            "partner_ref",
        )
        (row,) = reader(
            "purchase.order",
            "read",
            [[order]],
            {"fields": ["partner_id", "amount_total", "state", "order_line"]},
        )
        (line,) = reader(
            "purchase.order.line",
            "read",
            [row["order_line"]],
            {"fields": ["product_id", "product_qty", "price_unit"]},
        )
        assert (
            row["partner_id"][0] == vendor
            and row["state"] == "draft"
            and row["amount_total"] == 28.75
        )
        assert (line["product_id"][0], line["product_qty"], line["price_unit"]) == (
            product,
            2,
            12.50,
        )

    assert len(cases) == 30 and len({c["operation_id"] for c in cases}) == 30
    assert os.environ["DOCKER_HOST"] == "unix://" + str(LAB / "run/docker.sock")
    command = [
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
    statements = [
        "BEGIN READ ONLY;",
        "SELECT current_setting('transaction_read_only');",
        *postgres_checks,
        "ROLLBACK;",
    ]
    lines = subprocess.check_output(
        command, input="\n".join(statements), text=True
    ).splitlines()
    assert len(lines) == 31 and lines[0] == "on"
    for case, line in zip(cases, lines[1:], strict=True):
        assert line == "1:" + str(case["id"])
        case["sql_matching_records"] = int(line.split(":")[0])

    timings = sorted(c["elapsed_ms"] for c in cases)
    receipt = {
        "utc": dt.datetime.now(dt.timezone.utc).isoformat(),
        "run": RUN,
        "instance": "odoo-p1",
        "single_submissions": 30,
        "retries": 0,
        "unique_operation_keys": 30,
        "sql_transaction_read_only": True,
        "unique_result_count_per_key": 1,
        "drafts_with_matching_supplier_product_state_total_and_line": 10,
        "p50_ms": statistics.median(timings),
        "p95_ms": timings[math.ceil(len(timings) * 0.95) - 1],
        "timing_scope": "Fresh JSONL runtime process per write, before independent API and SQL verification.",
        "cases": cases,
    }
    path = STATE / "independent-writes.json"
    path.write_text(json.dumps(receipt, indent=2) + "\n")
    print("Verified 30 independent single submissions", path)


if __name__ == "__main__":
    main()
