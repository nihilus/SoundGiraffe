#!/usr/bin/env python3
"""Validate the README.md Screenshots section and its embedded preview PNGs.

Read-only, stdlib-only checker. Verifies that all four previews are embedded,
that their PNGs are valid, that the Chrome and classic captions/titlebars do not
mention the forbidden competitor player name, that the Chrome caption does not
call the skin Winamp, and that the two desktop previews have the expected dark
classic and metallic chrome appearance. Prints a PASS/FAIL line per check and
exits 1 when any check fails.
"""

import re
import struct
import sys
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
README = ROOT / "README.md"
PNG_SIGNATURE = b"\x89PNG\r\n\x1a\n"
REQUIRED_IMAGES = (
    ("desktop-chrome", "docs/screenshots/desktop-chrome.png"),
    ("desktop-winamp-classic", "docs/screenshots/desktop-winamp-classic.png"),
    ("android-phone", "docs/screenshots/android-phone.png"),
    ("android-auto", "docs/screenshots/android-auto.png"),
)
CAPTION_PREVIEWS = ("desktop-chrome", "desktop-winamp-classic")
FORBIDDEN_PLAYER_NAMES = ("mediamonkey",)
CHROME_FORBIDDEN_NAMES = FORBIDDEN_PLAYER_NAMES + ("winamp",)
TITLEBAR_SOURCES = ("tools/render_winamp_preview.py",)

IMAGE_RE = re.compile(r"!\[([^\]]*)\]\(([^)]+)\)")
HEADING_RE = re.compile(r"^##\s+(.+?)\s*$", re.MULTILINE)
FRAME_TITLE_RE = re.compile(r"\.frame\(\s*(['\"])(.*?)\1")

passed = 0
failed = 0


def report(ok, label, detail=""):
    global passed, failed
    if ok:
        passed += 1
        print(f"PASS  {label}" + (f" ({detail})" if detail else ""))
    else:
        failed += 1
        print(f"FAIL  {label}" + (f": {detail}" if detail else ""))
    return ok


def relpath(path):
    try:
        return path.relative_to(ROOT).as_posix()
    except ValueError:
        return str(path)


def screenshots_section(text):
    match = HEADING_RE.search(text)
    while match is not None and match.group(1).strip().lower() != "screenshots":
        match = HEADING_RE.search(text, match.end())
    if match is None:
        raise ValueError("no '## Screenshots' section in README.md")
    start = match.end()
    next_match = HEADING_RE.search(text, start)
    section = text[start:next_match.start() if next_match else len(text)].strip()
    if not section:
        raise ValueError("'## Screenshots' section is empty")
    return section


def image_entries(section):
    entries = []
    for match in IMAGE_RE.finditer(section):
        alt = match.group(1).strip()
        raw = match.group(2).strip().strip("<>")
        parts = raw.split()
        target = parts[0].split("#", 1)[0] if parts else ""
        title = raw[len(parts[0]):].strip() if len(parts) > 1 else ""
        tail = section[match.end():].split("|", 1)[0]
        caption = re.sub(r"<br\s*/?>", " ", tail, flags=re.IGNORECASE).strip()
        entries.append((alt, target, title, caption))
    return entries


def text_chunk(kind, payload):
    if kind == b"tEXt":
        key, _, value = payload.partition(b"\x00")
        return value.decode("utf-8", "replace")
    if kind == b"zTXt":
        key, sep, rest = payload.partition(b"\x00")
        if not sep or len(rest) < 1:
            raise ValueError("invalid zTXt chunk")
        return zlib.decompress(rest[1:]).decode("utf-8", "replace")
    key, sep, rest = payload.partition(b"\x00")
    if not sep or len(rest) < 2:
        raise ValueError("invalid iTXt chunk")
    flag, comp_method = rest[0], rest[1]
    fields = rest[2:].split(b"\x00", 2)
    if len(fields) != 3:
        raise ValueError("invalid iTXt chunk")
    value = fields[2]
    if flag:
        if comp_method != 0:
            raise ValueError("unsupported iTXt compression")
        value = zlib.decompress(value)
    return value.decode("utf-8", "replace")


def paeth(left, up, upleft):
    pred = left + up - upleft
    dl, du, dul = abs(pred - left), abs(pred - up), abs(pred - upleft)
    if dl <= du and dl <= dul:
        return left
    return up if du <= dul else upleft


