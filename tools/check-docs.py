#!/usr/bin/env python3
"""Validate documentation links, branding, screenshots, CLI flags and required docs.

Read-only, stdlib-only checker. Prints a PASS/FAIL line per check and exits 1
when any check fails.
"""

import re
import struct
import sys
import zlib
from pathlib import Path
from urllib.parse import unquote

ROOT = Path(__file__).resolve().parent.parent
FORBIDDEN_NAMES = ("MediaMonkey",)
REQUIRED_DOCS = ("docs/FEATURE-MATRIX.md", "docs/COMPLIANCE.md")
SKIP_ANDROID_DIRS = {".gradle", ".kotlin", "build"}
SKIP_SUFFIXES = {".png", ".jpg", ".jpeg", ".gif", ".ico", ".icns", ".apk",
                 ".jar", ".dex", ".so", ".aar", ".flat", ".arsc", ".bin",
                 ".keystream", ".tab", ".values"}
PNG_SIGNATURE = b"\x89PNG\r\n\x1a\n"

LINK_RE = re.compile(r"!?\[[^\]]*\]\(([^)]+)\)")
IMAGE_RE = re.compile(r"!\[[^\]]*\]\(([^)]+)\)")
FLAG_RE = re.compile(r"--[a-z-]+")
SKIP_LINK_PREFIXES = ("http://", "https://", "mailto:", "tel:", "data:", "#")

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


def link_target(raw):
    """Extract the destination part of a Markdown link, or None if external."""
    target = raw.strip().strip("<>")
    if not target or target.startswith(SKIP_LINK_PREFIXES):
        return None
    target = target.split()[0].split("#", 1)[0]
    return unquote(target) if target else None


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


def markdown_files():
    return [ROOT / "README.md"] + sorted((ROOT / "docs").glob("*.md"))


def check_links():
    print("== Relative Markdown links ==")
    total = 0
    for path in markdown_files():
        text = path.read_text(encoding="utf-8")
        seen = []
        for match in LINK_RE.finditer(text):
            target = link_target(match.group(1))
            if target is not None and target not in seen:
                seen.append(target)
        if not seen:
            report(True, f"{relpath(path)} links", "no relative links")
            continue
        missing = []
        for target in seen:
            total += 1
            resolved = (path.parent / target).resolve()
            if not resolved.exists():
                missing.append(target)
        report(not missing, f"{relpath(path)} links",
               f"{len(seen)} relative link(s)" if not missing
               else "missing target(s): " + ", ".join(missing))
    report(total > 0, "relative link count", f"{total} checked")


def check_forbidden_names():
    print("\n== Forbidden competitor names ==")
    areas = [ROOT / "README.md", ROOT / "Cargo.toml"] + sorted((ROOT / "docs").glob("*.md"))
    for directory in (ROOT / "src", ROOT / "android"):
        for path in sorted(directory.rglob("*")):
            if not path.is_file():
                continue
            if any(part in SKIP_ANDROID_DIRS for part in path.relative_to(directory).parts):
                continue
            if path.suffix.lower() in SKIP_SUFFIXES:
                continue
            areas.append(path)
    hits = []
    for path in areas:
        try:
            data = path.read_bytes()
        except OSError as exc:
            report(False, f"read {relpath(path)}", str(exc))
            continue
        if b"\x00" in data:
            continue
        text = data.decode("utf-8", errors="ignore")
        for name in FORBIDDEN_NAMES:
            for lineno, line in enumerate(text.splitlines(), 1):
                if name.lower() in line.lower():
                    hits.append(f"{relpath(path)}:{lineno} ({name})")
    report(not hits, f"no forbidden name(s) ({', '.join(FORBIDDEN_NAMES)})",
           f"scanned {len(areas)} file(s)" if not hits else "; ".join(hits))


def check_screenshots():
    print("\n== README.md embedded screenshots ==")
    readme = ROOT / "README.md"
    text = readme.read_text(encoding="utf-8")
    images = [link_target(m.group(1)) for m in IMAGE_RE.finditer(text)]
    images = [img for img in images if img is not None]
    report(bool(images), "README.md screenshots found", f"{len(images)} embedded image(s)")
    for raw in images:
        path = (readme.parent / raw).resolve()
        label = relpath(path)
        if not path.is_file():
            report(False, label, "missing screenshot")
            continue
        try:
            width, height = png_info(path.read_bytes())
        except (OSError, ValueError, struct.error) as exc:
            report(False, label, f"invalid PNG: {exc}")
            continue
        report(True, label, f"valid PNG {width}x{height}")


def check_cli_flags():
    print("\n== docs/CLI.md flags vs src/main.rs ==")
    cli = (ROOT / "docs/CLI.md").read_text(encoding="utf-8")
    main = (ROOT / "src/main.rs").read_text(encoding="utf-8")
    flags = sorted({tok for tok in FLAG_RE.findall(cli) if set(tok) != {"-"}})
    report(bool(flags), "CLI flags extracted", f"{len(flags)} flag token(s)")
    for flag in flags:
        report(flag in main, flag, "found in src/main.rs" if flag in main
               else "not present in src/main.rs")


def check_required_docs():
    print("\n== Required documentation files ==")
    for rel in REQUIRED_DOCS:
        path = ROOT / rel
        report(path.is_file(), rel, "exists" if path.is_file() else "missing")


def main():
    print("SoundGiraffe documentation check")
    print(f"Root: {ROOT}")
    check_links()
    check_forbidden_names()
    check_screenshots()
    check_cli_flags()
    check_required_docs()
    print(f"\nSummary: {passed} passed, {failed} failed")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
