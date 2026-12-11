"""Start and supervise an isolated, local-only X11 desktop."""

import argparse
import ast
from contextlib import contextmanager
import fcntl
import json
import os
from pathlib import Path
import re
import secrets
import signal
import subprocess
import sys
import tempfile
import time
from urllib.parse import quote


REPO = Path(__file__).resolve().parent.parent
WIDTH = 1280
HEIGHT = 800
START_TIMEOUT = 30
STOP_TIMEOUT = 8
CHECK_INTERVAL = 0.1
ID_PATTERN = re.compile(r"[A-Za-z0-9][A-Za-z0-9_.-]{0,47}")
AT_SPI_LAUNCHER = "/usr/libexec/at-spi-bus-launcher"


class DesktopError(RuntimeError):
    pass


def instance_path(instance):
    if not ID_PATTERN.fullmatch(instance):
        raise DesktopError("instance must contain 1–48 letters, digits, dots, underscores or hyphens")
    user_runtime = Path("/run/user") / str(os.getuid())
    default_root = user_runtime / "agentos" if user_runtime.is_dir() else Path(f"/tmp/agentos-{os.getuid()}")
    root = Path(os.environ.get("AGENTOS_STATE_DIR", default_root)).expanduser().resolve()
    return root / instance


def ensure_private_directory(path):
    path.mkdir(mode=0o700, parents=True, exist_ok=True)
    state = path.lstat()
    if path.is_symlink() or not path.is_dir() or state.st_uid != os.getuid() or state.st_mode & 0o077:
        raise DesktopError(f"state directory must be owned by the current user and private: {path}")


@contextmanager
def lifecycle_lock(instance_dir):
    ensure_private_directory(instance_dir.parent)
    ensure_private_directory(instance_dir)
    descriptor = os.open(instance_dir / "lifecycle.lock", os.O_CREAT | os.O_RDWR | os.O_NOFOLLOW, 0o600)
    with os.fdopen(descriptor, "r+") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        yield


def manifest_for(instance_dir):
    return instance_dir / "session.json"


def load_manifest(instance_dir):
    try:
        return json.loads(manifest_for(instance_dir).read_text(encoding="utf-8"))
    except FileNotFoundError:
        return None


def write_manifest(instance_dir, manifest):
    path = manifest_for(instance_dir)
    with tempfile.NamedTemporaryFile(
        dir=instance_dir, mode="w", encoding="utf-8", prefix=".manifest-", delete=False
    ) as temporary:
        json.dump(manifest, temporary, ensure_ascii=False, indent=2)
        temporary.write("\n")
    os.replace(temporary.name, path)


def process_identity(pid):
    """Return a live Linux process's group and start time, accounting for PID reuse."""
    try:
        fields = Path(f"/proc/{pid}/stat").read_text().rsplit(") ", 1)[1].split()
        if fields[0] not in {"Z", "X"}:
            return int(fields[2]), int(fields[19])
    except (FileNotFoundError, ProcessLookupError, IndexError):
        pass
    return None


def supervised_live(manifest):
    group = manifest["supervisor_pid"]
    return {
        name: pid
        for name, pid in manifest["pids"].items()
        if process_identity(pid) == (group, manifest["process_start_ticks"][name])
    }


def group_members(group):
    members = []
    for path in Path("/proc").iterdir():
        if path.name.isdecimal():
            pid = int(path.name)
            identity = process_identity(pid)
            if identity and identity[0] == group:
                members.append((pid, identity))
    return members


def wait_until(check, deadline):
    while time.monotonic() < deadline:
        result = check()
        if result:
            return result
        time.sleep(CHECK_INTERVAL)
    return None


