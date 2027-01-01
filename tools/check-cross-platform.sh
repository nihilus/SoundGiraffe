#!/bin/sh
# Read-only static audit of platform assumptions in src/, build.rs and CI.
# Usage: ./tools/check-cross-platform.sh
# Exit 0 when no forbidden patterns are found and required gates are present.
# shellcheck disable=SC3043
# local is supported by dash, BusyBox ash and bash (POSIX sh + local).

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd) || exit 1
cd "$root" || exit 1
ci='.github/workflows/build.yml'

failures=0
warnings=0

pass() {
	printf 'PASS  %s\n' "$1"
}

fail() {
	printf 'FAIL  %s\n' "$1"
	failures=$((failures + 1))
}

report_hits() {
	printf '%s\n' "$1" | sed 's/^/      /'
}

# Any match in code or comments is a hardcoded path assumption.
check_absent() {
	local label pattern hits status
	label=$1
	pattern=$2
	shift 2
	hits=$(grep -nE -- "$pattern" "$@" 2>&1)
	status=$?
	if [ "$status" -eq 1 ]; then
		pass "$label"
	elif [ "$status" -eq 0 ]; then
		fail "$label"
		report_hits "$hits"
	else
		fail "$label (grep error)"
		report_hits "$hits"
	fi
}

# Token mentions in documentation comments are allowed (e.g. "no aws-lc-rs").
check_absent_code() {
	local label pattern hits
	label=$1
	pattern=$2
	shift 2
	hits=$(grep -nE -- "$pattern" "$@" | grep -vE ':[0-9]+:[[:space:]]*(//|/\*|\*)')
	if [ -z "$hits" ]; then
		pass "$label"
	else
		fail "$label"
		report_hits "$hits"
	fi
}

check_all_present() {
	local label file token missing=''
	label=$1
	file=$2
	shift 2
	for token in "$@"; do
		if ! grep -Fq -- "$token" "$file"; then
			missing="$missing $token"
		fi
	done
	if [ -z "$missing" ]; then
		pass "$label"
	else
		fail "$label (missing:${missing# })"
	fi
}

