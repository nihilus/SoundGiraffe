#!/usr/bin/env python3
"""Verify version-1 consistency across protocols and formats.

Read-only, stdlib-only checker. Prints a PASS/FAIL line per check and exits 1
when any check fails.
"""

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ANDROID_DATA = "android/app/src/main/java/com/soundgiraffe/app/data"
VERSION_DOCS = (
    "docs/SGPL.md",
    "docs/SYNC.md",
    "docs/MULTITRACK.md",
    "docs/BLUETOOTH-USB-SYNC.md",
)
EXPECTED_TEXT_EXTENSIONS = {".rs", ".md", ".kt", ".json", ".toml", ".sh", ".py", ".txt"}

STALE_V2_RE = re.compile(r"sync(?:\s+api)?\s*v2\b", re.IGNORECASE)
STALE_DOC_V2_RE = re.compile(
    r"sync(?:\s+api)?\s*v2\b|sgpl\s+v2|v2\s+sgpl"
    r"|(?:api_version|sgpl_version|bundle_version|session_version)[\"']?\s*[:=]\s*2\b",
    re.IGNORECASE,
)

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
    path = ROOT / rel
    try:
        return path.read_text(encoding="utf-8")
    except OSError as exc:
        report(False, f"read {rel}", str(exc))
        return None


def rust_const(text, name):
    match = re.search(
        rf"\b(?:pub\s+)?const\s+{re.escape(name)}\s*:\s*[A-Za-z0-9_]+\s*=\s*([^;]+?)\s*;",
        text,
    )
    return match.group(1).strip() if match else None


def kotlin_const(text, name):
    match = re.search(rf"\bconst\s+val\s+{re.escape(name)}\s*=\s*([^\n]+?)\s*$", text, re.M)
    return match.group(1).strip() if match else None


def check_const(text, rel, name, expected, getter):
    if text is None:
        return
    actual = getter(text, name)
    report(actual == expected, f"{rel} {name} = {expected}",
           f"found {actual}" if actual is not None else "constant not found")


def check_pattern(text, rel, label, pattern):
    if text is None:
        return
    match = re.search(pattern, text)
    report(match is not None, f"{rel} {label}",
           "found" if match else "not found")


def check_no_pattern(text, rel, label, pattern):
    if text is None:
        return
    hits = [f"{rel}:{lineno}: {line.strip()}"
            for lineno, line in enumerate(text.splitlines(), 1)
            if pattern.search(line)]
    report(not hits, label,
           f"scanned {len(text.splitlines())} line(s)" if not hits
           else "; ".join(hits[:10]) + (f" (+{len(hits) - 10} more)" if len(hits) > 10 else ""))


def check_rust():
    print("== Rust version constants ==")
    for rel, name, expected in (
        ("src/sgpl.rs", "SGPL_VERSION", "1"),
        ("src/sgpl.rs", "MIN_SUPPORTED_VERSION", "1"),
        ("src/sgpl.rs", "MAX_SUPPORTED_VERSION", "1"),
        ("src/sync.rs", "API_VERSION", "1"),
        ("src/usb_sync.rs", "BUNDLE_VERSION", "1"),
        ("src/multitrack.rs", "SESSION_VERSION", "1"),
    ):
        check_const(read_text(rel), rel, name, expected, rust_const)

    sync = read_text("src/sync.rs")
    check_const(sync, "src/sync.rs", "SYNC_STATE_API_VERSION", "API_VERSION", rust_const)
    check_no_pattern(sync, "src/sync.rs", 'src/sync.rs no `"api_version": 2`',
                     re.compile(r'"api_version"\s*:\s*2\b'))

    multitrack = read_text("src/multitrack.rs")
    check_pattern(multitrack, "src/multitrack.rs", ".sgsession extension",
                  r'SESSION_EXTENSION:\s*&str\s*=\s*"\.sgsession"')
    check_pattern(multitrack, "src/multitrack.rs", "load enforces SESSION_VERSION",
                  r"session\.version\s*!=\s*SESSION_VERSION")


