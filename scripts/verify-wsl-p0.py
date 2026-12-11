#!/usr/bin/env python3
"""Run the local Fedora WSL2 P0 acceptance suite in two temporary desktops."""

import argparse
import json
import os
import shutil
import signal
import subprocess
import struct
import time
import sys
import tempfile
from datetime import datetime, timezone
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
INSTANCE_NAMES = ("p0-primary", "p0-isolation")


def execute(args, env, timeout=40, check=True):
    result = subprocess.run(
        args, cwd=ROOT, env=env, capture_output=True, text=True, timeout=timeout,
    )
    if result.stderr:
        print(result.stderr.rstrip(), file=sys.stderr)
    if check and result.returncode:
        raise RuntimeError(f"{' '.join(args)} exited {result.returncode}")
    return result


def desktop(command, instance, env):
    script = ROOT / "scripts" / f"desktop-{command}.sh"
    return execute(["bash", str(script), instance], env).stdout.strip()


def session_env(env, state):
    isolated = env.copy()
    for variable in ("WAYLAND_DISPLAY", "WAYLAND_SOCKET", "PULSE_SERVER"):
        isolated.pop(variable, None)
    isolated.update(DISPLAY=state["display"], XAUTHORITY=state["xauthority"])
    return isolated


def read_pid_stats(pid):
    try:
        fields = Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()
    except FileNotFoundError:
        return None
    return fields[19], int(fields[11]) + int(fields[12])


def read_pid_start(pid):
    stats = read_pid_stats(pid)
    return stats[0] if stats is not None else None


def process_snapshot(pids):
    rows = {}
    for name, pid in pids.items():
        stats = read_pid_stats(pid)
        if stats is None:
            raise RuntimeError(f"{name} PID {pid} exited before sampling")
        status = Path(f"/proc/{pid}/status").read_text().splitlines()
        rss = next(int(line.split()[1]) for line in status if line.startswith("VmRSS:"))
        starttime, cpu_ticks = stats
        rows[name] = {"pid": pid, "starttime": starttime, "rss_kib": rss, "cpu_ticks": cpu_ticks}
    return rows


def measure_idle(instances):
    initial = {
        row["pid"]: read_pid_stats(row["pid"])
        for rows in instances.values() for row in rows.values()
    }
    start = time.monotonic()
    time.sleep(2)
    elapsed = time.monotonic() - start
    frequency = os.sysconf("SC_CLK_TCK")
    for rows in instances.values():
        for row in rows.values():
            before = initial[row["pid"]]
            after = read_pid_stats(row["pid"])
            if not before or not after or before[0] != row["starttime"] or after[0] != before[0]:
                raise RuntimeError("An owned desktop process exited in the idle sample")
            row["idle_cpu_percent_of_one_core"] = round(
                (after[1] - before[1]) * 100 / frequency / elapsed, 2,
            )
    return round(elapsed, 3)


def write_json(path, value):
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def verify_displays(first, second, env):
    for key in ("display", "xauthority", "dbus_session_bus_address", "atspi_bus_address"):
        if not first.get(key) or first[key] == second[key]:
            raise RuntimeError(f"The desktops share or lack {key}")
    for state in (first, second):
        if state["display"] == os.environ.get("DISPLAY"):
            raise RuntimeError("The test would use the ambient display")
        visible = execute(["xdotool", "getdisplaygeometry"], session_env(env, state))
        if visible.stdout.strip() != "1280 800":
            raise RuntimeError("Unexpected virtual framebuffer dimensions")

    wrong_auth = {**session_env(env, first), "XAUTHORITY": second["xauthority"]}
    denied = subprocess.run(
        ["xdotool", "getdisplaygeometry"], env=wrong_auth, capture_output=True, timeout=8,
    )
    if denied.returncode == 0:
        raise RuntimeError("The first Xvfb accepted the second instance's authority cookie")

    return {
        "independent_display": True,
        "independent_xauthority": True,
        "wrong_cookie_denied": True,
        "independent_dbus_session": True,
        "independent_atspi_bus": True,
        "framebuffer": [1280, 800],
    }


def verify_failure_cleanup(observations, env):
    primary, secondary = INSTANCE_NAMES
    rows = observations[secondary]
    gtk = rows["gtk"]
    if read_pid_start(gtk["pid"]) != gtk["starttime"]:
        raise RuntimeError("The test application's PID changed before the failure check")
    os.kill(gtk["pid"], signal.SIGTERM)
    deadline = time.monotonic() + 12
    while any(read_pid_start(row["pid"]) == row["starttime"] for row in rows.values()):
        if time.monotonic() >= deadline:
            raise RuntimeError("A test instance retained a process after its app terminated")
        time.sleep(0.1)
    secondary_status = json.loads(desktop("status", secondary, env))
    primary_status = json.loads(desktop("status", primary, env))
    if secondary_status["running"] or not primary_status["running"]:
        raise RuntimeError("The failure escaped its disposable instance")
    return {
        "injected_failure": "SIGTERM sent to the verified GTK sample PID in the second instance",
        "second_instance_reclaimed": True,
        "primary_remained_running": True,
        "second_instance_phase": secondary_status["phase"],
    }


