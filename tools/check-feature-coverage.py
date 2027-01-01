#!/usr/bin/env python3
"""Static gate verifying SoundGiraffe feature families map to real files.

Checks that the four feature families have their implementing files, that Rust
tests live in tests/ rather than src/, that SGPL and Sync API version 1
constants agree with their specs, and that no forbidden competitor name appears
in the product's text sources. Stdlib-only and read-only; prints PASS/FAIL per
check and exits 1 when any check fails.
"""

import re
import struct
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FAMILIES = (
    ("Library/tags", (
        "src/library.rs", "src/id3.rs", "src/tagwrite.rs", "src/web.rs",
        "src/advanced.rs", "src/podcasts.rs", "src/sgpl.rs", "src/sync.rs",
        "src/usb_sync.rs",
    )),
    ("Playback/FX", (
        "src/audio.rs", "src/dsp.rs", "src/fx.rs", "src/recorder.rs",
        "src/audio_edit.rs", "src/waveform.rs", "src/party.rs",
        "src/bookmarks.rs", "src/radio.rs", "src/lastfm.rs",
        "src/multitrack.rs", "src/undo.rs",
    )),
    ("Skins/UI", (
        "src/app.rs", "src/theme.rs", "src/skins.rs",
        "android/app/src/main/java/com/soundgiraffe/app/ui/theme/Skin.kt",
        "docs/screenshots/desktop-chrome.png",
        "docs/screenshots/desktop-winamp-classic.png",
    )),
    ("Extensibility/sync", (
        "src/plugins.rs", "include/soundgiraffe_plugin.h",
        "crates/sg-plugin-api/src/lib.rs", "src/compat.rs", "src/mcp.rs",
        "docs/MCP.md", "docs/FEATURE-COVERAGE.md",
        "android/app/src/main/java/com/soundgiraffe/app/data/SyncClient.kt",
        "android/app/src/main/java/com/soundgiraffe/app/car/SoundGiraffeCarService.kt",
    )),
)
FORBIDDEN_NAMES = ("MediaMonkey",)
SKIP_ANDROID_DIRS = {".gradle", ".kotlin", "build"}
SKIP_SUFFIXES = {".png", ".jpg", ".jpeg", ".gif", ".ico", ".icns", ".apk",
                 ".jar", ".dex", ".so", ".aar", ".flat", ".arsc", ".bin",
                 ".keystream", ".tab", ".values"}
PNG_SIGNATURE = b"\x89PNG\r\n\x1a\n"
TEST_ATTR_RE = re.compile(r"#\[cfg\s*\(\s*test\s*\)\]|#\[test(?:\s*\(|\])")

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


def read_text(rel):
    return (ROOT / rel).read_text(encoding="utf-8")


def strip_line_comment(line):
    quote = None
    index = 0
    while index < len(line):
        ch = line[index]
        if quote:
            if ch == "\\" and index + 1 < len(line):
                index += 2
                continue
            if ch == quote:
                quote = None
        elif ch in ('"', "'"):
            quote = ch
        elif line.startswith("//", index):
            return line[:index]
        index += 1
    return line


def check_file(rel):
    path = ROOT / rel
    if not path.is_file():
        return report(False, rel, "missing")
    size = path.stat().st_size
    if size == 0:
        return report(False, rel, "empty file")
    if path.suffix.lower() == ".png":
        data = path.read_bytes()
        if not data.startswith(PNG_SIGNATURE) or data[12:16] != b"IHDR" or len(data) < 24:
            return report(False, rel, "invalid PNG")
        width, height = struct.unpack_from(">II", data, 16)
        if not width or not height:
            return report(False, rel, "invalid PNG dimensions")
        return report(True, rel, f"valid PNG {width}x{height}, {size} bytes")
    return report(True, rel, f"{size} bytes")


def check_feature_families():
    for index, (name, files) in enumerate(FAMILIES, 1):
        print(f"\n== {index}. {name} ({len(files)} files) ==")
        for rel in files:
            check_file(rel)