def child_environment(runtime, display, xauthority, session_bus):
    inherited_session = {
        "DISPLAY",
        "WAYLAND_DISPLAY",
        "WAYLAND_SOCKET",
        "XAUTHORITY",
        "XDG_RUNTIME_DIR",
        "DBUS_SESSION_BUS_ADDRESS",
        "DBUS_STARTER_ADDRESS",
        "DBUS_STARTER_BUS_TYPE",
        "AT_SPI_BUS",
        "AT_SPI_BUS_ADDRESS",
        "NO_AT_BRIDGE",
        "GTK_A11Y",
        "GTK_MODULES",
        "SESSION_MANAGER",
        "DESKTOP_STARTUP_ID",
    }
    environment = {key: value for key, value in os.environ.items() if key not in inherited_session}
    environment.update(
        DISPLAY=display,
        XAUTHORITY=str(xauthority),
        XDG_RUNTIME_DIR=str(runtime),
        XDG_SESSION_TYPE="x11",
        DBUS_SESSION_BUS_ADDRESS=session_bus,
        GDK_BACKEND="x11",
        GSETTINGS_BACKEND="memory",
        QT_QPA_PLATFORM="xcb",
    )
    return environment


def run_probe(command, environment):
    try:
        result = subprocess.run(
            command, env=environment, capture_output=True, text=True, timeout=2, check=False
        )
        return result.stdout.strip() if result.returncode == 0 else None
    except subprocess.TimeoutExpired:
        return None


def dbus_call(address, destination, object_path, method, *arguments, environment):
    return run_probe(
        [
            "gdbus", "call", "--address", address, "--dest", destination,
            "--object-path", object_path, "--method", method, "--timeout", "1", *arguments,
        ],
        environment,
    )


def bus_id(address, environment):
    return dbus_call(
        address, "org.freedesktop.DBus", "/org/freedesktop/DBus",
        "org.freedesktop.DBus.GetId", environment=environment,
    )


