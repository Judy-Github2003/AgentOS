"""Instance-bound AT-SPI discovery, semantic actions, and X11 test input."""

import hashlib
import os
from pathlib import Path
import re
import subprocess


APP_TITLE = "AgentOS P0 Test App"
DIALOG_TITLE = "Demo Dialog"
APP_NAME = "agentos-gtk-sample"
BOUND_INSTANCE = None


class ToolError(Exception):
    def __init__(self, code, message, details=None):
        super().__init__(message)
        self.code = code
        self.message = message
        self.details = details


def bind_environment(state):
    global BOUND_INSTANCE
    keys = {
        "DISPLAY": "display",
        "XAUTHORITY": "xauthority",
        "DBUS_SESSION_BUS_ADDRESS": "dbus_session_bus_address",
        "AT_SPI_BUS_ADDRESS": "atspi_bus_address",
    }
    bindings = {env: state.get(field) for env, field in keys.items()}
    display = bindings["DISPLAY"]
    buses = (bindings["DBUS_SESSION_BUS_ADDRESS"], bindings["AT_SPI_BUS_ADDRESS"])
    xauthority = bindings["XAUTHORITY"]
    if (
        not all(isinstance(value, str) and value for value in bindings.values())
        or not re.fullmatch(r":[0-9]+", display)
        or not Path(xauthority).is_absolute()
        or not Path(xauthority).is_file()
        or not all(address.startswith("unix:") for address in buses)
        or buses[0] == buses[1]
    ):
        raise ToolError("INSTANCE_NOT_READY", "The instance has no usable private X11 and D-Bus environment.")
    binding = (state.get("instance_id"), tuple(bindings.items()))
    if BOUND_INSTANCE is not None and BOUND_INSTANCE != binding:
        raise ToolError("OUT_OF_SCOPE", "This process already uses a different desktop instance.")
    os.environ.update(bindings)
    BOUND_INSTANCE = binding
    return os.environ.copy()


def object_key(accessible):
    application = accessible.app
    return (application.bus_name, accessible.path) if application is not None else None


def object_id(instance_id, kind, key):
    fields = (instance_id, kind, *key)
    return f"{kind}-{hashlib.sha256(chr(0).join(fields).encode()).hexdigest()[:24]}"


def children(accessible):
    for index in range(accessible.get_child_count()):
        child = accessible.get_child_at_index(index)
        if child is not None:
            yield child


