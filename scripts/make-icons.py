#!/usr/bin/env python3
"""Makes the icons of the application from two drawings in app/icons/.

    scripts/make-icons.py        needs rsvg-convert (package librsvg2-bin, or librsvg)

icon.svg is the whole scene. icon-small.svg is the portrait alone: under 128 pixels,
nobody can read the scene. Both fill their square, and the margin is added here.
"""

import re
import struct
import subprocess
import zlib
from pathlib import Path

ICONS = Path(__file__).resolve().parent.parent / "app" / "icons"
SIDE = 1024
# Part of the square that the drawing takes. macOS expects a margin around an icon.
EVERYWHERE = 992 / 1024
MACOS = 824 / 1024


def draw(size, share=EVERYWHERE):
    """PNG image of the icon, `size` pixels wide."""
    name = "icon.svg" if size >= 128 else "icon-small.svg"
    svg = (ICONS / name).read_text(encoding="utf-8")
    side = SIDE / share
    start = (SIDE - side) / 2
    box = f'viewBox="{start:.2f} {start:.2f} {side:.2f} {side:.2f}"'
    svg, count = re.subn(r'viewBox="[^"]*"', box, svg, count=1)
    assert count == 1, f"no viewBox in {name}"
    command = ["rsvg-convert", "--width", str(size), "--height", str(size)]
    return subprocess.run(command, input=svg.encode(), stdout=subprocess.PIPE, check=True).stdout


def ico(sizes):
    images = [draw(size) for size in sizes]
    place = 6 + 16 * len(images)
    entries = b""
    for size, image in zip(sizes, images):
        side = size % 256  # 0 is 256
        entries += struct.pack("<4B2H2I", side, side, 0, 0, 1, 32, len(image), place)
        place += len(image)
    return struct.pack("<3H", 0, 1, len(images)) + entries + b"".join(images)


def channels(png):
    """Red, green, blue and alpha of a PNG image of rsvg-convert (8 bits, RGBA)."""
    data, at, width = b"", 8, 0
    while at < len(png):
        size, kind = struct.unpack(">I4s", png[at : at + 8])
        body = png[at + 8 : at + 8 + size]
        if kind == b"IHDR":
            width = struct.unpack(">I", body[:4])[0]
            assert body[8:] == bytes([8, 6, 0, 0, 0]), "not a plain RGBA image"
        elif kind == b"IDAT":
            data += body
        at += size + 12
    raw, stride = zlib.decompress(data), 4 * width
    lines, above = b"", bytes(stride)
    for start in range(0, len(raw), stride + 1):
        method, line = raw[start], bytearray(raw[start + 1 : start + 1 + stride])
        for i, value in enumerate(line):
            left = line[i - 4] if i >= 4 else 0
            up, corner = above[i], above[i - 4] if i >= 4 else 0
            near = left + up - corner
            paeth = min((left, up, corner), key=lambda one: abs(near - one))
            line[i] = (value + (0, left, up, (left + up) // 2, paeth)[method]) % 256
        above = bytes(line)
        lines += above
    return [lines[i::4] for i in range(4)]


def icns():
    parts = []
    # The smallest sizes have a format of their own: colors, then alpha.
    for size, colors, mask in ((16, b"is32", b"s8mk"), (32, b"il32", b"l8mk")):
        *rgb, alpha = channels(draw(size, MACOS))
        packed = b""
        for channel in rgb:
            for start in range(0, len(channel), 128):
                run = channel[start : start + 128]
                packed += bytes([len(run) - 1]) + run
        parts += [(colors, packed), (mask, alpha)]
    # The second ones are for the screens with twice the pixels.
    kinds = {b"ic07": 128, b"ic08": 256, b"ic09": 512, b"ic10": 1024}
    kinds |= {b"ic11": 32, b"ic12": 64, b"ic13": 256, b"ic14": 512}
    parts += [(kind, draw(size, MACOS)) for kind, size in kinds.items()]
    body = b"".join(kind + struct.pack(">I", len(data) + 8) + data for kind, data in parts)
    return b"icns" + struct.pack(">I", len(body) + 8) + body


def main():
    files = {
        "32x32.png": draw(32),
        "128x128.png": draw(128),
        "128x128@2x.png": draw(256),
        "icon.png": draw(512),
        "icon.ico": ico([32, 16, 24, 48, 64, 256]),
        "icon.icns": icns(),
        # First screen of the application, where nothing is around it.
        "../ui/logo.png": draw(256, 1),
    }
    for name, data in files.items():
        (ICONS / name).write_bytes(data)
        print(f"{name}: {len(data)} bytes")


main()
