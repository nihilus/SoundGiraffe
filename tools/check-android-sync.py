#!/usr/bin/env python3
"""Static gate verifying Android sync implementation matches desktop Sync v1.

Checks manifest permissions and Car App registration, the SyncClient HTTP API,
peer Wi-Fi/LAN, Bluetooth SPP and phone-to-phone protocol constants, the USB
bundle and SGPL codec versions, and the transport ordering in SyncScreen.
Stdlib-only and read-only; prints PASS/FAIL per check and exits 1 on failures.
"""

import re
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
MANIFEST = "android/app/src/main/AndroidManifest.xml"
DATA = "android/app/src/main/java/com/soundgiraffe/app/data"
SCREEN = "android/app/src/main/java/com/soundgiraffe/app/ui/screens/SyncScreen.kt"
ANDROID_NS = "{http://schemas.android.com/apk/res/android}"
SPP_UUID = "00001101-0000-1000-8000-00805F9B34FB"
REQUIRED_PERMISSIONS = (
    "INTERNET",
    "ACCESS_NETWORK_STATE",
    "FOREGROUND_SERVICE_MEDIA_PLAYBACK",
    "BLUETOOTH_CONNECT",
    "BLUETOOTH_SCAN",
)
PEER_MESSAGE_TYPES = ("HELLO", "PLAYLIST", "TRACK", "CHUNK", "DONE", "ERROR")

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


def read_text(rel):
    return (ROOT / rel).read_text(encoding="utf-8")


def blank_range(out, start, end):
    for index in range(start, end):
        if out[index] != "\n":
            out[index] = " "


def strip_comments(src):
    """Replace Kotlin comments with spaces, preserving newlines and strings."""
    out = list(src)
    i = 0
    n = len(src)
    while i < n:
        if src.startswith('"""', i):
            end = src.find('"""', i + 3)
            i = n if end < 0 else end + 3
            continue
        ch = src[i]
        if ch in ('"', "'"):
            i += 1
            while i < n:
                if src[i] == "\\":
                    i += 2
                elif src[i] == ch:
                    i += 1
                    break
                else:
                    i += 1
            continue
        if src.startswith("//", i):
            end = src.find("\n", i)
            end = n if end < 0 else end
            blank_range(out, i, end)
            i = end
            continue
        if src.startswith("/*", i):
            end = src.find("*/", i + 2)
            end = n if end < 0 else end + 2
            blank_range(out, i, end)
            i = end
            continue
        i += 1
    return "".join(out)


def blank_strings(code):
    """Replace Kotlin string literal contents with spaces, preserving newlines."""
    out = list(code)
    i = 0
    n = len(code)
    while i < n:
        if code.startswith('"""', i):
            end = code.find('"""', i + 3)
            end = n if end < 0 else end + 3
            blank_range(out, i, end)
            i = end
            continue
        ch = code[i]
        if ch in ('"', "'"):
            start = i
            i += 1
            while i < n:
                if code[i] == "\\":
                    i += 2
                elif code[i] == ch:
                    i += 1
                    break
                else:
                    i += 1
            blank_range(out, start, i)
            continue
        i += 1
    return "".join(out)


def find_val(code, name):
    pattern = (r"^\s*(?:(?:private|public|internal|protected|override|open|static)\s+)*"
               r"(?:const\s+)?val\s+" + re.escape(name) +
               r"\s*(?::\s*[^=\n]+)?=\s*([^\n]+)")
    match = re.search(pattern, code, re.M)
    return match.group(1).strip() if match else None


def string_value(expr):
    if expr is None:
        return None
    match = re.fullmatch(r'"((?:[^"\\]|\\.)*)"', expr.strip())
    return match.group(1) if match else None


def check_val(code, label, name, expected):
    actual = find_val(code, name)
    if expected.startswith('"'):
        ok = string_value(actual) == expected.strip('"')
    else:
        ok = actual == expected
    return report(ok, label,
                  f"{name} = {actual}" if ok
                  else f"expected {name} = {expected}, got {actual or 'missing declaration'}")