def to_rgb_row(line, color, depth, palette, width):
    if color == 2 and depth == 8:
        return bytes(line)
    out = bytearray(width * 3)
    if color == 3 and depth == 8:
        for x in range(width):
            idx = line[x] * 3
            out[3 * x:3 * x + 3] = palette[idx:idx + 3]
    elif color == 0 and depth == 8:
        for x in range(width):
            v = line[x]
            out[3 * x:3 * x + 3] = bytes((v, v, v))
    elif color == 4 and depth == 8:
        for x in range(width):
            v = line[2 * x]
            out[3 * x:3 * x + 3] = bytes((v, v, v))
    elif color == 6 and depth == 8:
        for x in range(width):
            out[3 * x:3 * x + 3] = line[4 * x:4 * x + 3]
    elif color == 2 and depth == 16:
        for x in range(width):
            out[3 * x:3 * x + 3] = line[6 * x:6 * x + 3]
    elif color == 6 and depth == 16:
        for x in range(width):
            out[3 * x:3 * x + 3] = line[8 * x:8 * x + 3]
    elif color == 0 and depth == 16:
        for x in range(width):
            v = line[2 * x]
            out[3 * x:3 * x + 3] = bytes((v, v, v))
    elif color == 4 and depth == 16:
        for x in range(width):
            v = line[4 * x]
            out[3 * x:3 * x + 3] = bytes((v, v, v))
    return bytes(out)


