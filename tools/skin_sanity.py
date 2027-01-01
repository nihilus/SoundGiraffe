#!/usr/bin/env python3
"""Read-only inspector for SoundGiraffe .wsz/.zip skins and .sgskin palettes.

Prints the palette and bitmap entries the way src/skins.rs would load them, and
flags metadata that the loader ignores (for example <color key=...> declarations
or embedded .sgskin files inside a .wsz archive). Nothing is written or extracted.
"""

import argparse
import json
import re
import struct
import sys
import zipfile
from pathlib import Path

PALETTE_FIELDS = (
    "name",
    "author",
    "dark",
    "chrome",
    "panel",
    "raised",
    "lcd_bg",
    "lcd_fg",
    "accent",
    "text",
    "bevel_light",
    "bevel_dark",
)

CLASSIC_DEFAULTS = {
    "name": "Winamp Classic",
    "author": "SoundGiraffe",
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

HEX_RE = re.compile(r"#[0-9A-Fa-f]{6}")
COLOR_TAG_RE = re.compile(
    r'<color\s+key="([^"]+)"\s+value="(#[0-9A-Fa-f]{6})"',
    re.IGNORECASE,
)


def hex_color(value):
    return isinstance(value, str) and bool(HEX_RE.fullmatch(value.strip()))


def bmp_size(data):
    if len(data) < 26 or data[:2] != b"BM":
        return None
    dib = struct.unpack_from("<I", data, 14)[0]
    if dib == 12:
        w, h = struct.unpack_from("<HH", data, 18)
    elif dib >= 40 and len(data) >= 26:
        w, h = struct.unpack_from("<ii", data, 18)
    else:
        return None
    return (abs(w), abs(h))


def png_size(data):
    if len(data) < 24 or data[:8] != b"\x89PNG\r\n\x1a\n" or data[12:16] != b"IHDR":
        return None
    w, h = struct.unpack_from(">II", data, 16)
    return (w, h)


def image_size(data, ext):
    if ext == "BMP":
        return bmp_size(data)
    if ext == "PNG":
        return png_size(data)
    return None


def parse_skin_metadata(text, palette):
    """Mirror src/skins.rs::parse_skin_metadata, returning ignored <color> tags."""
    ignored = {}
    for line in text.splitlines():
        lower = line.lower()
        if "<name>" in lower or lower.startswith("name="):
            if ">" in line:
                value = line.split(">", 1)[1].split("<", 1)[0]
            elif "=" in line:
                value = line.split("=", 1)[1]
            else:
                value = ""
            value = value.strip().strip('"')
            if value:
                palette["name"] = value
        if "author" in lower:
            if ">" in line:
                value = line.split(">", 1)[1].split("<", 1)[0]
            elif "=" in line:
                value = line.split("=", 1)[1]
            else:
                value = ""
            value = value.strip().strip('"')
            if value:
                palette["author"] = value
        if "lcd" in lower or "display" in lower:
            found = HEX_RE.search(line)
            if found:
                palette["lcd_bg"] = found.group(0)
        if "text" in lower or "foreground" in lower:
            found = HEX_RE.search(line)
            if found:
                palette["lcd_fg"] = found.group(0)
        for key, value in COLOR_TAG_RE.findall(line):
            if key.lower() in PALETTE_FIELDS:
                ignored[key.lower()] = value
    return ignored


def print_palette(palette, source):
    print(f"Palette ({source}):")
    for field in PALETTE_FIELDS:
        value = palette.get(field)
        if value is None:
            continue
        suffix = ""
        if field not in ("name", "author", "dark") and not hex_color(value):
            suffix = "  [INVALID HEX -> Color32::GRAY]"
        print(f"  {field:12s} {value}{suffix}")


def inspect_sgskin(path):
    data = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(data, dict):
        raise ValueError("palette is not a JSON object")
    palette = dict(CLASSIC_DEFAULTS)
    palette.update({k: v for k, v in data.items() if k in PALETTE_FIELDS})
    print_palette(palette, "JSON palette")
    known = set(PALETTE_FIELDS)
    extra = sorted(set(data) - known)
    if extra:
        print(f"  ignored JSON keys: {', '.join(extra)}")
    print("Bitmaps: none (palette-only .sgskin)")
    return 0


def inspect_archive(path):
    with zipfile.ZipFile(path) as archive:
        bad = archive.testzip()
        if bad is not None:
            raise ValueError(f"corrupt ZIP entry: {bad}")

        palette = dict(CLASSIC_DEFAULTS)
        metadata_text = None
        bitmaps = []
        others = []
        embedded_palettes = []
        for info in archive.infolist():
            if info.is_dir():
                continue
            name = info.filename.rsplit("/", 1)[-1]
            upper = name.upper()
            if upper in ("SKIN.XML", "SKIN.INI"):
                metadata_text = archive.read(info).decode("utf-8", "replace")
            elif upper.endswith((".BMP", ".PNG")):
                data = archive.read(info)
                ext = upper.rsplit(".", 1)[1]
                dims = image_size(data, ext)
                loaded = dims is not None and dims[0] <= 4096 and dims[1] <= 4096
                bitmaps.append((name, ext, len(data), dims, loaded))
            elif upper.endswith((".SGSKIN", ".JSON")):
                embedded_palettes.append(name)
            else:
                others.append((name, info.file_size))

        ignored = {}
        if metadata_text is not None:
            ignored = parse_skin_metadata(metadata_text, palette)
            if not bitmaps and palette["name"] == CLASSIC_DEFAULTS["name"]:
                palette["name"] = path.stem
        elif not bitmaps:
            palette["name"] = path.stem

        print_palette(palette, "Winamp Classic base + skin.xml/skin.ini")
        if ignored:
            print("  <color key=...> declarations IGNORED by src/skins.rs:")
            for key, value in sorted(ignored.items()):
                print(f"    {key:12s} {value}")
        if ignored or metadata_text is None:
            print("  note: .wsz/.zip XML/INI cannot set 'dark'; loader leaves it False")

        print(f"Bitmaps ({len(bitmaps)} entries; only MAIN.BMP is rendered):")
        if not bitmaps:
            print("  (none)")
        for name, ext, size, dims, loaded in sorted(bitmaps, key=lambda b: b[0].upper()):
            status = []
            if not loaded:
                status.append("UNREADABLE or >4096px -> skipped by loader")
            elif name.upper() == "MAIN.BMP":
                status.append("substituted on classic deck")
            else:
                status.append("retained in SkinPack, not rendered")
            dim_text = f"{dims[0]}x{dims[1]}" if dims else "unknown size"
            print(f"  {name:24s} {ext:4s} {dim_text:12s} {size:8d} bytes  [{', '.join(status)}]")

        if embedded_palettes:
            print("Embedded palette entries IGNORED by src/skins.rs::load_zip:")
            for name in embedded_palettes:
                print(f"  {name}")
        if others:
            print("Other entries:")
            for name, size in others:
                print(f"  {name:24s} {size:8d} bytes")
    return 0


def inspect(path):
    ext = path.suffix.lower()
    print(f"== {path} ({ext.lstrip('.')}) ==")
    try:
        if ext in (".sgskin", ".json"):
            return inspect_sgskin(path)
        if ext in (".wsz", ".zip"):
            return inspect_archive(path)
        print(f"  SKIP: unsupported extension (expected .wsz, .zip, .sgskin, .json)")
        return 0
    except (OSError, ValueError, KeyError, UnicodeDecodeError, json.JSONDecodeError, zipfile.BadZipFile) as exc:
        print(f"  ERROR: {exc}")
        return 1


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "paths",
        nargs="*",
        type=Path,
        help="skin files to inspect (default: tools/skins/*)",
    )
    args = parser.parse_args()
    paths = args.paths
    if not paths:
        default_dir = Path(__file__).resolve().parent / "skins"
        paths = sorted(p for p in default_dir.iterdir() if p.is_file()) if default_dir.is_dir() else []
    if not paths:
        print(f"No skin files found in {Path(__file__).resolve().parent / 'skins'}")
        return 1
    status = 0
    for i, path in enumerate(paths):
        if i:
            print()
        status |= inspect(path)
    return status


if __name__ == "__main__":
    sys.exit(main())
