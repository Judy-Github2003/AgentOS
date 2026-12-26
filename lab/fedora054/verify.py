"""Real Fedora CalDAV trial. Run as an unprivileged account in a dedicated directory."""
import argparse
import asyncio
import ctypes
import datetime
import hashlib
import importlib.metadata
import json
import os
from pathlib import Path
import platform
import secrets
import socket
import struct
import subprocess
import sys
import tempfile
import time

from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client
from calendar_mcp import dav

CALENDAR = b'''<?xml version="1.0" encoding="utf-8"?>
<C:mkcalendar xmlns:C="urn:ietf:params:xml:ns:caldav" xmlns:D="DAV:"><D:set>
<D:prop><D:displayname>Lab Visits</D:displayname></D:prop></D:set></C:mkcalendar>'''
IN_MOVED_TO = 0x80
IN_CLOSE_WRITE = 0x08
IN_CREATE = 0x100
IN_DELETE = 0x200
IN_Q_OVERFLOW = 0x4000
SIGNALS = {IN_MOVED_TO: "IN_MOVED_TO", IN_CLOSE_WRITE: "IN_CLOSE_WRITE",
           IN_CREATE: "IN_CREATE", IN_DELETE: "IN_DELETE"}


def check(condition, description):
    if not condition:
        raise RuntimeError(description)


def read_ledger(folder, uid, title, day):
    # Separate from HTTP and the MCP parser. Only one fresh ICS is allowed.
    files = list(folder.glob("*.ics"))
    check(len(files) == 1, "unexpected ledger size")
    file = files[0]
    check(not file.is_symlink() and file.name == uid + ".ics", "ledger path")
    raw = file.read_bytes()
    lines = raw.decode("utf-8").splitlines()
    for expected in ("BEGIN:VEVENT", "END:VEVENT", "UID:" + uid,
                     "SUMMARY:" + title, "DTSTART;VALUE=DATE:" + day):
        check(lines.count(expected) == 1, "ledger mismatch: " + expected)
    return dict(filename=file.name, sha256=hashlib.sha256(raw).hexdigest(),
                records=1, uid=uid, title=title, day=day)


class Inotify:
    def __init__(self, folder):
        c = ctypes.CDLL(None, use_errno=True)
        self.fd = c.inotify_init1(os.O_NONBLOCK | os.O_CLOEXEC)
        if self.fd < 0:
            raise OSError(ctypes.get_errno(), "inotify_init1")
        self.wd = c.inotify_add_watch(self.fd, os.fsencode(folder), sum(SIGNALS))
        if self.wd < 0:
            os.close(self.fd)
            raise OSError(ctypes.get_errno(), "inotify_add_watch")

    def collect(self, wanted):
        result = []
        while True:
            try:
                data = os.read(self.fd, 65536)
            except BlockingIOError:
                return result
            i = 0
            while i < len(data):
                wd, mask, cookie, size = struct.unpack_from("iIII", data, i)
                i += 16
                name = data[i:i+size].partition(b"\0")[0].decode()
                i += size
                check(not mask & IN_Q_OVERFLOW, "kernel event queue overflow")
                if wd != self.wd or name != wanted:
                    continue
                result.append(dict(name=name, mask=mask, cookie=cookie,
                                   flags=[s for k, s in SIGNALS.items() if k & mask]))


def io_counters(child):
    check(child.poll() is None, "dedicated Radicale service unavailable")
    rows = Path(f"/proc/{child.pid}/io").read_text().splitlines()
    return {line.split(":")[0]: int(line.split(":")[1]) for line in rows
            if line.split(":")[0] in ("syscr", "syscw", "write_bytes", "wchar")}


def start(exe, config, port, log):
    child = subprocess.Popen([exe, "--config", str(config)], stdout=log, stderr=log)
    try:
        for _ in range(100):
            check(child.poll() is None, "Radicale launch failed")
            try:
                with socket.create_connection(("127.0.0.1", port), timeout=.2):
                    time.sleep(.1)
                    check(child.poll() is None, "unexpected port owner")
                    return child
            except OSError:
                time.sleep(.1)
        raise RuntimeError("start timeout")
    except BaseException:
        stop(child)
        raise


def stop(child):
    if child and child.poll() is None:
        child.terminate()
        try:
            child.wait(timeout=6)
        except subprocess.TimeoutExpired:
            child.kill()
            child.wait(timeout=3)