# gsettings is only valid behind the non-Windows/non-macOS early return in desktop.rs.
check_gsettings_gate() {
	local hits status guard_line guard_block
	hits=$(grep -n 'gsettings' src/*.rs 2>&1)
	status=$?
	if [ "$status" -eq 1 ]; then
		pass 'no gsettings calls in src/'
		return 0
	elif [ "$status" -ne 0 ]; then
		fail 'gsettings scan failed'
		report_hits "$hits"
		return 0
	fi
	code_hits=$(printf '%s\n' "$hits" | grep -vE ':[0-9]+:[[:space:]]*(//|/\*|\*)')
	if [ -z "$code_hits" ]; then
		pass 'no gsettings calls in src/'
		return 0
	fi
	if printf '%s\n' "$code_hits" | grep -vq '^src/desktop.rs:'; then
		fail 'gsettings used outside src/desktop.rs'
		printf '%s\n' "$code_hits" | grep -v '^src/desktop.rs:' | sed 's/^/      /'
		return 0
	fi
	guard_line=$(grep -n 'if cfg!(any(windows, target_os = "macos"))' src/desktop.rs | head -n 1 | cut -d: -f1)
	if [ -z "$guard_line" ]; then
		fail 'src/desktop.rs has no Windows/macOS guard before gsettings'
		return 0
	fi
	guard_block=$(sed -n "${guard_line},$((guard_line + 2))p" src/desktop.rs)
	if printf '%s\n' "$code_hits" | awk -F: -v guard="$guard_line" '$2 <= guard { early = 1 } END { exit early }' \
		&& printf '%s\n' "$guard_block" | grep -Fq 'return None'; then
		pass 'gsettings gated by Windows/macOS early return in src/desktop.rs'
	else
		fail 'gsettings is not gated by the Windows/macOS early return in src/desktop.rs'
	fi
}

check_line_endings() {
	local crlf
	crlf=$(grep -l "$(printf '\r')" src/*.rs build.rs "$ci" 2>/dev/null)
	if [ -z "$crlf" ]; then
		pass 'LF line endings in src/*.rs, build.rs and CI workflow'
	else
		fail 'CRLF line endings found'
		printf '%s\n' "$crlf" | sed 's/^/      /'
	fi
}

printf 'SoundGiraffe cross-platform static audit\n'
printf 'Root: %s\n' "$root"

for required in src/*.rs build.rs Cargo.toml Cargo.lock "$ci"; do
	if [ ! -f "$required" ]; then
		fail "required file missing: $required"
		exit 1
	fi
done

printf '\n== Forbidden platform assumptions ==\n'
check_absent 'no hardcoded /home/ or /Users/ paths' '/(home|Users)/' src/*.rs build.rs
check_absent 'no hardcoded Windows drive/user paths' '[A-Za-z]:\\+' src/*.rs build.rs
check_absent 'no ungated Unix/Windows-only std::os or libc:: calls' 'std::os::windows|libc::' src/*.rs build.rs
# std::os::unix is permitted only directly behind a #[cfg(unix)] gate (e.g. lastfm.rs 0600 secrets).
if grep -n 'std::os::unix' src/*.rs build.rs | while IFS=: read -r file line rest; do
    prev=$(sed -n "$((line - 1))p" "$file")
    case "$prev" in *'#[cfg(unix)]'*) ;; *) echo "ungated: $file:$line";; esac
done | grep -q .; then
    fail 'no ungated Unix-only std::os::unix imports'
else
    pass 'no ungated Unix-only std::os::unix imports'
fi
check_absent 'no Unix socket APIs' 'Unix(Stream|Listener|Datagram|Socket)::|std::os::fd' src/*.rs
check_absent_code 'no hardcoded .so/.dylib/.dll extensions in code' '"(lib)?[A-Za-z0-9_.-]+\.(so|dylib|dll)"' src/*.rs
check_absent_code 'no cmake/aws-lc-rs/OpenSSL TLS dependencies' 'aws-lc-rs|cmake|native-tls|openssl-sys' Cargo.toml Cargo.lock build.rs src/*.rs
check_gsettings_gate

printf '\n== Platform gating and expected integration ==\n'
check_all_present 'config/cache resolution in src/paths.rs' src/paths.rs \
	'SG_CONFIG_DIR' 'cfg!(windows)' 'cfg!(target_os = "macos")' \
	'APPDATA' 'LOCALAPPDATA' 'XDG_CONFIG_HOME' 'XDG_CACHE_HOME'
check_all_present 'settings path override and sync bind in src/settings.rs' src/settings.rs \
	'SG_SETTINGS' 'paths::file("settings.txt")' 'sync_bind_address'
check_all_present 'platform-gated desktop install and macOS icon in src/main.rs' src/main.rs \
	'cfg!(any(windows, target_os = "macos"))' '#[cfg(target_os = "macos")]' \
	'include_bytes!("../packaging/macos/icon.png")'
check_all_present 'Windows resource gating in build.rs' build.rs \
	'CARGO_CFG_TARGET_OS' '"windows"' 'winresource'
check_all_present 'portable native plugin loader in src/plugins.rs' src/plugins.rs \
	'libloading' 'std::env::consts::DLL_EXTENSION'
check_all_present 'DLL_EXTENSION dialog filter in src/app.rs' src/app.rs \
	'std::env::consts::DLL_EXTENSION'
check_all_present 'rustls ring TLS in Cargo.toml and src/web.rs' Cargo.toml \
	'rustls' 'features = ["ring"' 'ureq'
check_all_present 'ring provider selection in src/web.rs' src/web.rs \
	'rustls::crypto::ring::default_provider()' 'TlsProvider::Rustls'
check_all_present 'rodio/cpal audio engine in src/audio.rs' src/audio.rs \
	'rodio' 'DeviceSinkBuilder::open_default_sink'
check_all_present 'cpal platform backends in Cargo.lock' Cargo.lock \
	'name = "cpal"' 'name = "alsa"' 'name = "coreaudio-rs"'
check_all_present 'portable TCP sync server in src/sync.rs' src/sync.rs \
	'TcpListener::bind'

printf '\n== Line endings and CI matrix ==\n'
check_line_endings
check_all_present 'Linux ALSA and X11 dev packages in CI' "$ci" \
	'libasound2-dev' 'libxcb-render0-dev' 'libxcb-shape0-dev' \
	'libxcb-xfixes0-dev' 'libxkbcommon-dev'
check_all_present 'Windows and macOS CI runners' "$ci" \
	'runs-on: windows-latest' 'runs-on: macos-latest' 'toolchain: 1.97.1'
checks=$(grep -Fc 'cargo check --all-targets --locked' "$ci")
if [ "$checks" -ge 2 ]; then
	pass 'Windows and macOS compile checks in CI (cargo check --all-targets --locked)'
else
	fail 'expected two cargo check commands for Windows and macOS in CI'
fi

printf '\nSummary: %s failure(s), %s warning(s)\n' "$failures" "$warnings"
[ "$failures" -eq 0 ]
