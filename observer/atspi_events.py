#!/usr/bin/env python3
"""Listen to isolated AT-SPI events and expose a bounded SQLite event stream."""

import argparse
import ctypes
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import select
import signal
import sqlite3
import sys
import time
import uuid

if __package__ is None:
    sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from adapters.atspi_backend import AtspiBackend, ToolError, children, object_key


EVENT_LIMIT = 2048
WATCH_EVENTS = 0x00000004 | 0x00000400 | 0x00000800  # IN_ATTRIB, IN_DELETE_SELF, IN_MOVE_SELF
SUBSCRIPTIONS = ("object:text-changed", "object:state-changed", "object:children-changed")


class EventStore:
    def __init__(self, state):
        self.path = Path(state["event_db"]).resolve()
        self.ready = Path(f"{self.path}.ready")
        self.instance_id = state["instance_id"]

    def _connect(self):
        if not self.ready.is_file():
            raise ToolError("INSTANCE_NOT_READY", "The isolated event observer is not ready.")
        return sqlite3.connect(f"{self.path.as_uri()}?mode=ro", uri=True, timeout=1)

    def _metadata(self, database):
        metadata = dict(database.execute("SELECT name, value FROM metadata"))
        if metadata.get("instance_id") != self.instance_id or not metadata.get("stream_id"):
            raise ToolError("INSTANCE_NOT_READY", "The event stream belongs to a different or incomplete instance.")
        return metadata

    @property
    def stream_id(self):
        try:
            database = self._connect()
            try:
                return self._metadata(database)["stream_id"]
            finally:
                database.close()
        except sqlite3.Error as error:
            raise ToolError("INSTANCE_NOT_READY", "The isolated event stream could not be opened.") from error

    def read(self, args):
        try:
            database = self._connect()
            try:
                database.execute("BEGIN")
                return self._read(database, args)
            finally:
                database.close()
        except sqlite3.Error as error:
            raise ToolError("INSTANCE_NOT_READY", "The isolated event stream could not be read.") from error

    def _read(self, database, args):
        metadata = self._metadata(database)
        if args["stream_id"] != metadata["stream_id"]:
            raise ToolError("STREAM_RESET", "The event observer has a different stream identity.")
        after = args["after_seq"]
        limit = args.get("limit", 100)
        wanted = args.get("filter") or {}
        if type(after) is not int or after < 0 or type(limit) is not int or not 1 <= limit <= 500:
            raise ToolError("INVALID_ARGUMENT", "The event cursor or read limit is invalid.")
        if not isinstance(wanted, dict) or wanted.keys() - {"type", "app_id", "window_id", "element_id"}:
            raise ToolError("INVALID_ARGUMENT", "The event filter contains an unknown field.")
        oldest, latest = database.execute("SELECT coalesce(min(seq), 1), coalesce(max(seq), 0) FROM events").fetchone()
        if after < oldest - 1:
            raise ToolError("EVENT_GAP", "The event cursor refers to events outside the buffer.", {
                "oldest_seq": oldest,
                "latest_seq": latest,
            })
        if after > latest:
            raise ToolError("INVALID_ARGUMENT", "The event cursor is ahead of the latest event.")
        matching = []
        cursor = latest
        for sequence, body in database.execute("SELECT seq, body FROM events WHERE seq > ? ORDER BY seq", (after,)):
            event = {"seq": sequence, **json.loads(body)}
            if all(event.get(key) == value for key, value in wanted.items()):
                matching.append(event)
                if len(matching) == limit:
                    cursor = sequence
                    break
        return {"events": matching, "oldest_seq": oldest, "latest_seq": latest, "next_after_seq": cursor}

    def _watch(self):
        libc = ctypes.CDLL(None, use_errno=True)
        fd = libc.inotify_init1(os.O_CLOEXEC | os.O_NONBLOCK)
        if fd < 0:
            raise ToolError("INSTANCE_NOT_READY", "The event notifier could not be opened.")
        if libc.inotify_add_watch(fd, os.fsencode(self.ready), WATCH_EVENTS) < 0:
            os.close(fd)
            raise ToolError("INSTANCE_NOT_READY", "The event notifier path is unavailable.")
        return fd

    def wait(self, args, cancel_event=None):
        timeout = args["timeout_ms"]
        if type(timeout) is not int or not 0 <= timeout <= 30000:
            raise ToolError("INVALID_ARGUMENT", "The event timeout is outside the supported range.")
        deadline = time.monotonic() + timeout / 1000
        cursor = args["after_seq"]
        fd = self._watch()
        poll = select.poll()
        poll.register(fd, select.POLLIN)
        try:
            while True:
                if cancel_event is not None and cancel_event.is_set():
                    raise ToolError("WAIT_CANCELLED", "The event wait was cancelled.")
                result = self.read({**args, "after_seq": cursor, "limit": 1})
                found = result.pop("events")
                cursor = result["next_after_seq"]
                remaining = deadline - time.monotonic()
                if found or remaining <= 0:
                    return {**result, "event": found[0] if found else None, "timed_out": not found}
                duration = max(1, int(remaining * 1000))
                if cancel_event is not None:
                    duration = min(250, duration)
                if poll.poll(duration):
                    try:
                        os.read(fd, 65536)
                    except BlockingIOError:
                        pass
        finally:
            os.close(fd)


