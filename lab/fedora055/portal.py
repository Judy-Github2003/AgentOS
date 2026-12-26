"""AgentOS live desktop adapter. No restore token, no global input hooks."""
import os
import secrets
import threading
import time
from io import BytesIO

import dbus
import gi
from dbus.mainloop.glib import DBusGMainLoop
from PIL import Image, ImageChops, ImageStat

gi.require_version("Gst", "1.0")
from gi.repository import GLib, Gst
from atspi_backend import ToolError, object_id

SERVICE = "org.freedesktop.portal.Desktop"
DESKTOP = "/org/freedesktop/portal/desktop"
IFACE = "org.freedesktop.portal."
KEYS = dict(zip("1234567890qwertyuiopasdfghjklzxcvbnm. ",
    [*range(2, 12), *range(16, 26), *range(30, 39), *range(44, 51), 52, 57]))


def same_view(old, new):
    if old.size != new.size:
        return False
    delta = ImageChops.difference(old.convert("L"), new.convert("L"))
    # Reject changed windows, dialogs and large layout shifts. A person still
    # checks the title, empty editor and exact draft before an action.
    return (ImageStat.Stat(delta).mean[0] < 1.8 and
            delta.resize((16, 12), Image.Resampling.BOX).getextrema()[1] < 31)


def project(x, y, frame_size, logical_size):
    w, h = frame_size
    a, b = logical_size
    if not (0 <= x < w and 0 <= y < h and min(w, h, a, b) > 0):
        raise ValueError("Outside selected stream")
    return (x + 0.5) * a / w, (y + 0.5) * b / h


