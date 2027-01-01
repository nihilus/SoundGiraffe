#!/bin/sh
# Reproduce the Wi-Fi/emulator sync check against the desktop --sync-serve.
# Stop the emulator and server when done: they are CPU-heavy under SwiftShader.

SDK="${ANDROID_HOME:-/home/markus/Android/Sdk}"
ADB="$SDK/platform-tools/adb"
EMULATOR="$SDK/emulator/emulator"
SDKMANAGER="$SDK/cmdline-tools/latest/bin/sdkmanager"
AVD_MANAGER="$SDK/cmdline-tools/latest/bin/avdmanager"
AVD="sg_sync_test"
IMAGE="system-images;android-35;google_apis;x86_64"
HOST_IP="$(hostname -I | awk '{print $1}')"
PORT=4783
TOKEN="sg-emulator-test-token"
CONFIG_DIR="${SG_CONFIG_DIR:-/tmp/opencode/sg-sync-config}"
APK="${1:-android/app/build/outputs/apk/debug/app-debug.apk}"

# 1. Install emulator + API 35 image if missing (needs /dev/kvm and ~7 GB free).
test -w /dev/kvm || { echo "No writable /dev/kvm" >&2; exit 1; }
yes | "$SDKMANAGER" --sdk_root="$SDK" "emulator" "$IMAGE" || exit 1
echo no | "$AVD_MANAGER" create avd -n "$AVD" -k "$IMAGE" -d "medium_phone" \
    --path "/tmp/opencode/avd-$AVD" --force || exit 1

# 2. Isolated desktop sync server with two WAV tracks, one playlist, one station.
mkdir -p "$CONFIG_DIR"
SG_CONFIG_DIR="$CONFIG_DIR" target/debug/soundgiraffe --sync-serve \
    --bind 0.0.0.0 --port "$PORT" --sync-token "$TOKEN" &
SERVER_PID=$!
trap 'kill "$SERVER_PID" 2>/dev/null; "$ADB" -s emulator-5554 emu kill 2>/dev/null' EXIT INT TERM

# 3. Boot AVD with KVM acceleration, headless.
"$EMULATOR" -avd "$AVD" -accel on -no-window -no-audio -no-boot-anim \
    -no-snapshot -gpu swiftshader_indirect &
until [ "$("$ADB" -s emulator-5554 shell getprop sys.boot_completed 2>/dev/null | tr -d '\r')" = 1 ]; do
    sleep 3
done
echo "Boot completed"

# 4. Verify HTTP from both host and emulator (Android has no curl; toybox nc does HTTP).
curl -sS -i -H "Authorization: Bearer $TOKEN" "http://$HOST_IP:$PORT/api/v1/ping"
"$ADB" -s emulator-5554 shell "printf 'GET /api/v1/ping HTTP/1.1\r\nHost: $HOST_IP:$PORT\r\nAuthorization: Bearer $TOKEN\r\nConnection: close\r\n\r\n' | toybox nc $HOST_IP $PORT"

# 5. Install APK, point the app at the desktop server, launch Sync tab.
"$ADB" -s emulator-5554 install -r "$APK" || exit 1
"$ADB" -s emulator-5554 shell "run-as com.soundgiraffe.app sh -c 'printf \"%s\\n\" \"<?xml version=\\\"1.0\\\" encoding=\\\"utf-8\\\" standalone=\\\"yes\\\" ?>\" \"<map>\" \"    <string name=\\\"sync_host\\\">$HOST_IP</string>\" \"    <int name=\\\"sync_port\\\" value=\\\"$PORT\\\" />\" \"    <string name=\\\"sync_token\\\">$TOKEN</string>\" \"    <string name=\\\"last_destination\\\">SYNC</string>\" \"</map>\" > shared_prefs/soundgiraffe.xml'"
"$ADB" -s emulator-5554 shell 'am force-stop com.soundgiraffe.app; am start -n com.soundgiraffe.app/.MainActivity'
"$ADB" -s emulator-5554 logcat -v time | grep -i soundgiraffe