class Supervisor:
    def __init__(self, instance_dir, session_dir):
        self.instance_dir = instance_dir
        self.session_dir = session_dir
        self.children = {}
        self.interrupted = False
        self.deadline = time.monotonic() + START_TIMEOUT
        self.manifest = {
            "instance_id": instance_dir.name,
            "session_dir": str(session_dir),
            "runtime_dir": str(session_dir / "run"),
            "event_db": str(session_dir / "events.sqlite3"),
            "display": None,
            "xauthority": str(session_dir / "Xauthority"),
            "dbus_session_bus_address": None,
            "atspi_bus_address": None,
            "width": WIDTH,
            "height": HEIGHT,
            "phase": "starting",
            "running": False,
            "supervisor_pid": os.getpid(),
            "pids": {},
            "process_start_ticks": {},
            "error": None,
        }

    def update(self):
        write_manifest(self.instance_dir, self.manifest)

    def record(self, name, pid):
        identity = process_identity(pid)
        if not identity or identity[0] != os.getpid():
            raise DesktopError(f"{name} exited before it could be supervised")
        self.manifest["pids"][name] = pid
        self.manifest["process_start_ticks"][name] = identity[1]
        self.update()

    def spawn(self, name, arguments, environment):
        with (self.session_dir / f"{name}.log").open("ab") as log:
            child = subprocess.Popen(
                arguments, env=environment, cwd=REPO, stdin=subprocess.DEVNULL,
                stdout=log, stderr=subprocess.STDOUT,
            )
        self.children[name] = child
        self.record(name, child.pid)
        return child

    def check_children(self):
        if self.interrupted:
            raise InterruptedError("stop requested")
        for name, child in self.children.items():
            exit_code = child.poll()
            if exit_code is not None:
                raise DesktopError(f"{name} exited with status {exit_code}; see {self.session_dir / (name + '.log')}")

    def ready(self, check, what):
        def checked():
            self.check_children()
            return check()

        result = wait_until(checked, self.deadline)
        if result is None:
            raise DesktopError(f"timed out waiting for {what}; see {self.session_dir}")
        return result

    def start_x11(self, runtime, xauthority, session_bus):
        xauthority.touch(mode=0o600, exist_ok=False)
        for number in secrets.SystemRandom().sample(range(100, 900), 12):
            if self.interrupted:
                raise InterruptedError("stop requested")
            if Path(f"/tmp/.X{number}-lock").exists() or Path(f"/tmp/.X11-unix/X{number}").exists():
                continue
            display = f":{number}"
            environment = child_environment(runtime, display, xauthority, session_bus)
            subprocess.run(
                ["xauth", "-q", "-f", str(xauthority)],
                input=f"add {display} MIT-MAGIC-COOKIE-1 {secrets.token_hex(16)}\n",
                text=True, env=environment, timeout=4, check=True,
            )
            self.manifest["display"] = display
            try:
                self.spawn(
                    "xvfb",
                    [
                        "Xvfb", display, "-screen", "0", f"{WIDTH}x{HEIGHT}x24",
                        "-nolisten", "tcp", "-auth", str(xauthority), "-noreset",
                    ],
                    environment,
                )
                self.ready(
                    lambda: run_probe(["xdotool", "getdisplaygeometry"], environment) == f"{WIDTH} {HEIGHT}",
                    "authenticated Xvfb",
                )
                return environment
            except DesktopError:
                # A different process can win the display reservation between the
                # path check and Xvfb's own lock. Only retry a failed collision.
                log = (self.session_dir / "xvfb.log").read_text(errors="replace")
                child = self.children["xvfb"]
                if child.poll() is None or f"Server is already active for display {number}" not in log:
                    raise
                del self.children["xvfb"]
                self.manifest["pids"].pop("xvfb", None)
                self.manifest["process_start_ticks"].pop("xvfb", None)
        raise DesktopError("could not reserve an unused X display")

    def run(self):
        self.record("supervisor", os.getpid())
        runtime = Path(self.manifest["runtime_dir"])
        ensure_private_directory(runtime)
        socket_path = self.session_dir / "session-bus"
        if len(os.fsencode(runtime / "at-spi" / "bus_899")) >= 108:
            raise DesktopError("state directory is too long for Linux Unix sockets; use a shorter AGENTOS_STATE_DIR")
        session_bus = "unix:path=" + quote(str(socket_path), safe="/")
        self.manifest["dbus_session_bus_address"] = session_bus
        environment = self.start_x11(runtime, Path(self.manifest["xauthority"]), session_bus)
        self.spawn(
            "dbus", ["dbus-daemon", "--session", "--nofork", "--nopidfile", f"--address={session_bus}"],
            environment,
        )
        self.ready(lambda: bus_id(session_bus, environment), "the private D-Bus session")
        self.spawn("atspi_launcher", [AT_SPI_LAUNCHER, "--launch-immediately"], environment)
        self.ready(
            lambda: dbus_call(
                session_bus, "org.freedesktop.DBus", "/org/freedesktop/DBus",
                "org.freedesktop.DBus.NameHasOwner", "org.a11y.Bus", environment=environment,
            ) == "(true,)",
            "the private org.a11y.Bus service",
        )
        self.ready(
            lambda: dbus_call(
                session_bus, "org.a11y.Bus", "/org/a11y/bus", "org.freedesktop.DBus.Properties.Set",
                "org.a11y.Status", "IsEnabled", "<true>", environment=environment,
            ),
            "the private accessibility setting",
        )
        response = self.ready(
            lambda: dbus_call(
                session_bus, "org.a11y.Bus", "/org/a11y/bus", "org.a11y.Bus.GetAddress",
                environment=environment,
            ),
            "the AT-SPI bus address",
        )
        atspi_bus = ast.literal_eval(response)[0]
        if not atspi_bus.startswith("unix:") or atspi_bus == session_bus:
            raise DesktopError("AT-SPI did not provide a separate local Unix bus")
        environment["AT_SPI_BUS_ADDRESS"] = atspi_bus
        self.manifest["atspi_bus_address"] = atspi_bus
        self.update()
        self.ready(lambda: bus_id(atspi_bus, environment), "the private AT-SPI bus")

        self.spawn("openbox", ["openbox"], environment)
        self.ready(
            lambda: run_probe(["xdotool", "get_desktop"], environment) == "0",
            "the Openbox window manager",
        )
        self.spawn("gtk", [sys.executable, str(REPO / "adapters" / "gtk_sample.py")], environment)
        self.spawn(
            "observer",
            [
                sys.executable, str(REPO / "observer" / "atspi_events.py"),
                "--state", str(manifest_for(self.instance_dir)),
            ],
            environment,
        )
        marker = Path(self.manifest["event_db"] + ".ready")
        self.ready(marker.is_file, "the AT-SPI observer and GTK window")
        self.manifest["phase"] = "running"
        self.manifest["running"] = True
        self.update()
        while True:
            self.check_children()
            time.sleep(CHECK_INTERVAL)

    def clean_up(self):
        signal.signal(signal.SIGTERM, signal.SIG_IGN)
        signal.signal(signal.SIGINT, signal.SIG_IGN)
        group = os.getpid()
        os.killpg(group, signal.SIGTERM)
        deadline = time.monotonic() + 3
        while time.monotonic() < deadline:
            for child in self.children.values():
                child.poll()
            if not any(pid != group for pid, _ in group_members(group)):
                break
            time.sleep(CHECK_INTERVAL)
        for pid, identity in group_members(group):
            if pid != group and process_identity(pid) == identity:
                try:
                    os.kill(pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
        for child in self.children.values():
            try:
                child.wait(timeout=1)
            except subprocess.TimeoutExpired:
                pass


def supervise(instance_dir, session_dir):
    if os.getpid() != os.getpgrp():
        raise DesktopError("the supervisor requires a dedicated process group")
    supervisor = Supervisor(instance_dir, session_dir)

    def request_stop(_signal, _frame):
        supervisor.interrupted = True

    signal.signal(signal.SIGTERM, request_stop)
    signal.signal(signal.SIGINT, request_stop)
    failed = None
    try:
        supervisor.run()
    except InterruptedError:
        pass
    except (DesktopError, OSError, ValueError, SyntaxError, subprocess.SubprocessError) as error:
        failed = str(error)
        print(failed, file=sys.stderr)
    finally:
        supervisor.clean_up()
        supervisor.manifest.update(phase="failed" if failed else "stopped", running=False, error=failed)
        supervisor.update()
    return 1 if failed else 0


def is_running(manifest, active):
    return (
        manifest["phase"] == "running"
        and bool(manifest["pids"])
        and active == manifest["pids"]
    )


def start(instance_dir):
    with lifecycle_lock(instance_dir):
        existing = load_manifest(instance_dir)
        if existing:
            live = supervised_live(existing)
            if is_running(existing, live):
                print(manifest_for(instance_dir))
                return
            if live:
                raise DesktopError("an incomplete desktop is still running; stop it before restarting")
        session_dir = Path(tempfile.mkdtemp(dir=instance_dir, prefix="s-"))
        with (session_dir / "supervisor.log").open("ab") as log:
            worker = subprocess.Popen(
                [sys.executable, __file__, "_supervise", str(instance_dir), str(session_dir)],
                stdin=subprocess.DEVNULL, stdout=log, stderr=subprocess.STDOUT, start_new_session=True,
            )

        def readiness():
            manifest = load_manifest(instance_dir)
            if manifest and manifest["session_dir"] == str(session_dir):
                if is_running(manifest, supervised_live(manifest)):
                    return True
                if manifest["phase"] == "failed":
                    raise DesktopError(manifest["error"])
            if worker.poll() is not None:
                raise DesktopError(f"supervisor exited; see {session_dir / 'supervisor.log'}")
            return False

        try:
            if not wait_until(readiness, time.monotonic() + START_TIMEOUT + 1):
                raise DesktopError(f"desktop startup timed out; see {session_dir / 'supervisor.log'}")
        except (DesktopError, KeyboardInterrupt):
            if worker.poll() is None:
                worker.terminate()
                try:
                    worker.wait(timeout=STOP_TIMEOUT)
                except subprocess.TimeoutExpired:
                    os.killpg(worker.pid, signal.SIGKILL)
                    worker.wait(timeout=2)
            raise
        print(manifest_for(instance_dir))


def stop(instance_dir):
    if not instance_dir.is_dir():
        return
    with lifecycle_lock(instance_dir):
        manifest = load_manifest(instance_dir)
        if not manifest:
            return
        group = manifest["supervisor_pid"]
        live = supervised_live(manifest)
        if not live:
            return
        owned_group = group_members(group)
        supervisor = live.get("supervisor")
        try:
            if supervisor:
                os.kill(supervisor, signal.SIGTERM)
            else:
                os.killpg(group, signal.SIGTERM)
        except ProcessLookupError:
            pass
        if not wait_until(lambda: not group_members(group), time.monotonic() + STOP_TIMEOUT):
            if not any(process_identity(pid) == identity for pid, identity in owned_group):
                raise DesktopError("desktop process group changed during shutdown; refusing to signal it")
            os.killpg(group, signal.SIGKILL)
            if not wait_until(lambda: not group_members(group), time.monotonic() + 2):
                raise DesktopError("one or more desktop processes could not be stopped")
        final = load_manifest(instance_dir)
        if final and final["phase"] in {"starting", "running"}:
            final.update(phase="stopped", running=False)
            write_manifest(instance_dir, final)


def status(instance_dir):
    manifest = load_manifest(instance_dir)
    active = supervised_live(manifest) if manifest else {}
    print(json.dumps({
        "instance_id": instance_dir.name,
        "manifest": str(manifest_for(instance_dir)) if manifest else None,
        "phase": manifest["phase"] if manifest else "missing",
        "running": is_running(manifest, active) if manifest else False,
        "supervisor_pid": active.get("supervisor"),
        "pids": active,
        "error": manifest["error"] if manifest else None,
    }, ensure_ascii=False))


def screenshot(instance_dir, destination):
    if destination.suffix.lower() != ".png":
        raise DesktopError("screenshot output must end in .png")
    with lifecycle_lock(instance_dir):
        manifest = load_manifest(instance_dir)
        if not manifest or not is_running(manifest, supervised_live(manifest)):
            raise DesktopError("desktop is not running")
        environment = child_environment(
            manifest["runtime_dir"], manifest["display"], manifest["xauthority"], manifest["dbus_session_bus_address"],
        )
        capture = subprocess.run(
            ["xwd", "-root", "-silent"], env=environment, capture_output=True, check=True, timeout=5,
        ).stdout
        destination = destination.expanduser().resolve()
        with tempfile.NamedTemporaryFile(dir=destination.parent, prefix=".agentos-", suffix=".png", delete=False) as file:
            temporary = Path(file.name)
        try:
            subprocess.run(
                ["magick", "xwd:-", f"png:{temporary}"], input=capture,
                env=environment, check=True, timeout=10,
            )
            os.replace(temporary, destination)
        finally:
            temporary.unlink(missing_ok=True)


def main():
    os.umask(0o077)
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    for command in ("start", "stop", "status", "screenshot"):
        entry = commands.add_parser(command)
        entry.add_argument("instance")
        if command == "screenshot":
            entry.add_argument("output", type=Path)
    if len(sys.argv) == 4 and sys.argv[1] == "_supervise":
        return supervise(Path(sys.argv[2]), Path(sys.argv[3]))
    arguments = parser.parse_args()
    try:
        instance_dir = instance_path(arguments.instance)
        if arguments.command == "start":
            start(instance_dir)
        elif arguments.command == "stop":
            stop(instance_dir)
        elif arguments.command == "status":
            status(instance_dir)
        else:
            screenshot(instance_dir, arguments.output)
    except (DesktopError, OSError, ValueError, subprocess.SubprocessError) as error:
        print(f"desktop-{arguments.command}: {error}", file=sys.stderr)
        return 1
    except KeyboardInterrupt:
        return 130
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