def check_docs():
    print("\n== Documentation version 1 statements ==")
    doc_checks = {
        "docs/SGPL.md": (
            ("SGPL_VERSION table value 1", r"\|\s*`SGPL_VERSION`\s*\|\s*`1`\s*\|"),
            ("MIN_SUPPORTED_VERSION table value 1", r"\|\s*`MIN_SUPPORTED_VERSION`\s*\|\s*`1`\s*\|"),
            ("MAX_SUPPORTED_VERSION table value 1", r"\|\s*`MAX_SUPPORTED_VERSION`\s*\|\s*`1`\s*\|"),
            ("schema version 1", r"\|\s*`version`\s*\|\s*`u32`\s*\|\s*required\s*\|\s*`1`\s*\|"),
            ("version 1 written and read only", r"writes and reads only version 1"),
        ),
        "docs/SYNC.md": (
            ("API_VERSION = 1", r"API_VERSION\s*=\s*1\b"),
            ("SYNC_STATE_API_VERSION = 1", r"SYNC_STATE_API_VERSION\s*=\s*1\b"),
            ("api_version: 1", r"api_version:\s*1\b"),
            ("api_version JSON 1", r'"api_version"\s*:\s*1\b'),
            ("/api/v1 path prefix", r"/api/v1"),
        ),
        "docs/MULTITRACK.md": (
            (".sgsession version 1 format", r"##\s*`.sgsession` version 1 project format"),
            ("SESSION_VERSION = 1", r"SESSION_VERSION\s*=\s*1\b"),
            ("session version must be 1", r"\|\s*`version`\s*\|\s*u32\s*\|\s*Must be `1`"),
            ("version 1 example", r'"version":\s*1\b'),
        ),
        "docs/BLUETOOTH-USB-SYNC.md": (
            ("bundle version always 1", r"Bundle format version, always `1`\s*\(`BUNDLE_VERSION` / `VERSION`\)"),
            ("USB `.sgpl` playlists version 1", r"native `?\.sgpl`? playlists, version 1"),
            ("full `.sgpl` version 1 playlist objects", r"Full `\.sgpl` version 1 playlist objects"),
            ("version compatibility table 1 only", r"Bundle / `\.sgpl` version\s*\|\s*`1` only"),
        ),
    }
    for rel in VERSION_DOCS:
        text = read_text(rel)
        for label, pattern in doc_checks[rel]:
            check_pattern(text, rel, label, pattern)


def check_android():
    print("\n== Android version constants ==")
    for rel, name, expected in (
        (f"{ANDROID_DATA}/SgplCodec.kt", "VERSION", "1"),
        (f"{ANDROID_DATA}/UsbSyncManager.kt", "VERSION", "1"),
        (f"{ANDROID_DATA}/BluetoothPeerSync.kt", "PEER_PROTOCOL_VERSION", "1"),
    ):
        check_const(read_text(rel), rel, name, expected, kotlin_const)

    usb = read_text(f"{ANDROID_DATA}/UsbSyncManager.kt")
    check_pattern(usb, f"{ANDROID_DATA}/UsbSyncManager.kt", "manifest default uses VERSION",
                  r"val version:\s*Int\s*=\s*UsbSyncManager\.VERSION")

    peer = read_text(f"{ANDROID_DATA}/BluetoothPeerSync.kt")
    check_pattern(peer, f"{ANDROID_DATA}/BluetoothPeerSync.kt", "peer wire version accepts only 1",
                  r'requireLong\(\s*root,\s*"v",\s*1,\s*1\s*\)')


def collect_text_files(directories):
    files = []
    for directory in directories:
        root = ROOT / directory
        if not root.is_dir():
            report(False, f"scan {directory}", "directory missing")
            continue
        for path in sorted(root.rglob("*")):
            if not path.is_file():
                continue
            if path.suffix.lower() not in EXPECTED_TEXT_EXTENSIONS:
                continue
            try:
                data = path.read_bytes()
            except OSError:
                continue
            if b"\x00" in data:
                continue
            files.append((relpath(path), data.decode("utf-8", errors="ignore")))
    return files


def check_stale_v2():
    print("\n== No stale v2 claims ==")
    files = collect_text_files(("docs", "src"))
    report(bool(files), "docs/ and src/ text files scanned", f"{len(files)} file(s)")
    hits = []
    for rel, text in files:
        for lineno, line in enumerate(text.splitlines(), 1):
            if STALE_V2_RE.search(line):
                hits.append(f"{rel}:{lineno}: {line.strip()}")
    report(not hits, 'no "Sync v2" / "sync API v2" in docs/ and src/',
           f"scanned {len(files)} file(s)" if not hits
           else "; ".join(hits[:10]) + (f" (+{len(hits) - 10} more)" if len(hits) > 10 else ""))

    doc_files = [(rel, text) for rel, text in files if rel in VERSION_DOCS]
    report(len(doc_files) == len(VERSION_DOCS), "version docs scanned",
           f"{len(doc_files)}/{len(VERSION_DOCS)} file(s)")
    hits = []
    for rel, text in doc_files:
        for lineno, line in enumerate(text.splitlines(), 1):
            if STALE_DOC_V2_RE.search(line):
                hits.append(f"{rel}:{lineno}: {line.strip()}")
    report(not hits, "no stale v2 sync/sgpl claims in version docs",
           f"scanned {len(doc_files)} file(s)" if not hits
           else "; ".join(hits[:10]) + (f" (+{len(hits) - 10} more)" if len(hits) > 10 else ""))


def main():
    print("SoundGiraffe version-1 constants check")
    print(f"Root: {ROOT}")
    check_rust()
    check_docs()
    check_android()
    check_stale_v2()
    print(f"\nSummary: {passed} passed, {failed} failed")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
