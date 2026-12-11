"""Verify one explicit stop/start of the private P1 Compose project and ledger recovery."""

import argparse
import datetime as dt
import json
import os
from pathlib import Path
import subprocess

LAB = Path.home() / ".local/share/agentos-discovery-lab"
REPO = Path(__file__).resolve().parents[1]
SCRIPTS = REPO / "adapters/odoo-p1/lab"
SERVICES = ["agentos-p1-odoo-odoo-1", "agentos-p1-odoo-db-1"]


def service_times():
    raw = subprocess.check_output(
        ["docker", "inspect", "--format", "{{.State.StartedAt}}", *SERVICES], text=True
    )
    return dict(zip(SERVICES, raw.splitlines(), strict=True))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument(
        "--restart",
        action="store_true",
        required=True,
        help="stop and restart this P1 Compose project, retaining its named volumes",
    )
    parser.add_argument(
        "state", type=Path, help="private directory of a completed Odoo acceptance run"
    )
    args = parser.parse_args()
    state = args.state.resolve(strict=True)
    if state.parent != LAB / "p1-odoo" or not state.name.startswith("odoo-acceptance-"):
        parser.error("expected a P1 Odoo acceptance state directory")
    assert os.environ["DOCKER_HOST"] == "unix://" + str(LAB / "run/docker.sock")
    suite = json.loads((state / "receipt.json").read_text())
    assert suite["independent_created_records"] >= 30
    env = {
        **os.environ,
        "AGENTOS_P1_ENROLLMENT": "1",
        "AGENTOS_P1_STATE": str(state),
        "AGENTOS_P1_INSTANCE": "odoo-p1",
        "AGENTOS_P1_ROLE": "buyer",
        "AGENTOS_P1_ADAPTER": str(LAB / "p1-build/odoo/debug/agentos-p1-odoo"),
    }
    runtime = LAB / "p1-build/runtime/debug/agentos-business-runtime"

    def call(tool, arguments):
        request = {"tool": tool, "arguments": arguments, "context": {}}
        proc = subprocess.run(
            [runtime, "--jsonl"],
            env=env,
            check=True,
            text=True,
            capture_output=True,
            input=json.dumps(request) + "\n",
            timeout=40,
        )
        result = json.loads(proc.stdout)
        assert result["ok"], result
        return result["result"]

    def facts():
        saved = suite["official_verify"]["order"]
        row = call(
            "purchase_order.verify",
            {
                "id": saved["id"],
                "expected_total": saved["amount_total"],
                "expected_state": saved["state"],
            },
        )
        op = call("operation.status", {"operation_id": suite["run"] + "-main-draft"})
        assert op["state"] == "CONFIRMED" and row["name"] == saved["name"]
        return {
            "order_id": row["id"],
            "number": row["name"],
            "state": row["state"],
            "amount": row["amount_total"],
            "origin": row["origin"],
            "operation_state": op["state"],
        }

    original = facts()
    started = service_times()
    subprocess.run(["bash", SCRIPTS / "stop.sh"], check=True)
    subprocess.run(["bash", SCRIPTS / "setup.sh"], check=True)
    restored = facts()
    restarted = service_times()
    assert original == restored and all(started[x] != restarted[x] for x in SERVICES)
    receipt = {
        "utc": dt.datetime.now(dt.timezone.utc).isoformat(),
        "started_at_before": started,
        "started_at_after": restarted,
        "before": original,
        "after": restored,
    }
    path = state / "restart.json"
    path.write_text(json.dumps(receipt, indent=2) + "\n")
    print("Recovered same Odoo record and operation state", path)


if __name__ == "__main__":
    main()
