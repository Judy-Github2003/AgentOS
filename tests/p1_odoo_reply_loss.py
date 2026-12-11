#!/usr/bin/env python3
"""Test-only child-process fault at the Runtime/adapter response boundary."""

import json
import os
from pathlib import Path
import subprocess
import sys

request = sys.stdin.buffer.read(300001)
msg = json.loads(request)
adapter = (
    Path.home()
    / ".local/share/agentos-discovery-lab/p1-build/odoo/debug/agentos-p1-odoo"
)
if msg["tool"] == "erp.capabilities":
    sys.stdout.buffer.write(subprocess.check_output([adapter], input=request))
elif os.environ.get("P1_TEST_LOSS") == "before":
    sys.exit(75)
else:
    outcome = json.loads(subprocess.check_output([adapter], input=request))
    if not outcome["ok"]:
        sys.stdout.write(json.dumps(outcome))
    # A successful adapter completed its own ERP read-back, then lost its reply.
    # Runtime sees an empty pipe exactly as with termination at this boundary.
