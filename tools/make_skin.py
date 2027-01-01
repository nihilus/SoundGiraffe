#!/usr/bin/env python3
"""Generate a Winamp classic .wsz skin and a portable .sgskin palette.

Pillow is used to encode the BMPs when installed; otherwise 24-bit BMP bytes
are written directly with struct, so the script has no required dependencies.
"""

import argparse
import io
import json
import struct
import xml.etree.ElementTree as ET
import zipfile
from pathlib import Path

try:
    from PIL import Image
except ImportError:
    Image = None

PALETTE = {
    "name": "SoundGiraffe Classic",
    "author": "SoundGiraffe Contributors",
    "dark": False,
    "chrome": "#6E727A",
    "panel": "#5A5E66",
    "raised": "#8A8F98",
    "lcd_bg": "#0A120A",
    "lcd_fg": "#5BEB5B",
    "accent": "#7AD86E",
    "text": "#F2F2EE",
    "bevel_light": "#B4BAC2",
    "bevel_dark": "#363940",
}

MIDNIGHT = {
    "name": "SoundGiraffe Midnight",
    "author": "SoundGiraffe Contributors",
    "dark": True,
    "chrome": "#2E3540",
    "panel": "#202732",
    "raised": "#3A4350",
    "lcd_bg": "#08100B",
    "lcd_fg": "#62F2A2",
    "accent": "#6EC2FF",
    "text": "#E6EDF5",
    "bevel_light": "#626F80",
    "bevel_dark": "#12161D",
}

SEGMENTS = {
    "0": "abcdef",
    "1": "bc",
    "2": "abged",
    "3": "abgcd",
    "4": "fgbc",
    "5": "afgcd",
    "6": "afgecd",
    "7": "abc",
    "8": "abcdefg",
    "9": "abfgcd",
}


def hex_rgb(value):
    s = value.lstrip("#")
    return tuple(int(s[i : i + 2], 16) for i in (0, 2, 4))


def scale(rgb, factor):
    return tuple(max(0, min(255, round(c * factor))) for c in rgb)


