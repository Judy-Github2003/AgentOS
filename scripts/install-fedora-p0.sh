#!/usr/bin/env bash
set -euo pipefail

. /etc/os-release
if [[ "$ID" != fedora ]]; then
    printf 'Run this installer inside Fedora.\n' >&2
    exit 1
fi

packages=(
    python3 python3-gobject python3-pyatspi python3-mcp
    gtk3 at-spi2-core dbus-daemon gobject-introspection
    xorg-x11-server-Xvfb xorg-x11-xauth openbox
    xdotool xwd ImageMagick dejavu-sans-fonts
)

if [[ $EUID -eq 0 ]]; then
    dnf -y --setopt=install_weak_deps=False install "${packages[@]}"
else
    sudo dnf -y --setopt=install_weak_deps=False install "${packages[@]}"
fi

for program in python3 Xvfb xauth openbox xdotool xwd magick dbus-daemon dbus-send; do
    command -v "$program" >/dev/null
done

rpm -q -- "${packages[@]}"
python3 -c 'import gi, mcp, pyatspi; gi.require_version("Gtk", "3.0"); from gi.repository import Gtk; assert Gtk.get_major_version() == 3'
