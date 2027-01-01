#!/usr/bin/env python3
"""Validate assets referenced by README.md, packaging and shipped examples.

Read-only, stdlib-only checker for PNG/SVG/ICO/ICNS, .wsz/.sgskin skins and the
example native plugin. Prints a PASS/FAIL line per asset and exits 1 on failure.
"""

import json
import re
import struct
import sys
import xml.etree.ElementTree as ET
import zipfile
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PNG_SIGNATURE = b"\x89PNG\r\n\x1a\n"
ELF_SIGNATURE = b"\x7fELF"

SCREENSHOT_SIZES = {
    "desktop-modern-dark.png": (1440, 900),
    "desktop-winamp-classic.png": (1100, 980),
    "desktop-chrome.png": (1100, 980),
    "android-phone.png": (440, 940),
    "android-auto.png": (1024, 640),
}
ICON_SIZES = (16, 22, 24, 32, 48, 64)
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
HEX_COLOR = re.compile(r"#[0-9A-Fa-f]{6}\Z")
LINK_RE = re.compile(r"!?\[[^\]]*\]\(([^)]+)\)")

passed = 0
failed = 0


def check(label, validate):
    global passed, failed
    try:
        detail = validate()
    except (OSError, ValueError, KeyError, TypeError, UnicodeDecodeError,
            json.JSONDecodeError, zipfile.BadZipFile, ET.ParseError,
            struct.error, SyntaxError) as exc:
        failed += 1
        print(f"FAIL  {label}: {exc}")
        return False
    passed += 1
    print(f"PASS  {label}" + (f" ({detail})" if detail else ""))
    return True


def relpath(path):
    try:
        return path.relative_to(ROOT).as_posix()
    except ValueError:
        return str(path)


def png_info(data):
    if not data.startswith(PNG_SIGNATURE):
        raise ValueError("bad PNG signature")
    offset = 8
    width = height = None
    saw_iend = False
    while offset < len(data):
        if offset + 12 > len(data):
            raise ValueError("truncated PNG chunk header")
        length = struct.unpack_from(">I", data, offset)[0]
        kind = data[offset + 4:offset + 8]
        end = offset + 12 + length
        if end > len(data):
            raise ValueError(f"truncated PNG chunk {kind!r}")
        crc = zlib.crc32(data[offset + 4:offset + 8 + length]) & 0xFFFFFFFF
        if crc != struct.unpack_from(">I", data, end - 4)[0]:
            raise ValueError(f"bad CRC in PNG chunk {kind!r}")
        if kind == b"IHDR":
            if width is not None or length != 13:
                raise ValueError("invalid or duplicate IHDR")
            width, height, depth, color, comp, filt, interlace = struct.unpack(
                ">IIBBBBB", data[offset + 8:offset + 21]
            )
            if not width or not height or width > 65536 or height > 65536:
                raise ValueError(f"invalid IHDR dimensions {width}x{height}")
            if depth not in (1, 2, 4, 8, 16) or color not in (0, 2, 3, 4, 6):
                raise ValueError("invalid IHDR depth or colour type")
            if comp or filt or interlace not in (0, 1):
                raise ValueError("invalid IHDR compression, filter or interlace")
        elif kind == b"IEND":
            if length:
                raise ValueError("invalid IEND length")
            saw_iend = True
            break
        elif width is None:
            raise ValueError("IHDR is not the first PNG chunk")
        offset = end
    if width is None or not saw_iend:
        raise ValueError("missing IHDR or IEND")
    return width, height


def bmp_info(data):
    if len(data) < 26 or data[:2] != b"BM":
        raise ValueError("bad BMP signature")
    dib = struct.unpack_from("<I", data, 14)[0]
    if dib == 12:
        width, height = struct.unpack_from("<HH", data, 18)
    elif dib >= 40:
        width, height = struct.unpack_from("<ii", data, 18)
    else:
        raise ValueError(f"unsupported BMP DIB header size {dib}")
    width, height = abs(width), abs(height)
    if not width or not height:
        raise ValueError("invalid BMP dimensions")
    return width, height


