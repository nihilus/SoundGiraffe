#!/usr/bin/env python3
"""Validate .github/workflows/build.yml against the CI contract.

Stdlib-only checker with a small YAML subset parser covering the constructs used
in the workflow (mappings, sequences, block scalars, inline lists, comments).
Prints a PASS/FAIL line per requirement and exits 1 on any failure.
"""

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
WORKFLOW = ROOT / ".github" / "workflows" / "build.yml"
TOOLCHAIN = "1.97.1"
TRIGGERS = ("push", "pull_request", "workflow_dispatch")
JOBS = ("format", "linux", "windows", "macos")
X11_DEV_RE = re.compile(r"libx(?:cb|kbcommon)[a-z0-9-]*-dev\Z")
KEY_VALUE_RE = re.compile(r"\A(?:'([^']*)'|\"([^\"]*)\"|([^:]+)):(?:\s+(.*))?\Z")

passed = 0
failed = 0


def require(condition, detail, error):
    if not condition:
        raise ValueError(error)
    return detail


def check(label, validate):
    global passed, failed
    try:
        detail = validate()
    except (OSError, ValueError, KeyError, TypeError, UnicodeDecodeError) as exc:
        failed += 1
        print(f"FAIL  {label}: {exc}")
        return False
    passed += 1
    print(f"PASS  {label}" + (f" ({detail})" if detail else ""))
    return True


def strip_comment(line):
    quote = None
    index = 0
    while index < len(line):
        ch = line[index]
        if quote:
            if ch == "\\" and quote == '"' and index + 1 < len(line):
                index += 2
                continue
            if ch == quote:
                quote = None
        elif ch in ("'", '"'):
            quote = ch
        elif ch == "#":
            return line[:index].rstrip()
        index += 1
    return line.rstrip()


def unquote(value):
    if len(value) >= 2 and value[0] == value[-1] and value[0] in ("'", '"'):
        return value[1:-1]
    return value


def split_key_value(text):
    match = KEY_VALUE_RE.match(text)
    if not match:
        raise ValueError(f"cannot parse mapping entry: {text!r}")
    key = match.group(1) if match.group(1) is not None else (
        match.group(2) if match.group(2) is not None else match.group(3).strip()
    )
    return key, (match.group(4) or "").strip()


def parse_scalar(text):
    if text.startswith("[") and text.endswith("]"):
        return [unquote(item.strip()) for item in text[1:-1].split(",") if item.strip()]
    if text.startswith("{") and text.endswith("}"):
        result = {}
        for item in text[1:-1].split(","):
            if item.strip():
                key, val = split_key_value(item.strip())
                result[key] = parse_scalar(val)
        return result
    return unquote(text)


class YamlSubset:
    """Indent-based parser for the YAML subset used by GitHub Actions workflows."""

    def __init__(self, text):
        self.lines = []
        for raw in text.splitlines():
            cleaned = strip_comment(raw)
            if not cleaned.strip():
                continue
            indent = len(cleaned) - len(cleaned.lstrip(" "))
            self.lines.append((indent, cleaned.strip(), cleaned))
        self.pos = 0

    def parse(self):
        if not self.lines:
            return {}
        return self.parse_block(self.lines[0][0])

    def parse_block(self, indent):
        if self.pos >= len(self.lines):
            return None
        if self.lines[self.pos][1].startswith("- "):
            return self.parse_seq(indent)
        return self.parse_map(indent)

    def parse_seq(self, indent):
        items = []
        while self.pos < len(self.lines):
            line_indent, content, _ = self.lines[self.pos]
            if line_indent != indent or not content.startswith("- "):
                break
            rest = content[2:].strip()
            self.pos += 1
            if not rest:
                items.append(self.parse_block(indent + 1) if self.pos < len(self.lines)
                             and self.lines[self.pos][0] > indent else None)
            elif KEY_VALUE_RE.match(rest):
                self.lines.insert(self.pos, (indent + 2, rest, rest))
                items.append(self.parse_map(indent + 2))
            else:
                items.append(parse_scalar(rest))
        return items

    def parse_map(self, indent):
        result = {}
        while self.pos < len(self.lines):
            line_indent, content, _ = self.lines[self.pos]
            if line_indent != indent or content.startswith("- "):
                break
            key, val = split_key_value(content)
            self.pos += 1
            if val in ("|", "|-", "|+", ">", ">-", ">+"):
                result[key] = self.parse_block_scalar(indent, val)
            elif not val:
                if self.pos < len(self.lines) and self.lines[self.pos][0] > indent:
                    result[key] = self.parse_block(self.lines[self.pos][0])
                else:
                    result[key] = None
            else:
                result[key] = parse_scalar(val)
        return result

    def parse_block_scalar(self, indent, style):
        collected = []
        while self.pos < len(self.lines) and self.lines[self.pos][0] > indent:
            line_indent, _, raw = self.lines[self.pos]
            collected.append((line_indent, raw))
            self.pos += 1
        if not collected:
            return ""
        block_indent = min(line_indent for line_indent, _ in collected)
        parts = [raw[block_indent:] for _, raw in collected]
        separator = " " if style.startswith(">") else "\n"
        text = separator.join(parts)
        return text if style.endswith("-") else text + "\n"