class Observer:
    def __init__(self, state, database):
        self.backend = AtspiBackend(state)
        self.database = database
        self.stream_id = uuid.uuid4().hex
        self.ready = Path(f"{state['event_db']}.ready")
        self.app_key = None
        self.known = {}
        self.child_keys = {}
        self.cached_text = {}
        self.cached_states = {}

    def _identity(self, element, window_id):
        return {
            "app_id": self.backend.app_id(element),
            "window_id": window_id,
            "element_id": self.backend.element_id(element),
        }

    def _remember(self, element, window_id):
        key = object_key(element)
        if key is None:
            return
        self.known[key] = self._identity(element, window_id)
        self.child_keys[key] = [object_key(child) for child in children(element)]
        self.cached_states[key] = set(self.backend.states(element))
        if "EditableText" in self.backend.interfaces(element):
            text = self.backend.text(element)
            if isinstance(text, str):
                self.cached_text[key] = text

    def _text_change(self, entry, key, kind, event):
        entry["detail"].update(direction=kind, offset=int(event.detail1), length=int(event.detail2))
        before = self.cached_text.get(key)
        if before is None or not 0 <= event.detail1 <= len(before):
            return
        offset, length = event.detail1, event.detail2
        if kind == "insert" and isinstance(event.any_data, str) and len(event.any_data) == length:
            after = before[:offset] + event.any_data + before[offset:]
        elif kind == "delete" and 0 <= length <= len(before) - offset:
            after = before[:offset] + before[offset + length:]
        else:
            self.cached_text.pop(key, None)
            return
        self.cached_text[key] = after
        entry.update(before=before, after=after)

    def _child_change(self, entry, parent, kind, event):
        child = event.any_data
        key = object_key(child) if isinstance(child, self.backend.atspi.Accessible) else None
        previous = self.child_keys.setdefault(parent, [])
        index = event.detail1
        if kind == "add" and key is not None and key not in previous:
            previous.insert(index if index >= 0 else len(previous), key)
        if kind == "remove":
            if key is None and 0 <= index < len(previous):
                key = previous[index]
            if key in previous:
                previous.remove(key)
        entry["detail"]["parent_element_id"] = entry["element_id"]
        if key is None or key[0] != self.app_key[0]:
            entry["element_id"] = None
            return
        if kind == "add" and isinstance(child, self.backend.atspi.Accessible):
            window_id = self.backend.window_id(child) if parent == self.app_key else entry["window_id"]
            self.known[key] = self._identity(child, window_id)
        identity = self.known.get(key)
        if identity is not None:
            entry.update(identity)
            if kind == "remove":
                self.known.pop(key, None)
                self.cached_text.pop(key, None)
                self.cached_states.pop(key, None)
                self.child_keys.pop(key, None)
        else:
            entry["element_id"] = None

    def on_event(self, event, *_unused):
        try:
            self._on_event(event)
        except (AttributeError, TypeError, ValueError, sqlite3.Error, OSError) as error:
            print(f"AgentOS observer could not record {event.type}: {error}", file=sys.stderr)

    def _on_event(self, event):
        source = event.source
        key = object_key(source) if source is not None else None
        if key is None or key[0] != self.app_key[0]:
            return
        parts = event.type.split(":", 2)
        if len(parts) != 3:
            return
        _, category, detail = parts
        identity = self.known.get(key, self._identity(source, None))
        entry = {
            **identity,
            "source": "at-spi",
            "timestamp": datetime.now(timezone.utc).isoformat(timespec="microseconds").replace("+00:00", "Z"),
            "detail": {"atspi_event": event.type},
        }
        if category == "text-changed" and detail in ("insert", "delete"):
            entry["type"] = "text.changed"
            self._text_change(entry, key, detail, event)
        elif category == "state-changed":
            entry["type"] = "state.changed"
            entry["detail"]["state"] = detail
            enabled = bool(event.detail1)
            entry["after"] = enabled
            if key in self.cached_states:
                flags = self.cached_states[key]
                entry["before"] = detail in flags
                if enabled:
                    flags.add(detail)
                else:
                    flags.discard(detail)
        elif category == "children-changed" and detail in ("add", "remove"):
            entry["type"] = "element.added" if detail == "add" else "element.removed"
            self._child_change(entry, key, detail, event)
        else:
            return
        with self.database:
            cursor = self.database.execute("INSERT INTO events(body) VALUES (?)", (json.dumps(entry, ensure_ascii=False),))
            self.database.execute("DELETE FROM events WHERE seq <= ?", (cursor.lastrowid - EVENT_LIMIT,))
        os.utime(self.ready)

    def run(self):
        import gi

        gi.require_version("GLibUnix", "2.0")
        from gi.repository import GLib, GLibUnix

        context = GLib.MainContext.default()
        deadline = time.monotonic() + 10
        while True:
            while context.pending():
                context.iteration(False)
            app, windows = self.backend.demo()
            if app is not None:
                nodes = [(window, list(self.backend.walk(window))) for window in windows]
                if any(node.get_name() == "Demo Text" for _, elements in nodes for node in elements):
                    break
            if time.monotonic() >= deadline:
                raise ToolError("INSTANCE_NOT_READY", "The GTK sample was not visible in the isolated AT-SPI tree.")
            time.sleep(0.1)

        self.app_key = object_key(app)
        for window, elements in nodes:
            window_id = self.backend.window_id(window)
            for element in elements:
                self._remember(element, window_id)

        listener = self.backend.atspi.EventListener.new(self.on_event)
        registered = []
        try:
            for name in SUBSCRIPTIONS:
                if not listener.register_with_app(name, None, app):
                    raise ToolError("BACKEND_UNAVAILABLE", "An AT-SPI event subscription was rejected.")
                registered.append(name)
            ready = self.ready.with_name(f"{self.ready.name}.tmp")
            ready.write_text(f"{self.stream_id}\n", encoding="utf-8")
            ready.replace(self.ready)

            def stop(*_unused):
                self.backend.atspi.event_quit()
                return GLib.SOURCE_REMOVE

            GLibUnix.signal_add(GLib.PRIORITY_DEFAULT, signal.SIGTERM, stop)
            GLibUnix.signal_add(GLib.PRIORITY_DEFAULT, signal.SIGINT, stop)
            self.backend.atspi.event_main()
        finally:
            self.ready.unlink(missing_ok=True)
            for name in registered:
                listener.deregister(name)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--state", type=Path, required=True)
    args = parser.parse_args()
    state = json.loads(args.state.read_text(encoding="utf-8"))
    os.umask(0o077)
    database = sqlite3.connect(state["event_db"])
    try:
        with database:
            database.execute("PRAGMA journal_mode=WAL")
            database.execute("CREATE TABLE metadata (name TEXT PRIMARY KEY, value TEXT NOT NULL)")
            database.execute("CREATE TABLE events (seq INTEGER PRIMARY KEY AUTOINCREMENT, body TEXT NOT NULL)")
            observer = Observer(state, database)
            database.executemany("INSERT INTO metadata(name, value) VALUES (?, ?)", (
                ("instance_id", state["instance_id"]), ("stream_id", observer.stream_id),
            ))
        observer.run()
    except ToolError as error:
        print(f"AgentOS observer: {error.code}: {error}", file=sys.stderr)
        return 1
    finally:
        database.close()
    return 0


if __name__ == "__main__":
    sys.exit(main())
