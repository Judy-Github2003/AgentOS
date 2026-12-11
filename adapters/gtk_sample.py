#!/usr/bin/env python3
"""GTK 3 fixture for the isolated AgentOS accessibility desktop."""

import gi

gi.require_version("Gtk", "3.0")
from gi.repository import GLib, Gtk


APP_TITLE = "AgentOS P0 Test App"
DIALOG_TITLE = "Demo Dialog"


def named(widget, name):
    widget.get_accessible().set_name(name)
    return widget


class Demo:
    def __init__(self):
        self.window = named(Gtk.Window(title=APP_TITLE), APP_TITLE)
        self.window.set_default_size(620, 400)
        self.window.set_border_width(24)
        self.window.connect("destroy", Gtk.main_quit)
        self.dialog = None
        self.dynamic_button = None

        layout = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=14)
        self.window.add(layout)
        heading = Gtk.Label(label="AgentOS accessibility test", xalign=0)
        layout.pack_start(heading, False, False, 0)

        self.entry = named(Gtk.Entry(), "Demo Text")
        self.entry.set_placeholder_text("Enter test text")
        self.entry.connect("changed", lambda entry: self.status("Text updated"))
        layout.pack_start(self.entry, False, False, 0)

        self.checkbox = named(Gtk.CheckButton(label="Demo Checkbox"), "Demo Checkbox")
        self.checkbox.connect("toggled", self.on_toggle)
        layout.pack_start(self.checkbox, False, False, 0)

        self.dropdown = named(Gtk.ComboBoxText(), "Demo Dropdown")
        for option in ("Alpha", "Beta", "Gamma"):
            self.dropdown.append_text(option)
        self.dropdown.set_active(0)
        self.dropdown.connect("changed", self.on_dropdown)
        layout.pack_start(self.dropdown, False, False, 0)

        actions = Gtk.Box(spacing=10)
        layout.pack_start(actions, False, False, 0)
        self.add_button(actions, "Add Dynamic Control", self.add_dynamic)
        self.add_button(actions, "Remove Dynamic Control", self.remove_dynamic)
        self.add_button(actions, "Open Demo Dialog", self.open_dialog)

        self.dynamic_area = named(Gtk.Box(spacing=8), "Dynamic Controls")
        layout.pack_start(self.dynamic_area, True, True, 0)

        self.status_bar = named(Gtk.Statusbar(), "Demo Status")
        self.status_context = self.status_bar.get_context_id("demo")
        layout.pack_end(self.status_bar, False, False, 0)
        self.status("Ready")
        self.window.show_all()

    def add_button(self, container, label, callback):
        button = named(Gtk.Button(label=label), label)
        button.connect("clicked", callback)
        container.pack_start(button, False, False, 0)
        return button

    def status(self, text):
        self.status_bar.remove_all(self.status_context)
        self.status_bar.push(self.status_context, text)

    def on_toggle(self, checkbox):
        self.status("Checkbox checked" if checkbox.get_active() else "Checkbox cleared")

    def on_dropdown(self, dropdown):
        if dropdown.get_active_text():
            self.status(f"Selected {dropdown.get_active_text()}")

    def add_dynamic(self, _button):
        if self.dynamic_button is None:
            self.dynamic_button = named(Gtk.Button(label="Dynamic Demo Button"), "Dynamic Demo Button")
            self.dynamic_button.connect("clicked", lambda _widget: self.status("Dynamic button invoked"))
            self.dynamic_area.add(self.dynamic_button)
            self.dynamic_button.show()
            self.status("Dynamic control added")

    def remove_dynamic(self, _button):
        if self.dynamic_button is not None:
            self.dynamic_area.remove(self.dynamic_button)
            self.dynamic_button.destroy()
            self.dynamic_button = None
            self.status("Dynamic control removed")

    def open_dialog(self, _button):
        if self.dialog is not None:
            self.dialog.present()
            return
        dialog = named(Gtk.Dialog(title=DIALOG_TITLE, transient_for=self.window, modal=True), DIALOG_TITLE)
        dialog.set_default_size(320, 140)
        label = named(Gtk.Label(label="This is the demo modal dialog."), "Demo Dialog Text")
        label.set_margin_top(20)
        label.set_margin_bottom(20)
        dialog.get_content_area().add(label)
        named(dialog.add_button("Close Demo Dialog", Gtk.ResponseType.CLOSE), "Close Demo Dialog")
        dialog.connect("response", lambda widget, _response: widget.destroy())
        dialog.connect("destroy", self.on_dialog_destroy)
        self.dialog = dialog
        dialog.show_all()

    def on_dialog_destroy(self, _dialog):
        self.dialog = None


if __name__ == "__main__":
    GLib.set_prgname("agentos-gtk-sample")
    demo = Demo()
    Gtk.main()
