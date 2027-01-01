#!/usr/bin/env python3
"""Static commercial-grade gate for SoundGiraffe (stdlib-only, read-only).

Checks source hygiene, branding, bounded HTTP requests, sync-server hardening,
bounded caches and queues, CI OS coverage, integration-test count, and the
commercial-grade documentation. Prints a PASS/FAIL line per check and exits 1
when any check fails.
"""

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FORBIDDEN_NAMES = ("MediaMonkey",)
SKIP_ANDROID_DIRS = {".gradle", ".kotlin", "build"}
SKIP_SUFFIXES = {".png", ".jpg", ".jpeg", ".gif", ".ico", ".icns", ".apk",
                 ".jar", ".dex", ".so", ".aar", ".flat", ".arsc", ".bin",
                 ".keystream", ".tab", ".values"}
CI_JOBS = {"linux": "ubuntu", "windows": "windows", "macos": "macos"}
MIN_INTEGRATION_TESTS = 25

TEST_ATTR_RE = re.compile(r"#\[cfg\s*\(\s*test\s*\)\]|#\[test(?:\s*\(|\])")
FN_LINE_RE = re.compile(r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:unsafe\s+)?fn\s+(\w+)")
DIRECT_HTTP_RE = re.compile(
    r"\b(?:ureq::get|ureq::post|ureq::put|ureq::delete|reqwest::|curl::|hyper::|TcpStream::connect)"
)
LINE_BYTES_RE = re.compile(r"^\s*const\s+(MAX_\w*BYTES)\b[^\n]*=\s*([^\n;]+);", re.M)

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


def rust_functions(text):
    """Map each `fn <name>` to the source lines up to the next function."""
    lines = text.splitlines()
    starts = [(i, match.group(1)) for i, line in enumerate(lines)
              for match in [FN_LINE_RE.match(line)] if match]
    result = {}
    for idx, (start, name) in enumerate(starts):
        end = starts[idx + 1][0] if idx + 1 < len(starts) else len(lines)
        result.setdefault(name, "\n".join(lines[start:end]))
    return result


def check_no_in_source_tests():
    print("== 1. No unit tests in src/ ==")
    hits = []
    files = sorted((ROOT / "src").rglob("*.rs"))
    for path in files:
        for lineno, raw in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
            if TEST_ATTR_RE.search(strip_line_comment(raw)):
                hits.append(f"{relpath(path)}:{lineno}")
    report(not hits, "no #[cfg(test)] / #[test] in src/",
           f"scanned {len(files)} file(s)" if not hits else "; ".join(hits))


def brand_areas():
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
    print("\n== 2. Forbidden competitor names ==")
    areas = brand_areas()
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


def check_http_bounds():
    print("\n== 3. Bounded HTTP requests (src/web.rs, src/audio.rs) ==")
    web = read_text("src/web.rs")
    audio = read_text("src/audio.rs")
    web_fns = rust_functions(web)
    audio_fns = rust_functions(audio)

    agent = web_fns.get("agent", "")
    ok = bool(re.search(r"timeout_global\(\s*Some\(", agent)) and "Duration::from_secs" in web
    report(ok, "shared agent has global timeout",
           "timeout_global(Some(REQUEST_TIMEOUT))" if ok else "timeout_global not configured")

    get_bounded = web_fns.get("get_bounded", "")
    bounded_ok = ("agent()" in get_bounded and ".take(" in get_bounded
                  and re.search(r"bytes\.len\(\)\s+as\s+u64\s*>\s*limit", get_bounded) is not None)
    report(bounded_ok, "web::get_bounded enforces a byte limit",
           "take(limit + 1) and limit check" if bounded_ok else "missing reader limit or size check")

    direct = []
    for rel, text in (("src/web.rs", web), ("src/audio.rs", audio)):
        fns = rust_functions(text)
        for name, body in fns.items():
            if name == "agent":
                continue
            for lineno, raw in enumerate(strip_line_comment(body).splitlines(), 1):
                if DIRECT_HTTP_RE.search(raw):
                    direct.append(f"{rel}:{name}: {raw.strip()}")
    report(not direct, "no ad-hoc HTTP clients outside web::agent",
           "all requests use web::agent" if not direct else "; ".join(direct))

    sites = []
    for rel, text, check_agent in (("src/web.rs", web, "agent()"),
                                   ("src/audio.rs", audio, "crate::web::agent()")):
        fns = rust_functions(text)
        for name, body in fns.items():
            for raw in strip_line_comment(body).splitlines():
                if ".call()" not in raw:
                    continue
                uses_agent = check_agent in body or (rel == "src/web.rs" and "agent()" in body)
                streaming = ("into_reader()" in body and "SyncReader" in body
                             and not any(tok in body for tok in
                                         ("read_to_end", "read_to_string", "collect")))
                bounded = ("get_bounded(" in body or "fetch_bounded(" in body
                           or ".take(" in body or streaming)
                sites.append((rel, name, uses_agent, bounded, streaming))
    ok = bool(sites) and all(agent_ok and bound_ok for _, _, agent_ok, bound_ok, _ in sites)
    detail = ", ".join(f"{rel}::{name}" + (" (stream)" if stream else "")
                       for rel, name, _, _, stream in sites)
    report(ok, "every HTTP call uses the shared agent with a bound",
           detail if ok else "unbounded or non-shared request in "
           + ", ".join(f"{rel}::{name}" for rel, name, a, b, _ in sites if not (a and b)))


