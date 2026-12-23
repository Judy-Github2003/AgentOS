"""Programmatic client for the AgentOS 0.2 Debian workflow entry points."""
import time

from . import Client

_TERMINAL = {"SUCCEEDED", "FAILED", "UNKNOWN", "CANCELLED"}


class PilotClient(Client):
    """The server owns role binding, operation keys, and ERP writes."""

    def capabilities(self):
        return self.call("acp.list")

    def start(self, instance_id, idempotency_key, purchase_input):
        return self.call("task.start", {
            "workflow": "purchase-order-create",
            "instance_id": instance_id,
            "idempotency_key": idempotency_key,
            "input": purchase_input,
        })

    def status(self, task_id):
        return self.call("task.status", {"task_id": task_id})

    def events(self, task_id):
        return self.call("task.events", {"task_id": task_id})

    def cancel(self, task_id):
        return self.call("task.cancel", {"task_id": task_id})

    def reconcile(self, task_id):
        return self.call("operation.reconcile", {"task_id": task_id})

    def wait(self, task_id, *, timeout=45, poll_interval=0.3):
        if timeout < 0 or not 0.05 <= poll_interval <= 10:
            raise ValueError("Set timeout >= 0 and poll_interval in [0.05, 10] seconds")
        deadline = time.monotonic() + timeout
        while True:
            row = self.status(task_id)
            if row["state"] in _TERMINAL:
                return row
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise TimeoutError(f"Task {task_id} remains {row['state']}")
            time.sleep(min(remaining, poll_interval))