def expect_png(path, expected=None, min_dim=1, max_dim=65536):
    width, height = png_info(path.read_bytes())
    if expected is not None and (width, height) != expected:
        exp_w, exp_h = expected
        raise ValueError(f"expected {exp_w}x{exp_h}, got {width}x{height}")
    if not min_dim <= width <= max_dim or not min_dim <= height <= max_dim:
        raise ValueError(f"implausible PNG dimensions {width}x{height}")
    return f"{width}x{height}"


def readme_links():
    text = (ROOT / "README.md").read_text(encoding="utf-8")
    targets = []
    for match in LINK_RE.finditer(text):
        link = match.group(1).strip().strip("<>").split()[0]
        if link.startswith(("http://", "https://", "mailto:", "#")):
            continue
        target = ROOT / link.split("#", 1)[0]
        if target not in targets:
            targets.append(target)
    if not targets:
        raise ValueError("no local links found in README.md")
    missing = [relpath(t) for t in targets if not t.is_file()]
    if missing:
        raise ValueError("missing link target(s): " + ", ".join(missing))
    return f"{len(targets)} local link(s) exist"


def screenshot(path, expected):
    if expected is None:
        raise ValueError("no expected dimensions in SCREENSHOT_SIZES")
    return expect_png(path, expected)


def freedesktop_icon(path):
    return expect_png(path, (512, 512))


def macos_window_icon(path):
    return expect_png(path, (1024, 1024))


def themed_icon(path):
    size = int(path.stem)
    return expect_png(path, (size, size))


def themed_icon_set():
    directory = ROOT / "packaging/icons"
    actual = {p.stem for p in directory.glob("*.png")}
    missing = sorted(str(s) for s in ICON_SIZES if str(s) not in actual)
    if missing:
        raise ValueError("missing icon size(s): " + ", ".join(missing))
    return f"sizes {', '.join(str(s) for s in ICON_SIZES)}"


def ico_file(path):
    data = path.read_bytes()
    if len(data) < 6:
        raise ValueError("too short for ICO header")
    reserved, kind, count = struct.unpack_from("<HHH", data)
    if reserved != 0 or kind != 1:
        raise ValueError(f"bad ICO header (reserved={reserved}, type={kind})")
    if count < 7:
        raise ValueError(f"expected at least 7 images, found {count}")
    for index in range(count):
        entry_offset = 6 + 16 * index
        if entry_offset + 16 > len(data):
            raise ValueError(f"truncated directory entry {index}")
        width, height, colors, reserved2, planes, bpp, size, offset = struct.unpack_from(
            "<BBBBHHII", data, entry_offset
        )
        if size == 0 or offset + size > len(data):
            raise ValueError(f"image {index} extends past end of file")
        payload = data[offset:offset + size]
        if payload.startswith(PNG_SIGNATURE):
            png_info(payload)
        elif payload.startswith(b"BM"):
            bmp_info(payload)
        else:
            raise ValueError(f"image {index} is neither PNG nor BMP")
    return f"{count} images"


def icns_file(path):
    data = path.read_bytes()
    if data[:4] != b"icns":
        raise ValueError("bad ICNS magic")
    declared = struct.unpack_from(">I", data, 4)[0]
    if declared < 16 or declared > len(data):
        raise ValueError(f"invalid ICNS size {declared} (file is {len(data)} bytes)")
    offset = 8
    chunks = []
    while offset < declared:
        if offset + 8 > declared:
            raise ValueError("truncated ICNS chunk header")
        kind = data[offset:offset + 4]
        size = struct.unpack_from(">I", data, offset + 4)[0]
        if size < 8 or offset + size > declared:
            raise ValueError(f"invalid ICNS chunk {kind!r} size {size}")
        payload = data[offset + 8:offset + size]
        if payload.startswith(PNG_SIGNATURE):
            png_info(payload)
        chunks.append(kind)
        offset += size
    if not chunks:
        raise ValueError("no ICNS chunks")
    return f"{len(chunks)} chunks"


def svg_file(path):
    root = ET.parse(path).getroot()
    if root.tag.rsplit("}", 1)[-1] != "svg":
        raise ValueError(f"root element is <{root.tag}>, expected <svg>")
    return root.attrib.get("viewBox", "no viewBox")