def run_suite(output_dir):
    runtime = Path(tempfile.mkdtemp(prefix="agentos-p0-check-"))
    env = {**os.environ, "AGENTOS_STATE_DIR": str(runtime)}
    started = []
    observations = {}
    cleanup_errors = []
    idle_interval_s = None
    completed = False

    try:
        manifests = []
        for instance in INSTANCE_NAMES:
            started.append(instance)
            state_path = Path(desktop("start", instance, env))
            if state_path.resolve() != runtime / instance / "session.json":
                raise RuntimeError("The supervisor returned a manifest outside its test instance")
            manifests.append(state_path)
            status = json.loads(desktop("status", instance, env))
            if not status["running"]:
                raise RuntimeError(f"{instance} did not reach ready")
            pids = {"supervisor": status["supervisor_pid"], **status["pids"]}
            observations[instance] = process_snapshot(pids)

        first, second = [json.loads(path.read_text()) for path in manifests]
        isolation = verify_displays(first, second, env)
        write_json(output_dir / "desktop-isolation.json", isolation)
        idle_interval_s = measure_idle(observations)

        smoke = execute(
            [sys.executable, str(ROOT / "tests" / "mcp_smoke.py"),
             "--state", str(manifests[0]), "--other-state", str(manifests[1]),
             "--output-dir", str(output_dir)],
            env, timeout=120,
        )
        if smoke.stdout:
            print(smoke.stdout.rstrip())

        benchmark = execute(
            [sys.executable, str(ROOT / "benchmarks" / "measure-p0.py"),
             "--state", str(manifests[0]), "--output", str(output_dir / "benchmark.json")],
            env, timeout=120,
        )
        if benchmark.stdout:
            print(benchmark.stdout.rstrip())

        screenshot_path = output_dir / "desktop-cli.png"
        execute(
            ["bash", str(ROOT / "scripts" / "desktop-screenshot.sh"),
             INSTANCE_NAMES[0], str(screenshot_path)],
            env,
        )
        image = screenshot_path.read_bytes()
        if image[:8] != b"\x89PNG\r\n\x1a\n" or struct.unpack("!II", image[16:24]) != (1280, 800):
            raise RuntimeError("The desktop command did not make the expected 1280x800 PNG")
        failure = verify_failure_cleanup(observations, env)
        write_json(output_dir / "desktop-failure-recovery.json", failure)
        completed = True
    finally:
        for instance in reversed(started):
            try:
                desktop("stop", instance, env)
            except (RuntimeError, subprocess.TimeoutExpired) as error:
                cleanup_errors.append(str(error))

        for instance, rows in observations.items():
            for name, row in rows.items():
                row["reclaimed"] = read_pid_start(row["pid"]) != row["starttime"]
                if not row["reclaimed"]:
                    cleanup_errors.append(f"{instance} {name} process {row['pid']} is still present")
        write_json(
            output_dir / "desktop-processes.json",
            {"instances": observations, "idle_interval_s": idle_interval_s, "cleanup_errors": cleanup_errors},
        )
        if cleanup_errors:
            print(f"Runtime retained for diagnosis: {runtime}", file=sys.stderr)
            raise RuntimeError("Desktop cleanup failed: " + "; ".join(cleanup_errors))
        if completed:
            shutil.rmtree(runtime)
        else:
            print(f"Runtime retained for diagnosis: {runtime}", file=sys.stderr)


def interrupted(_signum, _frame):
    raise KeyboardInterrupt


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output-dir", type=Path)
    args = parser.parse_args()
    stamp = datetime.now(timezone.utc).strftime("%Y%m%d-%H%M%SZ")
    output_dir = (args.output_dir or ROOT / ".local" / f"p0-{stamp}").resolve()
    output_dir.mkdir(parents=True, exist_ok=True)
    if any(output_dir.iterdir()):
        parser.error("the evidence directory must be empty")
    signal.signal(signal.SIGTERM, interrupted)
    print(f"P0 evidence directory: {output_dir}", flush=True)
    run_suite(output_dir)
    print("Local Fedora WSL2 AgentOS P0 acceptance passed.")


if __name__ == "__main__":
    main()