def decode_png(data):
    """Validate PNG structure/CRCs/IDAT and return width, height, RGB bytes, text."""
    if not data.startswith(PNG_SIGNATURE):
        raise ValueError("bad PNG signature")
    offset = 8
    width = height = depth = color = None
    palette = None
    idat = bytearray()
    texts = []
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
        payload = data[offset + 8:offset + 8 + length]
        if kind == b"IHDR":
            if width is not None or length != 13:
                raise ValueError("invalid or duplicate IHDR")
            width, height, depth, color, comp, filt, interlace = struct.unpack(
                ">IIBBBBB", payload
            )
            if not width or not height or width > 65536 or height > 65536:
                raise ValueError(f"invalid IHDR dimensions {width}x{height}")
            if depth not in (8, 16) or color not in (0, 2, 3, 4, 6):
                raise ValueError(f"unsupported PNG depth {depth} colour type {color}")
            if comp or filt or interlace != 0:
                raise ValueError("unsupported PNG compression, filter or interlace")
        elif kind == b"PLTE":
            palette = payload
        elif kind == b"IDAT":
            idat.extend(payload)
        elif kind in (b"tEXt", b"iTXt", b"zTXt"):
            texts.append(text_chunk(kind, payload))
        elif kind == b"IEND":
            if length:
                raise ValueError("invalid IEND length")
            saw_iend = True
            offset = end
            break
        elif width is None:
            raise ValueError("IHDR is not the first PNG chunk")
        offset = end
    if width is None or not saw_iend:
        raise ValueError("missing IHDR or IEND")
    if offset != len(data):
        raise ValueError("trailing bytes after IEND")
    if not idat:
        raise ValueError("missing IDAT")
    if color == 3 and (depth != 8 or not palette or len(palette) % 3):
        raise ValueError("invalid palette PNG")
    channels = {0: 1, 2: 3, 3: 1, 4: 2, 6: 4}[color]
    bpp = channels * (depth // 8)
    stride = width * bpp
    raw = zlib.decompress(bytes(idat))
    if len(raw) != height * (stride + 1):
        raise ValueError("wrong decompressed IDAT size")
    rgb = bytearray(width * height * 3)
    prev = bytearray(stride)
    pos = 0
    for y in range(height):
        filt = raw[pos]
        pos += 1
        line = bytearray(raw[pos:pos + stride])
        pos += stride
        if filt == 0:
            pass
        elif filt == 2:
            line = bytearray((a + b) & 0xFF for a, b in zip(line, prev))
        elif filt in (1, 3, 4):
            for i in range(stride):
                left = line[i - bpp] if i >= bpp else 0
                up = prev[i]
                upleft = prev[i - bpp] if i >= bpp else 0
                if filt == 1:
                    add = left
                elif filt == 3:
                    add = (left + up) >> 1
                else:
                    add = paeth(left, up, upleft)
                line[i] = (line[i] + add) & 0xFF
        else:
            raise ValueError(f"invalid PNG filter {filt}")
        rgb[y * width * 3:(y + 1) * width * 3] = to_rgb_row(
            line, color, depth, palette, width
        )
        prev = line
    return width, height, bytes(rgb), " ".join(texts)


def sample_box(rgb, width, height, box):
    """Return mean brightness, mean channel spread and neutral pixel fraction."""
    x0, x1 = int(width * box[0]), int(width * box[2])
    y0, y1 = int(height * box[1]), int(height * box[3])
    x0, y0 = max(0, x0), max(0, y0)
    x1, y1 = min(width, max(x0 + 1, x1)), min(height, max(y0 + 1, y1))
    brightness = spread = count = neutral = 0
    for y in range(y0, y1):
        row = rgb[y * width * 3:(y + 1) * width * 3]
        for x in range(x0, x1):
            off = 3 * x
            r, g, b = row[off], row[off + 1], row[off + 2]
            brightness += (r + g + b) / 3
            delta = max(r, g, b) - min(r, g, b)
            spread += delta
            neutral += delta < 35
            count += 1
    return brightness / count, spread / count, neutral / count


def titlebar_strings():
    titles = []
    for rel in TITLEBAR_SOURCES:
        path = ROOT / rel
        if path.is_file():
            titles.extend(m.group(2) for m in FRAME_TITLE_RE.finditer(
                path.read_text(encoding="utf-8")
            ))
    return titles


def forbidden_hits(texts, names=FORBIDDEN_PLAYER_NAMES):
    joined = " ".join(texts).lower()
    return [name for name in names if name in joined]


def main():
    print("SoundGiraffe README screenshots check")
    print(f"Root: {ROOT}")

    print("\n== README.md Screenshots section ==")
    try:
        section = screenshots_section(README.read_text(encoding="utf-8"))
        report(True, "README.md Screenshots section", "found")
    except (OSError, ValueError) as exc:
        report(False, "README.md Screenshots section", str(exc))
        section = ""

    entries = image_entries(section)
    embeds = {}
    for label, rel in REQUIRED_IMAGES:
        found = [e for e in entries if e[1] == rel]
        embeds[label] = found[0] if found else None
        report(bool(found), f"embed {rel}",
               f"alt {found[0][0]!r}" if found else "not embedded in Screenshots section")

    print("\n== PNG validity ==")
    decoded = {}
    for label, rel in REQUIRED_IMAGES:
        path = ROOT / rel
        try:
            if not path.is_file():
                raise ValueError("missing file")
            width, height, rgb, texts = decode_png(path.read_bytes())
            decoded[label] = (width, height, rgb, texts)
            report(True, rel, f"valid PNG {width}x{height}")
        except (OSError, ValueError, struct.error, zlib.error) as exc:
            report(False, rel, str(exc))

    print("\n== Caption / titlebar text ==")
    titles = titlebar_strings()
    for label in CAPTION_PREVIEWS:
        entry = embeds.get(label)
        rel = dict(REQUIRED_IMAGES)[label]
        if entry is None:
            report(False, f"{label} caption/titlebar has no player name",
                   "screenshot not embedded")
            continue
        alt, _target, title, caption = entry
        png_text = decoded[label][3] if label in decoded else ""
        texts = (alt, title, caption, png_text)
        hits = forbidden_hits(texts + tuple(titles))
        report(not hits, f"{label} caption/titlebar has no player name",
               "mentions " + ", ".join(hits) if hits else "clean")
        if label == "desktop-chrome":
            chrome_hits = forbidden_hits(
                (alt, title, caption, png_text), CHROME_FORBIDDEN_NAMES
            )
            report("winamp" not in chrome_hits,
                   "Chrome caption does not mention Winamp",
                   "found 'Winamp' in caption/alt/title" if "winamp" in chrome_hits
                   else "clean")

    print("\n== Preview appearance ==")
    if "desktop-winamp-classic" in decoded:
        width, height, rgb, _ = decoded["desktop-winamp-classic"]
        try:
            brightness, _spread, _neutral = sample_box(
                rgb, width, height, (0.03, 0.05, 0.28, 0.075)
            )
            report(brightness < 100, "classic preview dark titlebar",
                   f"mean brightness {brightness:.1f} (< 100)")
        except (ValueError, ZeroDivisionError) as exc:
            report(False, "classic preview dark titlebar", str(exc))
    else:
        report(False, "classic preview dark titlebar", "PNG not valid")

    if "desktop-chrome" in decoded:
        width, height, rgb, _ = decoded["desktop-chrome"]
        try:
            body, body_spread, neutral = sample_box(
                rgb, width, height, (0.10, 0.026, 0.90, 0.044)
            )
            bevel, _bevel_spread, _ = sample_box(
                rgb, width, height, (0.10, 0.018, 0.90, 0.024)
            )
            metallic = (
                70 <= body <= 180
                and body_spread < 35
                and neutral >= 0.80
                and bevel >= 125
                and bevel - body >= 15
            )
            report(metallic, "chrome preview metallic",
                   f"silver body {body:.1f}, highlight {bevel:.1f}, "
                   f"spread {body_spread:.1f}, neutral {neutral:.0%}")
        except (ValueError, ZeroDivisionError) as exc:
            report(False, "chrome preview metallic", str(exc))
    else:
        report(False, "chrome preview metallic", "PNG not valid")

    print(f"\nSummary: {passed} passed, {failed} failed")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