def wsz_file(path):
    with zipfile.ZipFile(path) as archive:
        bad = archive.testzip()
        if bad is not None:
            raise ValueError(f"corrupt ZIP entry {bad}")
        names = archive.namelist()
        if not any(n.rsplit("/", 1)[-1].upper() == "SKIN.XML" for n in names):
            raise ValueError("missing skin.xml")
        for name in names:
            if name.rsplit("/", 1)[-1].upper() == "SKIN.XML":
                ET.fromstring(archive.read(name))
        bitmaps = [n for n in names if n.upper().endswith((".BMP", ".PNG"))]
        if not bitmaps:
            raise ValueError("no BMP/PNG bitmaps")
        for name in bitmaps:
            data = archive.read(name)
            if name.upper().endswith(".BMP"):
                bmp_info(data)
            else:
                png_info(data)
        return f"skin.xml + {len(bitmaps)} bitmap(s)"


def sgskin_file(path):
    data = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(data, dict):
        raise ValueError("palette is not a JSON object")
    missing = [key for key in PALETTE_FIELDS if key not in data]
    if missing:
        raise ValueError("missing palette key(s): " + ", ".join(missing))
    if not isinstance(data["dark"], bool):
        raise ValueError("'dark' is not a boolean")
    for key in PALETTE_FIELDS:
        if key == "dark":
            continue
        value = data[key]
        if not isinstance(value, str) or not value.strip():
            raise ValueError(f"'{key}' is not a non-empty string")
        if key not in ("name", "author") and not HEX_COLOR.fullmatch(value):
            raise ValueError(f"'{key}' is not #RRGGBB: {value}")
    return f"{len(PALETTE_FIELDS)} palette keys"


def elf_file(path):
    data = path.read_bytes()
    if len(data) < 16 or not data.startswith(ELF_SIGNATURE):
        raise ValueError("bad ELF magic")
    if data[4] not in (1, 2) or data[5] not in (1, 2):
        raise ValueError("invalid ELF class or endianness")
    return f"{len(data)} bytes"


def check_glob(pattern, fn, minimum=1):
    def presence():
        paths = sorted(ROOT.glob(pattern))
        if len(paths) < minimum:
            raise ValueError(f"expected at least {minimum} file(s), found {len(paths)}")
        return f"{len(paths)} file(s)"

    if not check(pattern, presence):
        return
    for path in sorted(ROOT.glob(pattern)):
        check(relpath(path), lambda p=path: fn(p))


def main():
    print("SoundGiraffe asset check")
    print(f"Root: {ROOT}\n")

    check("README.md local links", readme_links)

    print("\n== Screenshots ==")
    screenshot_dir = ROOT / "docs/screenshots"
    for name in sorted(set(SCREENSHOT_SIZES) | {p.name for p in screenshot_dir.glob("*.png")}):
        path = screenshot_dir / name
        check(relpath(path), lambda p=path: screenshot(p, SCREENSHOT_SIZES.get(p.name)))

    print("\n== Icons ==")
    check("docs/icon.png", lambda: freedesktop_icon(ROOT / "docs/icon.png"))
    check("packaging/macos/icon.png", lambda: macos_window_icon(ROOT / "packaging/macos/icon.png"))
    check("packaging/icons/*.png size set", themed_icon_set)
    check_glob("packaging/icons/*.png", themed_icon)
    check("packaging/windows/soundgiraffe.ico", lambda: ico_file(ROOT / "packaging/windows/soundgiraffe.ico"))
    check("packaging/macos/soundgiraffe.icns", lambda: icns_file(ROOT / "packaging/macos/soundgiraffe.icns"))
    check_glob("docs/icon*.svg", svg_file)
    check_glob(
        "android/app/src/main/res/mipmap-*/ic_launcher.png",
        lambda p: expect_png(p),
    )

    print("\n== Skins ==")
    check_glob("tools/skins/*.wsz", wsz_file)
    check_glob("tools/skins/*.sgskin", sgskin_file)

    print("\n== Example native plugin ==")
    plugin = ROOT / "examples/plugins/libhello.so"
    if plugin.is_file():
        check(relpath(plugin), lambda: elf_file(plugin))
    else:
        print(f"SKIP  {relpath(plugin)} (not present)")

    print(f"\nSummary: {passed} passed, {failed} failed")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