class AtspiBackend:
    def __init__(self, state):
        self.state = state
        self.instance_id = state["instance_id"]
        self.environment = bind_environment(state)
        self.generation = f"{self.instance_id}\0{state['atspi_bus_address']}"
        try:
            import pyatspi
            from gi.repository import Atspi, GLib
        except (ImportError, ValueError) as error:
            raise ToolError("BACKEND_UNAVAILABLE", "Fedora's AT-SPI bindings could not be loaded.") from error
        self.pyatspi = pyatspi
        self.atspi = Atspi
        self.bus_errors = (GLib.Error, RuntimeError)
        self.handlers = {
            "window.list": self.list_windows,
            "element.tree": self.tree,
            "element.inspect": self.inspect,
            "element.position": self.position,
            "element.invoke": self.invoke,
            "element.set_value": self.set_value,
            "input.click": self.click,
            "input.type": self.type_text,
        }

    def call(self, tool_name, args):
        supplied = args.get("instance_id", self.instance_id)
        if supplied != self.instance_id:
            raise ToolError("OUT_OF_SCOPE", "The requested instance does not match this desktop.")
        if tool_name not in self.handlers:
            raise ToolError("INVALID_ARGUMENT", "The adapter does not implement this tool.")
        try:
            return self.handlers[tool_name](args)
        except self.bus_errors as error:
            raise ToolError("BACKEND_UNAVAILABLE", "The private AT-SPI service did not answer the request.") from error

    def app_id(self, accessible):
        return object_id(self.generation, "app", object_key(accessible)[:1])

    def window_id(self, accessible):
        return object_id(self.generation, "window", object_key(accessible))

    def element_id(self, accessible):
        return object_id(self.generation, "element", object_key(accessible))

    def demo(self):
        desktop = self.pyatspi.Registry.getDesktop(0)
        if desktop is None:
            raise ToolError("BACKEND_UNAVAILABLE", "The private AT-SPI desktop registry is unavailable.")
        desktop.clear_cache()
        matches = []
        expected_pid = self.state.get("pids", {}).get("gtk")
        for app in children(desktop):
            if app.get_name() != APP_NAME or (expected_pid is not None and app.get_process_id() != expected_pid):
                continue
            windows = [window for window in children(app) if window.get_name() in (APP_TITLE, DIALOG_TITLE)]
            if any(window.get_name() == APP_TITLE for window in windows):
                matches.append((app, windows))
        if len(matches) > 1:
            raise ToolError("OUT_OF_SCOPE", "Multiple copies of the demo app are visible on this instance.")
        return matches[0] if matches else (None, [])

    def windows(self):
        return self.demo()[1]

    def states(self, accessible):
        return sorted(state.value_nick for state in accessible.get_state_set().get_states())

    def interfaces(self, accessible):
        return sorted(name.rsplit(".", 1)[-1] for name in accessible.get_interfaces())

    def rectangle(self, accessible):
        if "Component" not in self.interfaces(accessible):
            return None
        rect = accessible.queryComponent().getExtents(self.pyatspi.DESKTOP_COORDS)
        if rect is None or rect.width <= 0 or rect.height <= 0:
            return None
        return {key: int(getattr(rect, key)) for key in ("x", "y", "width", "height")}

    @staticmethod
    def inside(rect, x, y):
        return (
            rect is not None
            and rect["x"] <= x < rect["x"] + rect["width"]
            and rect["y"] <= y < rect["y"] + rect["height"]
        )

    def describe_window(self, window):
        data = {
            "app_id": self.app_id(window),
            "window_id": self.window_id(window),
            "title": window.get_name(),
            "role": window.get_role_name(),
            "states": self.states(window),
        }
        rect = self.rectangle(window)
        if rect is not None:
            data["rect"] = rect
        return data

    def list_windows(self, args):
        windows = (self.describe_window(window) for window in self.windows())
        return {"windows": [window for window in windows if args.get("include_hidden") or "showing" in window["states"]]}

    def get_window(self, window_id):
        for window in self.windows():
            if self.window_id(window) == window_id:
                return window
        raise ToolError("WINDOW_NOT_FOUND", "The requested window is not present in this desktop.")

    def walk(self, root):
        stack = [root]
        seen = set()
        while stack:
            accessible = stack.pop()
            key = object_key(accessible)
            if key is None or key in seen:
                continue
            seen.add(key)
            if "defunct" in self.states(accessible):
                continue
            yield accessible
            stack.extend(reversed(list(children(accessible))))

    def get_element(self, element_id, window=None):
        for owner in self.windows() if window is None else [window]:
            for accessible in self.walk(owner):
                if self.element_id(accessible) == element_id:
                    return owner, accessible
        raise ToolError("ELEMENT_NOT_FOUND", "The requested element is absent or no longer active.")

    def describe_node(self, window, accessible):
        return {
            "app_id": self.app_id(accessible),
            "window_id": self.window_id(window),
            "element_id": self.element_id(accessible),
            "name": accessible.get_name() or "",
            "role": accessible.get_role_name(),
            "states": self.states(accessible),
            "capabilities": self.interfaces(accessible),
        }

    def tree(self, args):
        window = self.get_window(args["window_id"])
        root_id = args.get("root_element_id")
        root = window if root_id is None else self.get_element(root_id, window)[1]
        max_depth = args.get("max_depth", 16)
        max_nodes = args.get("max_nodes", 512)
        seen = set()
        truncated = False

        def visit(accessible, depth):
            nonlocal truncated
            key = object_key(accessible)
            if key is None or key in seen or "defunct" in self.states(accessible):
                return None
            if len(seen) == max_nodes or depth > max_depth:
                truncated = True
                return None
            seen.add(key)
            node = self.describe_node(window, accessible)
            node["children"] = []
            for child in children(accessible):
                child_node = visit(child, depth + 1)
                if child_node is not None:
                    node["children"].append(child_node)
                if truncated and len(seen) == max_nodes:
                    break
            return node

        return {"root": visit(root, 0), "node_count": len(seen), "truncated": truncated}

    def text(self, accessible):
        if "Text" in self.interfaces(accessible):
            return accessible.queryText().getText(0, -1)
        return None

    def actions(self, accessible):
        if "Action" not in self.interfaces(accessible):
            return []
        action = accessible.queryAction()
        return [
            {"action_id": str(index), "name": action.getName(index), "description": action.getDescription(index)}
            for index in range(action.nActions)
        ]

    def hit(self, window, x, y):
        if not self.inside(self.rectangle(window), x, y) or "showing" not in self.states(window):
            raise ToolError("NO_HIT", "The point is outside the visible target window.")
        current = window
        seen = {object_key(window)}
        while "Component" in self.interfaces(current):
            child = current.queryComponent().getAccessibleAtPoint(x, y, self.pyatspi.DESKTOP_COORDS)
            if child is None or object_key(child) in seen:
                break
            if not self.inside(self.rectangle(child), x, y):
                break
            seen.add(object_key(child))
            current = child
        if current is window:
            raise ToolError("NO_HIT", "AT-SPI did not report a control at this point.")
        try:
            return self.get_element(self.element_id(current), window)[1]
        except ToolError as error:
            raise ToolError("OUT_OF_SCOPE", "AT-SPI reported a control outside the target window.") from error

    def inspect(self, args):
        if "element_id" in args:
            window, accessible = self.get_element(args["element_id"])
        else:
            window = self.get_window(args["window_id"])
            accessible = self.hit(window, args["point"]["x"], args["point"]["y"])
        node = self.describe_node(window, accessible)
        node["actions"] = self.actions(accessible)
        rect = self.rectangle(accessible)
        if rect is not None and "showing" in node["states"]:
            node["rect"] = rect
        text = self.text(accessible)
        if text is not None:
            node["text"] = text
        if "Selection" in node["capabilities"]:
            selection = accessible.querySelection()
            items = (selection.getSelectedChild(index) for index in range(selection.nSelectedChildren))
            node["selected_items"] = [
                {"element_id": self.element_id(item), "name": item.get_name()} for item in items if item is not None
            ]
        if "Value" in node["capabilities"]:
            node["value"] = accessible.queryValue().currentValue
        return {"element": node}

    def position(self, args):
        window, accessible = self.get_element(args["element_id"])
        if "Component" not in self.interfaces(accessible):
            raise ToolError("UNSUPPORTED_CAPABILITY", "The element has no AT-SPI component geometry.")
        rect = self.rectangle(accessible)
        if rect is None or not {"visible", "showing"}.issubset(self.states(accessible)):
            raise ToolError("ELEMENT_NOT_VISIBLE", "AT-SPI did not provide visible element bounds.")
        return {"window_id": self.window_id(window), "rect": rect, "coordinate_space": "screen"}

    def invoke(self, args):
        _window, accessible = self.get_element(args["element_id"])
        action_id = args["action_id"]
        index = next((index for index, action in enumerate(self.actions(accessible)) if action["action_id"] == action_id), None)
        if index is None:
            raise ToolError("ACTION_NOT_FOUND", "The element does not advertise that action.")
        if not accessible.queryAction().doAction(index):
            raise ToolError("ACTION_FAILED", "AT-SPI rejected the action.")
        return {"accepted": True, "element_id": args["element_id"], "action_id": action_id}

    def set_value(self, args):
        _window, accessible = self.get_element(args["element_id"])
        if "EditableText" not in self.interfaces(accessible):
            raise ToolError("UNSUPPORTED_CAPABILITY", "The element does not advertise editable text.")
        value = args["value"]
        before = self.text(accessible)
        if before != value:
            accepted = accessible.queryEditableText().setTextContents(value)
            after = self.text(accessible)
            if not accepted or after != value:
                raise ToolError("VALUE_NOT_APPLIED", "AT-SPI could not verify the requested text after editing.")
        else:
            after = before
        return {"before": before, "after": after, "changed": before != after}

    def xdotool(self, *args):
        try:
            result = subprocess.run(
                ["xdotool", *args], env=self.environment, capture_output=True, text=True, check=True, timeout=3
            )
        except (OSError, subprocess.SubprocessError) as error:
            raise ToolError("ACTION_FAILED", "The isolated X11 input command failed.") from error
        return result.stdout.rstrip("\r\n")

    def require_active(self, window):
        active = self.xdotool("getactivewindow")
        if self.xdotool("getwindowname", active) != window.get_name() or self.xdotool("getwindowpid", active) != str(
            window.get_process_id()
        ):
            raise ToolError("FOCUS_MISMATCH", "The authorized window is not the active X11 window.")

    def click(self, args):
        window = self.get_window(args["window_id"])
        x = args["x"]
        y = args["y"]
        if not (0 <= x < self.state["width"] and 0 <= y < self.state["height"]):
            raise ToolError("OUT_OF_SCOPE", "The click is outside the virtual screen.")
        if args.get("button", "left") != "left" or args.get("click_count", 1) not in (1, 2):
            raise ToolError("INVALID_ARGUMENT", "Only one or two left-button clicks are supported.")
        self.require_active(window)
        try:
            self.hit(window, x, y)
        except ToolError as error:
            if error.code == "NO_HIT":
                raise ToolError("OUT_OF_SCOPE", "The click did not hit a control in the authorized window.") from error
            raise
        self.xdotool("mousemove", str(x), str(y), "click", "--repeat", str(args.get("click_count", 1)), "1")
        return {"sent": True, "x": x, "y": y, "window_id": args["window_id"]}

    def type_text(self, args):
        window = self.get_window(args["window_id"])
        self.require_active(window)
        text = args["text"]
        if len(text) > 1024 or not all(" " <= char <= "~" for char in text):
            raise ToolError("INVALID_ARGUMENT", "X11 typing accepts at most 1024 printable ASCII characters.")
        expected = args.get("expected_element_id")
        focused = [
            self.element_id(item) for item in self.walk(window) if {"focused", "editable"}.issubset(self.states(item))
        ]
        if len(focused) != 1 or (expected is not None and focused[0] != expected):
            raise ToolError("FOCUS_MISMATCH", "The requested editable control does not have X11 focus.")
        if text:
            self.xdotool("type", "--clearmodifiers", "--delay", "0", "--", text)
        return {"sent": True, "characters": len(text), "window_id": args["window_id"]}