def has_function(code, name):
    return re.search(rf"\bfun\s+{re.escape(name)}\s*\(", code) is not None


def function_body(code, name):
    """Return the source between the braces of fun name(...)."""
    skeleton = blank_strings(code)
    match = re.search(rf"\bfun\s+{re.escape(name)}\s*\(", skeleton)
    if match is None:
        return None
    open_brace = skeleton.find("{", match.end())
    if open_brace < 0:
        return None
    depth = 0
    for index in range(open_brace, len(skeleton)):
        ch = skeleton[index]
        if ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
            if depth == 0:
                return code[open_brace + 1:index]
    return None


def check_manifest():
    print("\n== 1. AndroidManifest.xml ==")
    try:
        root = ET.fromstring(read_text(MANIFEST))
    except (OSError, ET.ParseError) as exc:
        report(False, MANIFEST, str(exc))
        return
    permissions = {
        elem.get(ANDROID_NS + "name")
        for elem in root.findall("uses-permission")
    }
    for name in REQUIRED_PERMISSIONS:
        full = "android.permission." + name
        report(full in permissions, f"permission {name}",
               "declared" if full in permissions else "missing <uses-permission>")
    car_media = False
    for service in root.findall("application/service"):
        for intent in service.findall("intent-filter"):
            actions = {e.get(ANDROID_NS + "name") for e in intent.findall("action")}
            categories = {e.get(ANDROID_NS + "name") for e in intent.findall("category")}
            if ("androidx.car.app.CarAppService" in actions and
                    "androidx.car.app.category.MEDIA" in categories):
                car_media = True
    report(car_media, "CarAppService MEDIA category",
           "declared" if car_media else "missing androidx.car.app.category.MEDIA intent-filter")


def check_sync_client():
    print("\n== 2. SyncClient.kt (desktop Sync v1) ==")
    try:
        code = strip_comments(read_text(f"{DATA}/SyncClient.kt"))
    except OSError as exc:
        report(False, "SyncClient.kt", str(exc))
        return
    check_val(code, "DISCOVERY_PORT", "DISCOVERY_PORT", "4784")
    for name in ("discoverDesktop", "fetchSyncState", "pushDelta"):
        report(has_function(code, name), f"{name}()",
               "present" if has_function(code, name) else "missing function")
    download = function_body(code, "downloadTrack")
    report(download is not None and '"Range"' in download,
           "downloadTrack() Range resume",
           'Range header present' if download and '"Range"' in download else "missing Range header")
    upload = function_body(code, "uploadTrack")
    sg_headers = sorted(set(re.findall(r'"X-SG-[A-Za-z]+"', upload or "")))
    report(upload is not None and '"X-SG-' in upload,
           "uploadTrack() X-SG-* metadata headers",
           ", ".join(sg_headers) if sg_headers else "missing X-SG-* headers")


def check_peer_wifi_sync():
    print("\n== 3. PeerWifiSync.kt (phone-to-phone Wi-Fi/LAN) ==")
    try:
        code = strip_comments(read_text(f"{DATA}/PeerWifiSync.kt"))
    except OSError as exc:
        report(False, "PeerWifiSync.kt", str(exc))
        return
    check_val(code, "PEER_PORT", "PEER_PORT", "4785")
    check_val(code, "DISCOVERY_PORT", "DISCOVERY_PORT", "4786")
    for route in ("/api/v1/sync/state", "/api/v1/files", "/api/v1/sync/delta"):
        present = f'"{route}' in code
        report(present, route, "present" if present else "missing route")


