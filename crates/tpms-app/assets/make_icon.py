#!/usr/bin/env python3
"""Draw the TPMS Workbench icon and write both binary forms used by tpms-app.

Outputs, next to this script:
  icon.ico      Windows icon: PNG-compressed frames at 16, 24, 32, 48, 64 and 256 px
  icon-64.rgba  raw 64x64 RGBA pixels for the egui window icon (ViewportBuilder::with_icon)

Design: a rounded square with a vertical blue gradient (top #4C8DFF, bottom #1B4FD8,
from the light-theme accent family) and a bold white "T". Shapes stay legible at 16 px.

Pure standard library; deterministic, so re-running reproduces the same bytes.
Usage: python make_icon.py
"""

import struct
import zlib
from pathlib import Path

HERE = Path(__file__).resolve().parent
SIZES = [16, 24, 32, 48, 64, 256]
SUPERSAMPLE = 4
TOP = (0x4C, 0x8D, 0xFF)
BOTTOM = (0x1B, 0x4F, 0xD8)
WHITE = (0xFF, 0xFF, 0xFF)

# Geometry as fractions of the icon side, in a y-down coordinate system.
RADIUS = 0.22
BAR = (0.21, 0.245, 0.79, 0.385)  # x0, y0, x1, y1
STEM = (0.435, 0.245, 0.565, 0.765)
BAR_CORNER = 0.06
STEM_CORNER = 0.065


def inside_rounded_rect(x, y, rect, radius):
    x0, y0, x1, y1 = rect
    cx = min(max(x, x0 + radius), x1 - radius)
    cy = min(max(y, y0 + radius), y1 - radius)
    if x0 + radius <= x <= x1 - radius or y0 + radius <= y <= y1 - radius:
        return x0 <= x <= x1 and y0 <= y <= y1
    return (x - cx) ** 2 + (y - cy) ** 2 <= radius**2


def cover(x, y, rect, radius):
    return inside_rounded_rect(x, y, rect, radius)


def render(size):
    """Return size*size RGBA bytes, supersampled for antialiasing."""
    big = size * SUPERSAMPLE
    accum = [[[0.0, 0.0, 0.0, 0.0] for _ in range(big)] for _ in range(big)]
    for py in range(big):
        for px in range(big):
            u = (px + 0.5) / big
            v = (py + 0.5) / big
            pixel = accum[py][px]
            if not cover(u, v, (0.0, 0.0, 1.0, 1.0), RADIUS):
                continue
            # Background gradient, top to bottom.
            r = TOP[0] + (BOTTOM[0] - TOP[0]) * v
            g = TOP[1] + (BOTTOM[1] - TOP[1]) * v
            b = TOP[2] + (BOTTOM[2] - TOP[2]) * v
            if cover(u, v, BAR, BAR_CORNER) or cover(u, v, STEM, STEM_CORNER):
                r, g, b = WHITE
            pixel[0], pixel[1], pixel[2], pixel[3] = r, g, b, 255.0

    out = bytearray()
    n = SUPERSAMPLE * SUPERSAMPLE
    for y in range(size):
        for x in range(size):
            r = g = b = a = 0.0
            for sy in range(SUPERSAMPLE):
                for sx in range(SUPERSAMPLE):
                    p = accum[y * SUPERSAMPLE + sy][x * SUPERSAMPLE + sx]
                    r += p[0]
                    g += p[1]
                    b += p[2]
                    a += p[3]
            out += bytes((round(r / n), round(g / n), round(b / n), round(a / n)))
    return bytes(out)


def png_encode(width, height, rgba):
    def chunk(kind, payload):
        return (
            struct.pack(">I", len(payload))
            + kind
            + payload
            + struct.pack(">I", zlib.crc32(kind + payload) & 0xFFFFFFFF)
        )

    raw = bytearray()
    stride = width * 4
    for y in range(height):
        raw.append(0)  # filter: none
        raw += rgba[y * stride : (y + 1) * stride]
    header = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", header)
        + chunk(b"IDAT", zlib.compress(bytes(raw), 9))
        + chunk(b"IEND", b"")
    )


def write_ico(path, frames):
    count = len(frames)
    header = struct.pack("<HHH", 0, 1, count)
    offset = 6 + 16 * count
    entries = bytearray()
    payload = bytearray()
    for size, png in frames:
        dimension = 0 if size >= 256 else size
        entries += struct.pack(
            "<BBBBHHII", dimension, dimension, 0, 0, 1, 32, len(png), offset
        )
        payload += png
        offset += len(png)
    path.write_bytes(header + bytes(entries) + bytes(payload))


def main():
    frames = []
    for size in SIZES:
        rgba = render(size)
        frames.append((size, png_encode(size, size, rgba)))
        if size == 64:
            (HERE / "icon-64.rgba").write_bytes(rgba)
    write_ico(HERE / "icon.ico", frames)
    print(f"icon.ico: {len(SIZES)} frames, {(HERE / 'icon.ico').stat().st_size} bytes")
    print(f"icon-64.rgba: {(HERE / 'icon-64.rgba').stat().st_size} bytes")


if __name__ == "__main__":
    main()
