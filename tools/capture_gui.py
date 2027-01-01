#!/usr/bin/env python3
"""Launch SoundGiraffe, wait for its window, and capture both skins as PNGs."""

import hashlib
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SHOTS = ROOT / "docs" / "screenshots"
FALLBACK = Path("/tmp/opencode")
DISPLAYS = (":0", ":99")
WINDOW_TIMEOUT = 30.0
POLL_INTERVAL = 0.25
BUILD_TIMEOUT = 600

PROFILES = (
    ("live-modern-dark.png", "dark", "modern"),
    ("live-winamp-classic.png", "dark", "winamp-classic"),
)


def run(cmd, *, env=None, timeout=30):
    return subprocess.run(
        cmd,
        env=env,
        timeout=timeout,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )


def find_binary():
    for name in ("release", "debug"):
        candidate = ROOT / "target" / name / "soundgiraffe"
        if candidate.is_file() and os.access(candidate, os.X_OK):
            return candidate, None
    try:
        result = run(["cargo", "build", "--offline"], env=os.environ.copy(), timeout=BUILD_TIMEOUT)
    except (OSError, subprocess.TimeoutExpired) as exc:
        return None, f"cargo build --offline could not run: {exc}"
    if result.returncode != 0:
        return None, f"cargo build --offline failed (exit {result.returncode}):\n{result.stdout}{result.stderr}".strip()
    candidate = ROOT / "target" / "debug" / "soundgiraffe"
    if candidate.is_file() and os.access(candidate, os.X_OK):
        return candidate, None
    return None, "cargo build succeeded but target/debug/soundgiraffe is missing"


def pick_display():
    available = set()
    x11 = Path("/tmp/.X11-unix")
    if x11.is_dir():
        available = {f":{p.name[1:]}" for p in x11.iterdir() if p.name.startswith("X")}
    return [d for d in DISPLAYS if d in available] or list(DISPLAYS)


def display_env(display):
    env = os.environ.copy()
    env["DISPLAY"] = display
    env.pop("WAYLAND_DISPLAY", None)
    return env


def window_ids(env):
    ids = []
    if shutil.which("wmctrl"):
        result = run(["wmctrl", "-l"], env=env, timeout=5)
        if result.returncode == 0:
            for line in result.stdout.splitlines():
                parts = line.split(None, 3)
                if len(parts) >= 4 and "soundgiraffe" in parts[3].lower():
                    ids.append(parts[0])
    if shutil.which("xdotool"):
        result = run(["xdotool", "search", "--name", "SoundGiraffe"], env=env, timeout=5)
        if result.returncode == 0:
            ids.extend(line.strip() for line in result.stdout.splitlines() if line.strip())
    return list(dict.fromkeys(ids))


def activate(env, ids):
    if shutil.which("wmctrl") and ids:
        run(["wmctrl", "-i", "-a", ids[0]], env=env, timeout=5)
    elif shutil.which("xdotool") and ids:
        run(["xdotool", "windowactivate", "--sync", ids[0]], env=env, timeout=5)


def capture_root(env, path):
    result = run(["import", "-window", "root", str(path)], env=env, timeout=20)
    if result.returncode != 0:
        return False, result.stderr.strip() or f"import exited {result.returncode}"
    try:
        data = path.read_bytes()
    except OSError as exc:
        return False, str(exc)
    if len(data) < 1024 or not data.startswith(b"\x89PNG\r\n\x1a\n"):
        return False, "import produced no valid PNG"
    return True, None


def output_dir():
    if shutil.which("import"):
        try:
            SHOTS.mkdir(parents=True, exist_ok=True)
            return SHOTS
        except OSError:
            pass
    FALLBACK.mkdir(parents=True, exist_ok=True)
    return FALLBACK


def wait_for_window(proc, env, baseline_hash, tmpdir):
    has_tool = bool(shutil.which("wmctrl") or shutil.which("xdotool"))
    deadline = time.monotonic() + WINDOW_TIMEOUT
    probe = tmpdir / "probe.png"
    while time.monotonic() < deadline:
        if proc.poll() is not None:
            return None, f"app exited early with code {proc.returncode}"
        if has_tool:
            ids = window_ids(env)
            if ids:
                return ids, None
        else:
            ok, err = capture_root(env, probe)
            if ok and hashlib.sha256(probe.read_bytes()).hexdigest() != baseline_hash:
                return [], None
            if not ok and err:
                return None, err
        time.sleep(POLL_INTERVAL)
    return None, "timed out waiting for the SoundGiraffe window"


def stop_app(proc):
    if proc is None or proc.poll() is not None:
        return
    try:
        proc.terminate()
        proc.wait(timeout=5)
    except subprocess.TimeoutExpired:
        proc.kill()
        proc.wait(timeout=5)
    except OSError:
        pass


def main():
    binary, blocker = find_binary()
    if blocker:
        print(blocker, file=sys.stderr)
        return 1

    if not shutil.which("import"):
        print("blocker: ImageMagick 'import' is not installed", file=sys.stderr)
        return 1

    displays = pick_display()
    out_dir = output_dir()
    captured = []
    errors = []

    with tempfile.TemporaryDirectory(prefix="soundgiraffe_capture_", dir=str(FALLBACK)) as tmp:
        tmpdir = Path(tmp)
        for display in displays:
            env = display_env(display)
            baseline = tmpdir / "baseline.png"
            ok, err = capture_root(env, baseline)
            baseline_hash = hashlib.sha256(baseline.read_bytes()).hexdigest() if ok else None
            try:
                for name, theme, skin in PROFILES:
                    settings = tmpdir / f"settings-{skin}.txt"
                    settings.write_text(f"theme\t{theme}\nskin\t{skin}\n")
                    app_env = env.copy()
                    app_env["SG_SETTINGS"] = str(settings)
                    log_path = tmpdir / f"{skin}.log"
                    proc = None
                    try:
                        with log_path.open("wb") as log:
                            proc = subprocess.Popen(
                                [str(binary)],
                                cwd=str(ROOT),
                                env=app_env,
                                stdout=log,
                                stderr=subprocess.STDOUT,
                            )
                            ids, err = wait_for_window(proc, env, baseline_hash, tmpdir)
                            if err:
                                detail = log_path.read_text(errors="replace").strip()
                                raise RuntimeError(f"{display} {skin}: {err}" + (f"\n{detail[-2000:]}" if detail else ""))
                            activate(env, ids or [])
                            time.sleep(0.4)
                            target = out_dir / name
                            ok, err = capture_root(env, target)
                            if not ok:
                                fallback_target = FALLBACK / name
                                ok, err = capture_root(env, fallback_target)
                                target = fallback_target
                            if not ok:
                                raise RuntimeError(f"{display} {skin}: capture failed: {err}")
                            captured.append(str(target))
                    finally:
                        stop_app(proc)
            except RuntimeError as exc:
                errors.append(str(exc))
                continue
            if len(captured) == len(PROFILES):
                break

    for path in captured:
        print(path)
    if len(captured) < len(PROFILES):
        for err in errors:
            print(err, file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