def check_bluetooth_sync():
    print("\n== 4. Bluetooth sync ==")
    try:
        bt = strip_comments(read_text(f"{DATA}/BluetoothSync.kt"))
        peer = strip_comments(read_text(f"{DATA}/BluetoothPeerSync.kt"))
    except OSError as exc:
        report(False, "Bluetooth sources", str(exc))
        return
    uuid_expr = find_val(bt, "SPP_UUID")
    ok = uuid_expr is not None and SPP_UUID in uuid_expr
    report(ok, "BluetoothSync.kt: SPP_UUID",
           uuid_expr if ok else f"expected UUID {SPP_UUID}, got {uuid_expr or 'missing'}")
    check_val(peer, "BluetoothPeerSync.kt: PEER_PROTOCOL_VERSION",
              "PEER_PROTOCOL_VERSION", "1")
    enum_match = re.search(r"enum\s+class\s+PeerMessageType\s*\{([^}]*)\}",
                           blank_strings(peer))
    enum_body = enum_match.group(1) if enum_match else ""
    present = [name for name in PEER_MESSAGE_TYPES
               if re.search(rf"\b{name}\b", enum_body)]
    ok = len(present) == len(PEER_MESSAGE_TYPES)
    report(ok, "BluetoothPeerSync.kt: PeerMessageType",
           ", ".join(PEER_MESSAGE_TYPES) if ok
           else f"missing: {', '.join(n for n in PEER_MESSAGE_TYPES if n not in present)}")


def check_usb_and_sgpl():
    print("\n== 5. USB bundle and SGPL codec ==")
    try:
        usb = strip_comments(read_text(f"{DATA}/UsbSyncManager.kt"))
        sgpl = strip_comments(read_text(f"{DATA}/SgplCodec.kt"))
    except OSError as exc:
        report(False, "USB/SGPL sources", str(exc))
        return
    check_val(usb, 'UsbSyncManager.kt: BUNDLE_DIR', 'BUNDLE_DIR', '"SoundGiraffe"')
    check_val(usb, 'UsbSyncManager.kt: MANIFEST', 'MANIFEST', '"soundgiraffe-sync.json"')
    check_val(usb, 'UsbSyncManager.kt: VERSION', 'VERSION', '1')
    check_val(sgpl, 'SgplCodec.kt: VERSION', 'VERSION', '1')


def check_sync_screen():
    print("\n== 6. SyncScreen.kt transport ordering ==")
    try:
        text = read_text(SCREEN)
    except OSError as exc:
        report(False, "SyncScreen.kt", str(exc))
        return
    primary = re.search(r"1\.\s*Wi-Fi\s*/\s*LAN\s*[—-]\s*primary transport", text)
    secondary = re.search(r"2\.\s*Peer-to-Peer(?:\s*\([^)]*\))?\s*[—-]\s*secondary", text)
    selector = text.find("PeerTransport.entries.forEach")
    ok = (primary is not None and secondary is not None and selector > 0 and
          primary.end() < secondary.start() < selector)
    report(ok, "Wi-Fi/LAN primary section before peer transports",
           "primary first, peer section second" if ok else "missing or out-of-order transport sections")
    enum_match = re.search(r"enum\s+class\s+PeerTransport\b[^{]*\{([^}]*)\}", text)
    enum_body = enum_match.group(1) if enum_match else ""
    options = re.findall(r'\b(WIFI|USB|BLUETOOTH)\s*\(', enum_body)
    branches = text.find("when (peerTransport)")
    ok = options == ["WIFI", "USB", "BLUETOOTH"] and branches > selector
    report(ok, "peer transport options (Wi-Fi/LAN, USB, Bluetooth)",
           " -> ".join(options) if ok else "missing or out-of-order PeerTransport options")


def main():
    print("SoundGiraffe Android sync consistency static gate")
    print(f"Root: {ROOT}")
    for check in (check_manifest, check_sync_client, check_peer_wifi_sync,
                  check_bluetooth_sync, check_usb_and_sgpl, check_sync_screen):
        try:
            check()
        except (OSError, UnicodeDecodeError, ValueError) as exc:
            report(False, check.__name__, str(exc))
    print(f"\nSummary: {passed} passed, {failed} failed")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
