#!/usr/bin/env python3
"""Static no-scratch gate for SoundGiraffe (stdlib-only, read-only).

Fails when tests/ contains scratch/temp files or unexplained #[ignore]
attributes, when src/ contains in-source tests, or when a forbidden competitor
name appears in the product's text sources. Prints PASS/FAIL and exits 1 on
failure.
"""

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FORBIDDEN_NAMES = ("MediaMonkey",)
SCRATCH_NAMES = {"scratch.rs", "zzscratch.rs"}
SKIP_ANDROID_DIRS = {".gradle", ".kotlin", "build"}
SKIP_SUFFIXES = {".png", ".jpg", ".jpeg", ".gif", ".ico", ".icns", ".apk",
                 ".jar", ".dex", ".so", ".aar", ".flat", ".arsc", ".bin",
                 ".keystream", ".tab", ".values"}
TEST_ATTR_RE = re.compile(r"#\[cfg\s*\(\s*test\s*\)\]|#\[test(?:\s*\(|\])")
IGNORE_ATTR_RE = re.compile(r"#\[\s*ignore\b([^\]]*)\]")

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


def readable_text(path):
    data = path.read_bytes()
    if b"\x00" in data:
        return None
    return data.decode("utf-8", errors="ignore")


def comment_text(line):
    stripped = line.strip()
    if stripped.startswith("//"):
        return stripped[2:].strip(" /!")
    if stripped.startswith("/*") or stripped.startswith("*"):
        return stripped.lstrip("/* ").rstrip("*/ ").strip()
    return ""


def ignore_explained(lines, index, match):
    if re.search(r'"[^"]+"', match.group(1)):
        return True
    trailing = comment_text(lines[index][match.end():])
    if trailing:
        return True
    for offset in range(1, 4):
        if index - offset < 0:
            break
        above = lines[index - offset].strip()
        if not above or above.startswith("#["):
            continue
        if comment_text(above):
            return True
        break
    return False


def check_tests_hygiene():
    print("== 1. No scratch/temp files or unexplained #[ignore] in tests/ ==")
    hits = []
    files = sorted(p for p in (ROOT / "tests").rglob("*") if p.is_file())
    for path in files:
        name = path.name.lower()
        if name in SCRATCH_NAMES or name.endswith(".tmp"):
            hits.append(f"{relpath(path)} (scratch/temp file)")
        text = readable_text(path)
        if text is None:
            continue
        lines = text.splitlines()
        for lineno, raw in enumerate(lines):
            for match in IGNORE_ATTR_RE.finditer(strip_line_comment(raw)):
                if not ignore_explained(lines, lineno, match):
                    hits.append(f"{relpath(path)}:{lineno} (#[ignore] without explanation)")
    report(not hits, "clean tests/",
           f"scanned {len(files)} file(s)" if not hits else "; ".join(hits))


def check_no_in_source_tests():
    print("== 2. No #[cfg(test)] / #[test] in src/ ==")
    hits = []
    files = sorted((ROOT / "src").rglob("*.rs"))
    for path in files:
        text = readable_text(path)
        if text is None:
            continue
        for lineno, raw in enumerate(text.splitlines(), 1):
            if TEST_ATTR_RE.search(strip_line_comment(raw)):
                hits.append(f"{relpath(path)}:{lineno}")
    report(not hits, "no #[cfg(test)] / #[test] in src/",
           f"scanned {len(files)} file(s)" if not hits else "; ".join(hits))


def brand_areas():
    areas = [ROOT / "README.md", ROOT / "Cargo.toml"]
    areas.extend(sorted((ROOT / "docs").glob("*.md")))
    for directory in (ROOT / "src", ROOT / "android"):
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
    print("== 3. Forbidden competitor names ==")
    areas = brand_areas()
    hits = []
    for path in areas:
        text = readable_text(path)
        if text is None:
            continue
        for name in FORBIDDEN_NAMES:
            for lineno, line in enumerate(text.splitlines(), 1):
                if name.lower() in line.lower():
                    hits.append(f"{relpath(path)}:{lineno} ({name})")
    report(not hits, f"no forbidden name(s) ({', '.join(FORBIDDEN_NAMES)})",
           f"scanned {len(areas)} file(s)" if not hits else "; ".join(hits))


def main():
    print("SoundGiraffe no-scratch static gate")
    print(f"Root: {ROOT}")
    checks = (check_tests_hygiene, check_no_in_source_tests, check_forbidden_names)
    for check in checks:
        try:
            check()
        except (OSError, UnicodeDecodeError) as exc:
            report(False, check.__name__, str(exc))
    print(f"Summary: {passed} passed, {failed} failed")
    print("FAIL" if failed else "PASS")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