async def run(exe, here, dest):
    log = (here / "radicale.log").open("a")
    uid = "visit-" + secrets.token_hex(5)
    title = "Equipment handover"
    day = "2027-02-08"
    normalized = day.replace("-", "")
    operation = "fedora-" + secrets.token_hex(5)
    key = "rq-" + secrets.token_hex(6)
    events = []
    event_file = dest / "events.jsonl"

    def event(source, kind, value):
        events.append(dict(operation=operation, request=key, source=source,
                           kind=kind, entity=uid, value=value))

    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        port = s.getsockname()[1]
    secret = secrets.token_urlsafe(32)
    creds = here / "users"
    subprocess.run(["htpasswd", "-i", "-c", "-5", str(creds), "aos054"],
                   input=(secret + "\n").encode(), check=True, capture_output=True)
    ledger = here / "storage"
    config = here / "config"
    config.write_text(f"""[server]
hosts = 127.0.0.1:{port}
[auth]
type = htpasswd
htpasswd_filename = {creds}
htpasswd_encryption = autodetect
[storage]
filesystem_folder = {ledger}
[rights]
type = owner_only
""")
    journal = here / "journal"
    journal.mkdir()
    params = {"AOS_DAV_PORT": str(port), "AOS_DAV_SECRET": secret,
              "AOS_DAV_JOURNAL": str(journal)}
    details = dict(operation=operation, request=key, uid=uid, calendar="visits",
                   target="Radicale", transport="MCP stdio + local CalDAV",
                   mcp=importlib.metadata.version("mcp"),
                   os=platform.freedesktop_os_release().get("PRETTY_NAME"),
                   kernel=platform.release(), python=platform.python_version(),
                   timestamp=datetime.datetime.now(datetime.UTC).isoformat(),
                   systemSignals={"inotify": "dedicated UID.ics basename, private directory",
                                  "procfs": "only Radicale child IO counters",
                                  "bpfEnabledForUnprivileged":
                                  Path("/proc/sys/kernel/unprivileged_bpf_disabled").read_text().strip() == "0"},
                   calls=[], status="INCOMPLETE")
    child, watch = None, None
    try:
        child = start(exe, config, port, log)
        os.environ.update(params)
        try:
            code, _ = dav("MKCALENDAR", "", CALENDAR, {"Content-Type": "application/xml"})
        finally:
            for name in params:
                os.environ.pop(name)
        details["calendarCreated"] = code
        check(code == 201, f"MKCALENDAR {code}")
        folder = ledger / "collection-root" / "aos054" / "visits"
        check(folder.is_dir() and not list(folder.glob("*.ics")), "unexpected initial calendar")
        watch = Inotify(folder)
        server = StdioServerParameters(command=sys.executable,
                                       args=[str(Path(__file__).with_name("calendar_mcp.py"))],
                                       env=params)
        async with stdio_client(server) as (reader, writer), ClientSession(reader, writer) as session:
            init = await session.initialize()
            details["server"] = init.serverInfo.name
            details["tools"] = [t.name for t in (await session.list_tools()).tools]
            check(set(details["tools"]) == {"calendar_schedule", "calendar_read"}, "tools/list")

            async def call(tool, args, expected):
                proc = io_counters(child)
                result = await session.call_tool(tool, args)
                check(not result.isError, "MCP tool returned an error")
                response = result.structuredContent
                after = io_counters(child)
                signals = watch.collect(uid + ".ics")
                details["calls"].append(dict(tool=tool, arguments=args, reply=response, inotify=signals,
                                             procIO={n: after[n]-proc[n] for n in after}))
                check(response["status"] == expected, "unexpected " + str(response))
                return response, signals

            spec = dict(operation=operation, key=uid, title=title, day=day)
            _, signals = await call("calendar_read", dict(key=uid), "ABSENT")
            check(not signals, "initial read triggered a target write")
            _, signals = await call("calendar_schedule", spec, "PREVIEW")
            check(not signals, "preview triggered a target write")
            value = title + " " + normalized
            event("api", "intent", value)
            args = dict(spec, execute=True)
            out, signals = await call("calendar_schedule", args, "ACK")
            check(out["sent"] and out["code"] == 201, "no creation")
            event("api", "effect", value)
            check(any(row["mask"] & (IN_MOVED_TO | IN_CLOSE_WRITE) for row in signals),
                  "no inotify commit signal")
            event("kernel", "signal", ",".join(flag for row in signals for flag in row["flags"]))
            read, _ = await call("calendar_read", dict(key=uid), "ACK")
            check(read["title"] == title and read["day"] == normalized and read["key"] == uid, "readback")
            event("api", "readback", read["title"] + " " + read["day"])
            details["ledger"] = read_ledger(folder, uid, title, normalized)
            event("ledger", "verify", details["ledger"]["title"] + " " + details["ledger"]["day"])
            repeat, signals = await call("calendar_schedule", args, "ACK")
            check(repeat["duplicate"] and not repeat["sent"] and not signals, "duplicate submitted")
            _, signals = await call("calendar_schedule", dict(args, title="Changed"), "CONFLICT")
            check(not signals, "conflict submitted")
            # New operation, same existing resource, different content. Server must refuse replacement.
            refused, signals = await call("calendar_schedule", dict(args, operation=operation+"-collision",
                                                                     title="Another visit"), "REJECTED")
            check(refused["code"] == 412 and not signals, "overwrite not rejected")
            uncertain = operation + "-interrupted"
            (journal / (uncertain + ".json")).write_text(json.dumps(
                dict(intent=[uid, title, day], status="UNKNOWN")))
            prior, signals = await call("calendar_schedule", dict(args, operation=uncertain), "UNKNOWN")
            check(prior["duplicate"] and not prior["sent"] and not signals, "retried UNKNOWN")
            stop(child)
            child = start(exe, config, port, log)
            read, _ = await call("calendar_read", dict(key=uid), "ACK")
            check(read["title"] == title and read["day"] == normalized, "restart mismatch")
            stop(child)
            details["afterRestart"] = read_ledger(folder, uid, title, normalized)
            check(details["afterRestart"] == details["ledger"], "persisted content changed")
        details["status"] = "PASS"
    finally:
        stop(child)
        if watch:
            os.close(watch.fd)
        log.close()
        details["stopped"] = bool(child and child.poll() is not None)
        details["radicale"] = subprocess.run([exe, "--version"], capture_output=True,
                                              text=True, timeout=10).stdout.strip()
        (dest / "caldav.json").write_text(json.dumps(details, indent=2) + "\n")
        if details["status"] == "PASS" and details["stopped"]:
            event_file.write_text("".join(json.dumps(row) + "\n" for row in events))
            print("PASS: CalDAV via MCP, inotify and independent file receipt, restart and controls")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--radicale", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    if os.getuid() == 0:
        raise SystemExit("Use an unprivileged account")
    os.umask(0o077)
    args.out.mkdir()
    private = Path(tempfile.mkdtemp(prefix="radicale054-", dir=Path.cwd()))
    asyncio.run(run(args.radicale.resolve(strict=True), private, args.out))