class Portal:
    def __init__(self):
        self.handle = self.pipe = self.sample = None
        self.ready = threading.Condition()
        self.seq = 0
        self.closed = False
        self.ref = None
        self.bus = dbus.SessionBus(private=True, mainloop=DBusGMainLoop())
        obj = self.bus.get_object(SERVICE, DESKTOP)
        self.rd = dbus.Interface(obj, IFACE + "RemoteDesktop")
        self.sc = dbus.Interface(obj, IFACE + "ScreenCast")
        self.uid = self.bus.get_unique_name()[1:].replace(".", "_")

    def request(self, method, *args, **options):
        token = "agentos" + secrets.token_hex(8)
        path = DESKTOP + "/request/" + self.uid + "/" + token
        loop = GLib.MainLoop()
        answer = []
        def callback(status, fields):
            answer.append((int(status), fields))
            loop.quit()
        sub = self.bus.add_signal_receiver(callback, signal_name="Response",
            dbus_interface=IFACE + "Request", path=path, bus_name=SERVICE)
        timer = GLib.timeout_add_seconds(360, loop.quit)
        try:
            returned = method(*args, dict(handle_token=token, **options))
            if returned != path:
                raise RuntimeError("Portal request token mismatch")
            if not answer:
                loop.run()
            if not answer or answer[0][0] != 0:
                raise ToolError("NOT_GRANTED", "Portal declined or expired")
            return answer[0][1]
        finally:
            if answer:
                GLib.source_remove(timer)
            sub.remove()

    def start(self):
        GLib.set_application_name("AgentOS")
        r = self.request(self.rd.CreateSession, session_handle_token="a" + secrets.token_hex(8))
        self.handle = dbus.ObjectPath(r["session_handle"])
        self.bus.add_signal_receiver(self.stopped, signal_name="Closed",
            dbus_interface=IFACE+"Session", path=self.handle, bus_name=SERVICE)
        self.request(self.rd.SelectDevices, self.handle, types=dbus.UInt32(3))
        self.request(self.sc.SelectSources, self.handle, types=dbus.UInt32(3),
                     multiple=dbus.Boolean(False), cursor_mode=dbus.UInt32(1))
        result = self.request(self.rd.Start, self.handle, "")
        if int(result.get("devices", 0)) & 3 != 3 or len(result.get("streams", [])) != 1:
            raise RuntimeError("Need one shared source and keyboard + pointer permission")
        self.node, attrs = result["streams"][0]
        self.logical = tuple(map(int, attrs.get("logical_size", attrs.get("size", ()))))
        fd = self.sc.OpenPipeWireRemote(self.handle, {}).take()
        Gst.init(None)
        self.pipe = Gst.parse_launch(
            f"pipewiresrc fd={fd} path={int(self.node)} keepalive-time=250 "
            "! videoconvert ! video/x-raw,format=RGB "
            "! appsink name=sink emit-signals=true enable-last-sample=false drop=true max-buffers=1 sync=false")
        self.sink = self.pipe.get_by_name("sink")
        self.sink.connect("new-sample", self.consume)
        self.pipe.set_state(Gst.State.PLAYING)
        self.id = object_id(str(self.handle), "portal", [str(self.node)])
        return {"instance": self.id, "source": int(attrs.get("source_type", 0)),
                "logical_size": self.logical, "persistent": False}

    def stopped(self, *_):
        self.closed = True

    def live(self):
        ctx = GLib.MainContext.default()
        for _ in range(16):
            if not ctx.pending():
                break
            ctx.iteration(False)
        if self.closed or not self.pipe:
            raise RuntimeError("Share ended")

    def consume(self, sink):
        # Drain while the MCP client is idle. Retain only the newest RGB
        # sample. No JPEG encoding, disk logging or network traffic here.
        sample = sink.emit("pull-sample")
        if sample:
            with self.ready:
                self.sample = sample
                self.seq += 1
                self.ready.notify_all()
        return Gst.FlowReturn.OK

    def latest(self):
        self.live()
        with self.ready:
            start = self.seq
            if not self.ready.wait_for(lambda: self.seq >= start+2, timeout=5):
                raise RuntimeError("Live frames stalled. No input allowed.")
            sample = self.sample
        err = self.pipe.get_bus().pop_filtered(Gst.MessageType.ERROR | Gst.MessageType.EOS)
        if err or sample is None:
            raise RuntimeError("No usable PipeWire frame")
        self.live()
        s = sample.get_caps().get_structure(0)
        w, h = s.get_value("width"), s.get_value("height")
        b = sample.get_buffer()
        return Image.frombytes("RGB", (w, h), b.extract_dup(0, b.get_size()), "raw", "RGB", (3*w+3) & ~3)

    def observe(self, width=1350):
        self.review = self.latest().copy()
        thumb = self.review.copy()
        thumb.thumbnail((width, 1800))
        self.size = thumb.size
        self.ref = secrets.token_hex(6)
        self.when = time.monotonic()
        buf = BytesIO()
        thumb.save(buf, "JPEG", quality=84)
        return self.ref, buf.getvalue()

    def guard(self, ref):
        if not ref or self.ref != ref or time.monotonic() - self.when > 65:
            raise ValueError("Observe again")
        self.ref = None
        if not same_view(self.review, self.latest()):
            raise RuntimeError("Screen changed. Check again.")

    def click(self, ref, x, y):
        self.guard(ref)
        if len(self.logical) != 2:
            raise RuntimeError("Missing logical coordinates")
        a, b = project(x, y, self.size, self.logical)
        self.rd.NotifyPointerMotionAbsolute(self.handle, {}, self.node, a, b)
        time.sleep(0.12)
        self.rd.NotifyPointerButton(self.handle, {}, 0x110, 1)
        self.rd.NotifyPointerButton(self.handle, {}, 0x110, 0)
        time.sleep(0.35)

    def type_line(self, ref, text, mode):
        if not text or len(text) > 240 or not set(text) <= KEYS.keys():
            raise ValueError("Use lowercase US letters, digits, spaces and periods")
        self.guard(ref)
        for ch in text:
            self.live()
            if mode == "evdev":
                self.rd.NotifyKeyboardKeycode(self.handle, {}, KEYS[ch], 1)
                self.rd.NotifyKeyboardKeycode(self.handle, {}, KEYS[ch], 0)
            elif mode == "keysym":
                self.rd.NotifyKeyboardKeysym(self.handle, {}, ord(ch), 1)
                self.rd.NotifyKeyboardKeysym(self.handle, {}, ord(ch), 0)
            else:
                raise ValueError("Unknown input method")
            time.sleep(0.024)
        time.sleep(0.35)

    def enter(self, ref, mode):
        self.guard(ref)
        if mode == "evdev":
            self.rd.NotifyKeyboardKeycode(self.handle, {}, 28, 1)
            self.rd.NotifyKeyboardKeycode(self.handle, {}, 28, 0)
        elif mode == "keysym":
            self.rd.NotifyKeyboardKeysym(self.handle, {}, 0xff0d, 1)
            self.rd.NotifyKeyboardKeysym(self.handle, {}, 0xff0d, 0)

    def close(self):
        self.closed = True
        self.review = None
        if self.pipe:
            self.pipe.set_state(Gst.State.NULL)
            self.pipe = None
        self.sample = None
        try:
            if self.handle:
                session = dbus.Interface(self.bus.get_object(SERVICE, self.handle, introspect=False),
                                         IFACE + "Session")
                session.Close(timeout=3)
        finally:
            self.bus.close()
