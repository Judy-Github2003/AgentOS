"""Verify Frida against the short-lived Python process created by this script."""

import json
import subprocess
import sys
import time

import frida


def main():
    child = subprocess.Popen(
        [sys.executable, "-I", "-c", "import time; print('fixture-ready', flush=True); time.sleep(30)"],
        stdout=subprocess.PIPE,
        text=True,
    )
    started_at = time.monotonic()
    session = None
    observed = []
    try:
        if child.stdout.readline().strip() != "fixture-ready":
            raise RuntimeError("Owned process did not acknowledge startup")
        session = frida.attach(child.pid)
        script = session.create_script("send({ status: 'fixture-attached' });")
        script.on("message", lambda message, _data: observed.append(message))
        script.load()
        deadline = time.monotonic() + 5
        while not observed and time.monotonic() < deadline:
            time.sleep(0.05)
        passed = bool(observed and observed[0].get("payload", {}).get("status") == "fixture-attached")
        elapsed = round((time.monotonic() - started_at) * 1000)
    finally:
        try:
            if session:
                session.detach()
        finally:
            if child.poll() is None:
                child.terminate()
            child.wait(timeout=5)
    result = {
        "fridaVersion": frida.__version__,
        "target": "owned Python fixture",
        "fixturePid": child.pid,
        "observed": observed,
        "passed": passed,
        "elapsedMilliseconds": elapsed,
        "cleanup": {"sessionDetached": session is not None, "fixtureExited": child.poll() is not None},
    }
    print(json.dumps(result, ensure_ascii=False))
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