def check_test_layout():
    print("\n== 5. Rust test layout ==")
    src_files = sorted((ROOT / "src").rglob("*.rs"))
    hits = []
    for path in src_files:
        for lineno, raw in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
            if TEST_ATTR_RE.search(strip_line_comment(raw)):
                hits.append(f"{relpath(path)}:{lineno}")
    report(not hits, "no #[cfg(test)] / #[test] in src/",
           f"scanned {len(src_files)} file(s)" if not hits else "; ".join(hits))

    test_files = sorted((ROOT / "tests").rglob("*.rs"))
    attrs = sum(len(TEST_ATTR_RE.findall(path.read_text(encoding="utf-8")))
                for path in test_files)
    report(bool(test_files) and attrs > 0, "Rust tests live in ./tests",
           f"{len(test_files)} .rs file(s), {attrs} test attribute(s)" if attrs
           else "no Rust test attributes found in tests/")


def check_constant(text, name, expected, typ="u32"):
    match = re.search(rf"^pub const {name}\s*:\s*([^=\n]+?)\s*=\s*([^;]+);", text, re.M)
    if match is None:
        return report(False, f"src/sgpl.rs: {name}", "missing constant")
    actual_type, actual_value = match.group(1), match.group(2).strip()
    ok = actual_type == typ and actual_value == expected
    return report(ok, f"src/sgpl.rs: {name}",
                  f"{actual_type} = {actual_value}" if ok
                  else f"expected {typ} = {expected}, got {actual_type} = {actual_value}")


def check_sgpl_version():
    print("\n== 6. SGPL version 1 constants (src/sgpl.rs) ==")
    text = read_text("src/sgpl.rs")
    check_constant(text, "SGPL_FORMAT", '"sgpl"', "&str")
    for name in ("SGPL_VERSION", "MIN_SUPPORTED_VERSION", "MAX_SUPPORTED_VERSION"):
        check_constant(text, name, "1", "u32")


def check_sync_version():
    print("\n== 7. Sync API version 1 constants (src/sync.rs) ==")
    text = read_text("src/sync.rs")
    match = re.search(r"^pub const API_VERSION\s*:\s*(\w+)\s*=\s*([^;]+);", text, re.M)
    ok = match is not None and match.group(1) == "u32" and match.group(2).strip() == "1"
    report(ok, "src/sync.rs: API_VERSION",
           "u32 = 1" if ok else
           (f"expected u32 = 1, got {match.group(1)} = {match.group(2).strip()}"
            if match else "missing constant"))
    match = re.search(r"^const SYNC_STATE_API_VERSION\s*:\s*(\w+)\s*=\s*([^;]+);", text, re.M)
    ok = (match is not None and match.group(1) == "u32"
          and match.group(2).strip() in ("API_VERSION", "1"))
    report(ok, "src/sync.rs: SYNC_STATE_API_VERSION",
           f"u32 = {match.group(2).strip()}" if ok else
           (f"expected u32 = API_VERSION (1), got {match.group(1)} = {match.group(2).strip()}"
            if match else "missing constant"))
    routes = "/api/v1/" in text
    report(routes, "src/sync.rs: /api/v1/ routes",
           "present" if routes else "missing versioned API routes")


def brand_files():
    areas = [ROOT / "README.md", ROOT / "Cargo.toml"]
    for directory in (ROOT / "docs", ROOT / "src", ROOT / "android"):
        for path in sorted(directory.rglob("*")):
            if not path.is_file():
                continue
            rel = path.relative_to(directory).parts
            if directory.name == "android" and any(p in SKIP_ANDROID_DIRS for p in rel):
                continue
            if path.suffix.lower() in SKIP_SUFFIXES:
                continue
            areas.append(path)
    return areas


def check_forbidden_names():
    print("\n== 8. Forbidden competitor names ==")
    areas = brand_files()
    hits = []
    for path in areas:
        data = path.read_bytes()
        if b"\x00" in data:
            continue
        text = data.decode("utf-8", errors="ignore")
        for name in FORBIDDEN_NAMES:
            for lineno, line in enumerate(text.splitlines(), 1):
                if name.lower() in line.lower():
                    hits.append(f"{relpath(path)}:{lineno} ({name})")
    report(not hits, f"no forbidden name(s) ({', '.join(FORBIDDEN_NAMES)})",
           f"scanned {len(areas)} file(s)" if not hits else "; ".join(hits))


def main():
    print("SoundGiraffe feature coverage static gate")
    print(f"Root: {ROOT}")
    checks = (check_feature_families, check_test_layout, check_sgpl_version,
              check_sync_version, check_forbidden_names)
    for check in checks:
        try:
            check()
        except (OSError, UnicodeDecodeError, ValueError, struct.error) as exc:
            report(False, check.__name__, str(exc))
    print(f"\nSummary: {passed} passed, {failed} failed")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