def encode_bmp(width, height, pixels):
    """Encode RGB pixels as a 24-bit uncompressed BMP."""
    if Image is not None:
        out = io.BytesIO()
        Image.frombytes("RGB", (width, height), bytes(pixels)).save(out, format="BMP")
        return out.getvalue()

    stride = ((width * 3 + 3) // 4) * 4
    pixel_offset = 14 + 40
    image_size = stride * height
    header = struct.pack("<2sIHHI", b"BM", pixel_offset + image_size, 0, 0, pixel_offset)
    dib = struct.pack(
        "<IiiHHIIiiII",
        40,
        width,
        height,
        1,
        24,
        0,
        image_size,
        2835,
        2835,
        0,
        0,
    )
    rows = []
    for y in range(height - 1, -1, -1):
        row = bytearray()
        for x in range(width):
            r, g, b = pixels[(y * width + x) * 3 : (y * width + x) * 3 + 3]
            row.extend((b, g, r))
        row.extend(b"\0" * (stride - width * 3))
        rows.append(bytes(row))
    return header + dib + b"".join(rows)


class Canvas:
    def __init__(self, width, height, color):
        self.width = width
        self.height = height
        self.pixels = bytearray(bytes(color) * (width * height))

    def set(self, x, y, color):
        if 0 <= x < self.width and 0 <= y < self.height:
            i = (y * self.width + x) * 3
            self.pixels[i : i + 3] = bytes(color)

    def rect(self, x, y, w, h, color):
        data = bytes(color) * w
        for yy in range(max(0, y), min(self.height, y + h)):
            i = (yy * self.width + max(0, x)) * 3
            self.pixels[i : i + len(data)] = data

    def frame(self, x, y, w, h, color):
        self.rect(x, y, w, 1, color)
        self.rect(x, y + h - 1, w, 1, color)
        self.rect(x, y, 1, h, color)
        self.rect(x + w - 1, y, 1, h, color)

    def bevel(self, x, y, w, h, light, dark):
        self.rect(x, y, w, 1, light)
        self.rect(x, y, 1, h, light)
        self.rect(x, y + h - 1, w, 1, dark)
        self.rect(x + w - 1, y, 1, h, dark)

    def digit(self, x, y, char, color):
        on = SEGMENTS.get(char, "")
        horiz = {"a": (1, 0, 6), "g": (1, 7, 6), "d": (1, 14, 6)}
        vert = {
            "f": (0, 1, 7),
            "b": (7, 1, 7),
            "e": (0, 8, 7),
            "c": (7, 8, 7),
        }
        for seg in on:
            if seg in horiz:
                dx, dy, length = horiz[seg]
                self.rect(x + dx, y + dy, length, 1, color)
            else:
                dx, dy, length = vert[seg]
                self.rect(x + dx, y + dy, 1, length, color)

    def to_bmp(self):
        return encode_bmp(self.width, self.height, self.pixels)


def main_bitmap(p):
    chrome, panel, raised = hex_rgb(p["chrome"]), hex_rgb(p["panel"]), hex_rgb(p["raised"])
    lcd_bg, lcd_fg = hex_rgb(p["lcd_bg"]), hex_rgb(p["lcd_fg"])
    accent = hex_rgb(p["accent"])
    light, dark = hex_rgb(p["bevel_light"]), hex_rgb(p["bevel_dark"])

    c = Canvas(275, 116, chrome)
    c.bevel(0, 0, 275, 116, light, dark)
    c.rect(6, 6, 263, 104, panel)
    c.bevel(6, 6, 263, 104, light, dark)
    c.rect(10, 10, 255, 14, raised)
    c.bevel(10, 10, 255, 14, light, dark)
    c.rect(14, 14, 60, 6, accent)

    c.rect(24, 28, 228, 24, lcd_bg)
    c.frame(24, 28, 228, 24, dark)
    glow = scale(lcd_fg, 0.28)
    for i, ch in enumerate("012345"):
        dx = 34 + i * 14
        c.digit(dx, 32, ch, glow)
        c.digit(dx, 32, ch, lcd_fg)
    c.rect(34, 48, 74, 1, scale(lcd_fg, 0.5))

    for i in range(5):
        x = 24 + i * 47
        c.rect(x, 62, 40, 26, raised)
        c.bevel(x, 62, 40, 26, light, dark)
        c.rect(x + 8, 72, 24, 6, accent if i == 1 else panel)
    c.rect(24, 94, 228, 9, lcd_bg)
    c.bevel(24, 94, 228, 9, dark, light)
    c.rect(96, 96, 24, 5, accent)
    return c.to_bmp()


def eq_bitmap(p):
    chrome, panel, raised = hex_rgb(p["chrome"]), hex_rgb(p["panel"]), hex_rgb(p["raised"])
    lcd_bg, accent = hex_rgb(p["lcd_bg"]), hex_rgb(p["accent"])
    light, dark = hex_rgb(p["bevel_light"]), hex_rgb(p["bevel_dark"])
    fg = hex_rgb(p["lcd_fg"])

    c = Canvas(275, 116, chrome)
    c.bevel(0, 0, 275, 116, light, dark)
    c.rect(6, 6, 263, 104, panel)
    c.bevel(6, 6, 263, 104, light, dark)
    c.rect(10, 10, 255, 14, raised)
    c.bevel(10, 10, 255, 14, light, dark)
    c.rect(14, 14, 44, 6, accent)

    for band in range(10):
        x = 30 + band * 23
        c.rect(x, 30, 9, 62, lcd_bg)
        c.frame(x, 30, 9, 62, dark)
        knob = 30 + ((band * 7) % 50)
        c.rect(x + 1, knob, 7, 4, accent)
        c.rect(x + 3, 96, 5, 8, raised)
        c.bevel(x + 3, 96, 5, 8, light, dark)

    for x in (14, 240):
        c.rect(x, 44, 21, 48, raised)
        c.bevel(x, 44, 21, 48, light, dark)
        c.rect(x + 6, 64, 9, 3, fg)
    return c.to_bmp()


def playpaus_bitmap(p):
    raised, accent = hex_rgb(p["raised"]), hex_rgb(p["accent"])
    light, dark = hex_rgb(p["bevel_light"]), hex_rgb(p["bevel_dark"])
    c = Canvas(144, 92, hex_rgb(p["chrome"]))
    c.bevel(0, 0, 144, 92, light, dark)
    for row in range(2):
        for col in range(3):
            x, y = col * 48, row * 46
            c.rect(x + 2, y + 2, 44, 42, raised)
            c.bevel(x + 2, y + 2, 44, 42, light, dark)
            cx, cy = x + 18, y + 13
            if col == 0:
                for dy in range(18):
                    c.rect(cx + dy // 2, cy + 9 - dy // 2, 18 - dy, 1, accent)
            elif col == 1:
                c.rect(cx + 2, cy, 4, 18, accent)
                c.rect(cx + 11, cy, 4, 18, accent)
            else:
                c.rect(cx + 1, cy + 1, 16, 16, accent)
    return c.to_bmp()


def posbar_bitmap(p):
    lcd_bg, accent = hex_rgb(p["lcd_bg"]), hex_rgb(p["accent"])
    light, dark = hex_rgb(p["bevel_light"]), hex_rgb(p["bevel_dark"])
    c = Canvas(248, 10, lcd_bg)
    c.bevel(0, 0, 248, 10, dark, light)
    c.rect(84, 2, 32, 6, accent)
    c.bevel(84, 2, 32, 6, light, dark)
    return c.to_bmp()


def skin_xml(p):
    colors = "\n".join(
        f'  <color key="{key}" value="{p[key]}"/>'
        for key in ("chrome", "panel", "raised", "accent", "bevel_light", "bevel_dark")
    )
    return (
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        "<WinampSkin>\n"
        f"  <name>{p['name']}</name>\n"
        f"  <author>{p['author']}</author>\n"
        f"{colors}\n"
        f"  <lcd color=\"{p['lcd_bg']}\"/>\n"
        f"  <text color=\"{p['lcd_fg']}\"/>\n"
        "</WinampSkin>\n"
    )


def generate(out_dir, palette, stem):
    out_dir.mkdir(parents=True, exist_ok=True)
    wsz_path = out_dir / f"{stem}.wsz"
    sgskin_path = out_dir / f"{stem}.sgskin"

    xml = skin_xml(palette)
    bitmaps = {
        "MAIN.BMP": main_bitmap(palette),
        "EQMAIN.BMP": eq_bitmap(palette),
        "PLAYPAUS.BMP": playpaus_bitmap(palette),
        "POSBAR.BMP": posbar_bitmap(palette),
    }
    with zipfile.ZipFile(wsz_path, "w", zipfile.ZIP_DEFLATED) as archive:
        archive.writestr("skin.xml", xml.encode("utf-8"))
        for name, data in bitmaps.items():
            archive.writestr(name, data)
        archive.writestr(f"{stem}.sgskin", json.dumps(palette, indent=2) + "\n")
    sgskin_path.write_text(json.dumps(palette, indent=2) + "\n", encoding="utf-8")

    with zipfile.ZipFile(wsz_path) as archive:
        bad = archive.testzip()
        if bad is not None:
            raise RuntimeError(f"corrupt entry in {wsz_path}: {bad}")
        names = archive.namelist()
        root = ET.fromstring(archive.read("skin.xml"))
        for name, data in bitmaps.items():
            if archive.read(name)[:2] != b"BM":
                raise RuntimeError(f"{name} is not a BMP")
        assert root.findtext("name") == palette["name"]
        assert root.findtext("author") == palette["author"]
    assert json.loads(sgskin_path.read_text(encoding="utf-8")) == palette
    return wsz_path, sgskin_path, names


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out-dir", type=Path, default=Path(__file__).resolve().parent / "skins")
    parser.add_argument("--stem", default="soundgiraffe-demo")
    parser.add_argument("--name", default=PALETTE["name"])
    parser.add_argument("--author", default=PALETTE["author"])
    parser.add_argument("--midnight", action="store_true", help="use the dark palette")
    args = parser.parse_args()

    palette = dict(MIDNIGHT if args.midnight else PALETTE)
    palette["name"] = args.name
    palette["author"] = args.author
    if args.midnight and args.stem == "soundgiraffe-demo":
        args.stem = "soundgiraffe-midnight"

    wsz_path, sgskin_path, names = generate(args.out_dir, palette, args.stem)
    print(f"BMP encoder: {'Pillow' if Image is not None else 'struct (manual)'}")
    print(f"Wrote {wsz_path}")
    print(f"Wrote {sgskin_path}")
    print(f"Verified {wsz_path.name} with zipfile: testzip=OK, entries={names}")


if __name__ == "__main__":
    main()