def as_list(value):
    if value is None:
        return []
    return value if isinstance(value, list) else [value]


def step_runs(step):
    return step.get("run") or ""


def step_uses(step):
    return step.get("uses") or ""


def job_steps(job):
    return [step for step in as_list(job.get("steps")) if isinstance(step, dict)]


def run_commands(jobs, job_name):
    return [step_runs(step) for step in job_steps(jobs[job_name]) if step_runs(step)]


def toolchain_versions(job):
    return [
        (step.get("with") or {}).get("toolchain")
        for step in job_steps(job)
        if "rust-toolchain" in step_uses(step)
    ]


def main():
    global passed, failed
    try:
        text = WORKFLOW.read_text(encoding="utf-8")
        data = YamlSubset(text).parse()
    except (OSError, UnicodeDecodeError, ValueError) as exc:
        print(f"FAIL  parse {WORKFLOW.name}: {exc}")
        print(f"\nSummary: {passed} passed, {failed} failed")
        return 1

    try:
        label = WORKFLOW.relative_to(ROOT).as_posix()
    except ValueError:
        label = str(WORKFLOW)
    print(f"== {label} ==")
    check("workflow is a mapping",
          lambda: require(isinstance(data, dict), "mapping", "top-level YAML is not a mapping"))

    on = data.get("on")
    check("triggers: on is a mapping",
          lambda: require(isinstance(on, dict), "mapping", "missing or invalid 'on' mapping"))
    for trigger in TRIGGERS:
        check(f"trigger: {trigger}",
              lambda t=trigger: require(isinstance(on, dict) and t in on, "present",
                                        f"missing trigger {t}"))

    permissions = data.get("permissions")
    check("permissions.contents: read",
          lambda: require(isinstance(permissions, dict) and permissions.get("contents") == "read",
                          "read", "expected permissions.contents: read"))

    concurrency = data.get("concurrency")
    check("concurrency present",
          lambda: require(isinstance(concurrency, dict) and bool(concurrency.get("group")),
                          "present", "missing concurrency group"))

    jobs = data.get("jobs")
    for job in JOBS:
        check(f"job: {job}",
              lambda j=job: require(isinstance(jobs, dict) and isinstance(jobs.get(j), dict),
                                    "present", f"missing job {j}"))
    if not isinstance(jobs, dict):
        jobs = {}

    runners = {
        "format": "ubuntu",
        "linux": "ubuntu",
        "windows": "windows",
        "macos": "macos",
    }
    for name, expected in runners.items():
        job = jobs.get(name)
        check(f"runs-on: {name} ({expected})",
              lambda j=job, e=expected: require(isinstance(j, dict)
                                                and e in str(j.get("runs-on", "")),
                                                j.get("runs-on") if isinstance(j, dict) else None,
                                                f"expected {e} runner"))

    versions = []
    for name in JOBS:
        if name in jobs:
            versions.extend(toolchain_versions(jobs[name]))
    check("rust-toolchain 1.97.1 in all jobs",
          lambda: require(bool(versions) and all(v == TOOLCHAIN for v in versions),
                          f"{len(versions)} steps",
                          f"expected all toolchain steps to be {TOOLCHAIN}, got {versions}"))
    for name in JOBS:
        if name in jobs:
            check(f"rust-toolchain 1.97.1: {name}",
                  lambda j=jobs[name]: require(bool(toolchain_versions(j))
                                              and all(v == TOOLCHAIN for v in toolchain_versions(j)),
                                              TOOLCHAIN,
                                              f"missing or wrong rust-toolchain: {toolchain_versions(j)}"))

    def require_command(job_name, needle, label):
        def validate():
            commands = run_commands(jobs, job_name)
            if not any(needle in cmd for cmd in commands):
                raise ValueError(f"{needle!r} not found in {job_name} run steps")
            return needle
        check(label, validate)

    require_command("format", "cargo fmt --check", "format: cargo fmt --check")
    require_command("linux", "cargo clippy --all-targets --locked",
                    "linux: cargo clippy --all-targets --locked")
    require_command("linux", "cargo test --locked --all-targets",
                    "linux: cargo test --locked --all-targets")
    require_command("linux", "cargo build --locked", "linux: cargo build --locked")
    for name in ("windows", "macos"):
        require_command(name, "cargo check --all-targets --locked",
                        f"{name}: cargo check --all-targets --locked")

    def apt_packages():
        apt_commands = [cmd for cmd in run_commands(jobs, "linux") if "apt-get install" in cmd]
        if not apt_commands:
            raise ValueError("no apt-get install step in linux job")
        packages = set()
        for cmd in apt_commands:
            packages.update(token for token in re.split(r"[\s\\]+", cmd)
                            if token.endswith("-dev"))
        return packages

    check("linux apt: libasound2-dev",
          lambda: require("libasound2-dev" in apt_packages(), "installed",
                          "libasound2-dev missing from apt install"))
    check("linux apt: X11 dev packages",
          lambda: require(any(X11_DEV_RE.match(p) for p in apt_packages()),
                          ", ".join(sorted(p for p in apt_packages() if X11_DEV_RE.match(p))),
                          "no X11 dev packages in apt install"))

    print(f"\nSummary: {passed} passed, {failed} failed")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