def check_sync_server():
    print("\n== 4. Sync server hardening (src/sync.rs) ==")
    text = read_text("src/sync.rs")
    fns = rust_functions(text)
    ct = fns.get("constant_time_eq", "")
    ct_ok = ("diff |= " in ct and "diff == 0" in ct
             and ("constant_time_eq(token, &state.token)" in text
                  or "constant_time_eq(token, &st.token)" in text)
             and "token ==" not in text and "== token" not in text)
    report(ct_ok, "constant-time bearer-token comparison",
           "constant_time_eq used on token" if ct_ok else "missing or bypassed constant-time check")

    consts = dict(re.findall(r"^\s*const\s+(MAX_[A-Z_]+)\s*:\s*usize\s*=\s*([\d\s*+]+);", text, re.M))
    req_ok = "MAX_REQUEST_BYTES" in consts and ".min(MAX_REQUEST_BYTES)" in text
    conc_ok = "MAX_CONCURRENT" in consts and "MAX_CONCURRENT" in fns.get("start", "")
    report(req_ok, "MAX_REQUEST_BYTES enforced",
           consts.get("MAX_REQUEST_BYTES", "").strip() if req_ok else "missing body cap")
    report(conc_ok, "MAX_CONCURRENT enforced",
           consts.get("MAX_CONCURRENT", "").strip() if conc_ok else "missing concurrency cap")


def check_app_and_scan_bounds():
    print("\n== 5. Bounded caches, queues and library scan ==")
    app = read_text("src/app.rs")
    lib = read_text("src/library.rs")

    cover_fn = rust_functions(app).get("cover_texture", "")
    cap = re.search(r"self\.covers\.len\(\)\s*>=\s*(\d+|MAX_\w+)", cover_fn)
    cover_ok = cap is not None and "self.covers.remove(" in cover_fn
    report(cover_ok, "app.rs cover cache bounded with eviction",
           f"limit {cap.group(1)}" if cover_ok else "missing cover cache cap or eviction")

    queue_bounds = []
    for pattern in (r"self\.(?:queue|log)\.truncate\(", r"self\.(?:queue|log)\.drain\(",
                    r"mpsc::sync_channel\(\s*\d+"):
        queue_bounds.extend(re.findall(pattern, app))
    report(bool(queue_bounds), "app.rs queue/log bounded",
           ", ".join(sorted(set(queue_bounds))) if queue_bounds
           else "self.queue / self.log / mpsc channel have no size cap")

    depth = re.search(r"const\s+(MAX_SCAN_DEPTH)\b[^\n]*=\s*(\d+)", lib)
    files = re.search(r"const\s+(MAX_SCAN_FILES)\b[^\n]*=\s*([\d_]+)", lib)
    scan_fn = rust_functions(lib).get("collect_audio", "")
    scan_ok = (depth is not None and files is not None
               and depth.group(1) in scan_fn and files.group(1) in scan_fn)
    report(scan_ok, "library scan depth and file caps enforced",
           f"{depth.group(1)}={depth.group(2)}, {files.group(1)}={files.group(2)}"
           if scan_ok else "missing MAX_SCAN_DEPTH or MAX_SCAN_FILES check")

    sizes = [f"{m.group(1)} = {m.group(2).strip()}" for m in LINE_BYTES_RE.finditer(lib)]
    size_ok = bool(sizes) and re.search(r"\.len\(\)\s*>\s*MAX_\w*BYTES", lib) is not None
    report(size_ok, "library scan size cap enforced",
           ", ".join(sizes) if size_ok else "missing MAX_*_BYTES size check")


def workflow_jobs(path):
    jobs = {}
    current = None
    in_jobs = False
    for raw in path.read_text(encoding="utf-8").splitlines():
        if re.match(r"^jobs:\s*$", raw):
            in_jobs = True
            continue
        if not in_jobs or not raw.strip() or raw.lstrip().startswith("#"):
            continue
        indent = len(raw) - len(raw.lstrip(" "))
        if indent == 0:
            break
        if indent == 2:
            match = re.match(r"^  ([A-Za-z0-9_-]+):\s*$", raw)
            current = match.group(1) if match else None
            if current:
                jobs[current] = ""
        elif current:
            jobs[current] += raw + "\n"
    return jobs


def check_ci_os_jobs():
    print("\n== 6. CI OS jobs ==")
    jobs = {}
    for path in sorted((ROOT / ".github" / "workflows").glob("*.y*ml")):
        jobs.update(workflow_jobs(path))
    for name, runner in CI_JOBS.items():
        body = jobs.get(name, "")
        ok = bool(re.search(rf"^\s*runs-on:\s*[^\n]*{runner}", body, re.M))
        report(ok, f"CI job: {name} ({runner})",
               "present" if ok else "missing or wrong runner")


def check_integration_tests():
    print("\n== 7. Integration tests ==")
    files = sorted((ROOT / "tests").glob("*.rs"))
    ok = len(files) >= MIN_INTEGRATION_TESTS
    report(ok, f"at least {MIN_INTEGRATION_TESTS} integration test files",
           f"{len(files)} .rs files in tests/")


def check_commercial_grade_doc():
    print("\n== 8. Commercial-grade documentation ==")
    path = ROOT / "docs" / "COMMERCIAL-GRADE.md"
    ok = path.is_file()
    report(ok, "docs/COMMERCIAL-GRADE.md exists",
           f"{path.stat().st_size} bytes" if ok else "missing")


def main():
    print("SoundGiraffe commercial-grade static gate")
    print(f"Root: {ROOT}")
    checks = (check_no_in_source_tests, check_forbidden_names, check_http_bounds,
              check_sync_server, check_app_and_scan_bounds, check_ci_os_jobs,
              check_integration_tests, check_commercial_grade_doc)
    for check in checks:
        try:
            check()
        except (OSError, UnicodeDecodeError, ValueError, KeyError) as exc:
            report(False, check.__name__, str(exc))
    print(f"\nSummary: {passed} passed, {failed} failed")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
