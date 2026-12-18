"""Generate the application icon (assets/icon.ico and assets/icon-64.rgba).

Pure Python, no dependencies: shapes are rasterized with 4x4 supersampling.
Run from the repository root: python scripts/make_icon.py
"""

import struct
import zlib
from pathlib import Path

GREEN = (46, 160, 67)
DARK_GREEN = (30, 110, 45)
WHITE = (255, 255, 255)


def in_round_rect(x, y, x0, y0, x1, y1, r):
    if not (x0 <= x <= x1 and y0 <= y <= y1):
        return False
    cx = min(max(x, x0 + r), x1 - r)
    cy = min(max(y, y0 + r), y1 - r)
    return (x - cx) ** 2 + (y - cy) ** 2 <= r * r


def in_polygon(x, y, pts):
    inside = False
    j = len(pts) - 1
    for i, (xi, yi) in enumerate(pts):
        xj, yj = pts[j]
        if (yi > y) != (yj > y) and x < (xj - xi) * (y - yi) / (yj - yi) + xi:
            inside = not inside
        j = i
    return inside


def color_at(x, y):
    """Color of the point (x, y) in a 1x1 unit square, or None if transparent."""
    if not in_round_rect(x, y, 0.02, 0.02, 0.98, 0.98, 0.2):
        return None
    color = GREEN
    # Folder: tab + body.
    if in_round_rect(x, y, 0.16, 0.24, 0.48, 0.40, 0.05) or in_round_rect(x, y, 0.16, 0.31, 0.84, 0.78, 0.06):
        color = WHITE
        # Up arrow (left) and down arrow (right) inside the folder.
        up = [(0.40, 0.40), (0.50, 0.52), (0.44, 0.52), (0.44, 0.68), (0.36, 0.68), (0.36, 0.52), (0.30, 0.52)]
        down = [(0.60, 0.70), (0.70, 0.58), (0.64, 0.58), (0.64, 0.42), (0.56, 0.42), (0.56, 0.58), (0.50, 0.58)]
        if in_polygon(x, y, up) or in_polygon(x, y, down):
            color = DARK_GREEN
    return color


def render(size, ss=4):
    out = bytearray()
    for py in range(size):
        for px in range(size):
            r = g = b = a = 0
            for sy in range(ss):
                for sx in range(ss):
                    c = color_at((px + (sx + 0.5) / ss) / size, (py + (sy + 0.5) / ss) / size)
                    if c:
                        r += c[0]
                        g += c[1]
                        b += c[2]
                        a += 1
            if a:
                out += bytes((r // a, g // a, b // a, 255 * a // (ss * ss)))
            else:
                out += b"\0\0\0\0"
    return bytes(out)


def png(size, rgba):
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)

    stride = size * 4
    raw = b"".join(b"\0" + rgba[y * stride:(y + 1) * stride] for y in range(size))
    ihdr = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")


def ico(images):
    header = struct.pack("<HHH", 0, 1, len(images))
    offset = 6 + 16 * len(images)
    entries, data = b"", b""
    for size, blob in images:
        dim = 0 if size >= 256 else size
        entries += struct.pack("<BBBBHHII", dim, dim, 0, 0, 1, 32, len(blob), offset + len(data))
        data += blob
    return header + entries + data


def main():
    assets = Path(__file__).resolve().parent.parent / "assets"
    assets.mkdir(exist_ok=True)
    images = [(s, png(s, render(s))) for s in (256, 64, 48, 32, 24, 16)]
    (assets / "icon.ico").write_bytes(ico(images))
    (assets / "icon-64.rgba").write_bytes(render(64))
    (assets / "icon-256.png").write_bytes(images[0][1])
    print("written:", ", ".join(p.name for p in sorted(assets.iterdir())))


if __name__ == "__main__":
    main()
