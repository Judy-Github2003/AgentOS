"""Render the Studio Cable mark at Windows shell sizes using Cairo and librsvg."""

from io import BytesIO
from pathlib import Path
import re
import struct

import cairo
import gi

gi.require_version("Rsvg", "2.0")
from gi.repository import Rsvg


ICON_DIR = Path(__file__).resolve().parent
LUCIDE = ICON_DIR.parents[1] / "ui/node_modules/lucide-react/dist/cjs/lucide-react.js"
# Keep the app icon tied to the same licensed Lucide Cable glyph as the sidebar.
definition = LUCIDE.read_text(encoding="utf-8").split('createLucideIcon("Cable", [', 1)[1]
paths = re.findall(r'\bd: "([^"]+)"', definition.split("]);", 1)[0])
if len(paths) != 5:
    raise ValueError("Unexpected Lucide Cable definition")
glyph = "".join(f'<path d="{path}"/>' for path in paths)


def render(size):
    # The white strokes need a little more area at taskbar sizes.
    span = size * (0.72 if size <= 24 else 0.62)
    stroke = 2.5 if size <= 24 else 1.9
    inset = (size - span) / 2
    margin = size / 32
    svg = f'''<svg xmlns="http://www.w3.org/2000/svg" width="{size}" height="{size}">
      <rect x="{margin}" y="{margin}" width="{size-2*margin}" height="{size-2*margin}"
            rx="{size * 0.22}" fill="#171717"/>
      <svg x="{inset}" y="{inset}" width="{span}" height="{span}" viewBox="0 0 24 24"
           fill="none" stroke="#fff" stroke-width="{stroke}" stroke-linecap="round"
           stroke-linejoin="round">{glyph}</svg>
    </svg>'''
    surface = cairo.ImageSurface(cairo.FORMAT_ARGB32, size, size)
    viewport = Rsvg.Rectangle()
    viewport.width = viewport.height = size
    Rsvg.Handle.new_from_data(svg.encode()).render_document(cairo.Context(surface), viewport)
    png = BytesIO()
    surface.write_to_png(png)
    return png.getvalue()


sizes = (256, 128, 96, 64, 48, 40, 32, 24, 20, 16)
entries = []
images = []
offset = 6 + 16 * len(sizes)
for size in sizes:
    png = render(size)
    entries.append(struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(png), offset))
    images.append(png)
    offset += len(png)
(ICON_DIR / "icon.ico").write_bytes(struct.pack("<HHH", 0, 1, len(sizes)) + b"".join(entries + images))
