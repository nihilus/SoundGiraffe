#!/bin/sh
# Verify third-party plugin authors can build against the public plugin API
# (include/soundgiraffe_plugin.h and crates/sg-plugin-api) without app sources.
# Usage: ./tools/check-plugin-api.sh

set -u

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd) || exit 1

failures=0

pass() {
	printf 'PASS  %s\n' "$1"
}

fail() {
	printf 'FAIL  %s\n' "$1"
	failures=$((failures + 1))
}

report_output() {
	printf '%s\n' "$1" | sed 's/^/      /'
}

run_check() {
	local label output status
	label=$1
	shift
	output=$("$@" 2>&1)
	status=$?
	if [ "$status" -eq 0 ]; then
		pass "$label"
	else
		fail "$label (exit $status)"
		report_output "$output"
	fi
}

check_export() {
	local label lib sym
	label=$1
	lib=$2
	sym=$3
	if [ -f "$lib" ] && nm -D --defined-only "$lib" 2>/dev/null | grep -Eq "[[:space:]]T ${sym}\$"; then
		pass "$label"
	else
		fail "$label"
	fi
}

if [ -d /tmp/opencode ]; then
	tmp=$(mktemp -d /tmp/opencode/sg-plugin-api.XXXXXX) || exit 1
else
	tmp=$(mktemp -d) || exit 1
fi
trap 'rm -rf -- "$tmp"' EXIT
trap 'rm -rf -- "$tmp"; exit 1' INT TERM

work=$tmp/sandbox
build=$tmp/build
cargo_target=$tmp/cargo-target
mkdir -p "$work/include" "$work/crates" "$work/examples/plugins/rust-plugin" \
	"$build" "$cargo_target" || exit 1

cp -- "$root/include/soundgiraffe_plugin.h" "$work/include/" || exit 1
cp -R -- "$root/crates/sg-plugin-api" "$work/crates/" || exit 1
cp -- "$root/examples/plugins/hello.c" "$root/examples/plugins/gain_ladspa.c" \
	"$work/examples/plugins/" || exit 1
cp -R -- "$root/examples/plugins/rust-plugin/src" "$work/examples/plugins/rust-plugin/" || exit 1
cp -- "$root/examples/plugins/rust-plugin/Cargo.toml" \
	"$work/examples/plugins/rust-plugin/" || exit 1
if [ -f "$root/examples/plugins/rust-plugin/Cargo.lock" ]; then
	cp -- "$root/examples/plugins/rust-plugin/Cargo.lock" \
		"$work/examples/plugins/rust-plugin/" || exit 1
fi

cd "$work" || exit 1

printf 'SoundGiraffe public plugin API check\n'
printf 'Sandbox: %s\n' "$work"

if [ ! -e "$work/src" ] && [ ! -e "$work/Cargo.toml" ] && [ ! -e "$work/build.rs" ]; then
	pass 'sandbox has only the public plugin API and example sources'
else
	fail 'sandbox contains SoundGiraffe app sources'
fi

run_check 'hello.c compiles with cc -std=c11 -Wall -Wextra -shared -fPIC -Iinclude' \
	cc -std=c11 -Wall -Wextra -shared -fPIC -Iinclude \
	examples/plugins/hello.c -o "$build/libhello.so"
check_export 'hello.c exports soundgiraffe_plugin_entry (nm -D)' \
	"$build/libhello.so" soundgiraffe_plugin_entry

run_check 'rust-plugin compiles with cargo build --release --manifest-path examples/plugins/rust-plugin/Cargo.toml' \
	env CARGO_TARGET_DIR="$cargo_target" cargo build --release \
	--manifest-path examples/plugins/rust-plugin/Cargo.toml
rust_lib=''
for candidate in "$cargo_target/release/librust_example.so" \
	"$cargo_target/release/librust_example.dylib" \
	"$cargo_target/release/rust_example.dll"; do
	if [ -f "$candidate" ]; then
		rust_lib=$candidate
		break
	fi
done
if [ -n "$rust_lib" ]; then
	check_export 'rust-plugin exports soundgiraffe_plugin_entry (nm -D)' \
		"$rust_lib" soundgiraffe_plugin_entry
else
	fail 'rust-plugin cdylib artifact not found in target/release'
fi

# Always check the public crate standalone; this also covers a path dependency
# from rust-plugin to crates/sg-plugin-api.
run_check 'sg-plugin-api compiles with cargo check --manifest-path crates/sg-plugin-api/Cargo.toml' \
	env CARGO_TARGET_DIR="$cargo_target" cargo check \
	--manifest-path crates/sg-plugin-api/Cargo.toml

run_check 'gain_ladspa.c compiles with cc -std=c11 -Wall -Wextra -shared -fPIC -Iinclude' \
	cc -std=c11 -Wall -Wextra -shared -fPIC -Iinclude \
	examples/plugins/gain_ladspa.c -o "$build/libgain_ladspa.so"
check_export 'gain_ladspa.c exports ladspa_descriptor (nm -D)' \
	"$build/libgain_ladspa.so" ladspa_descriptor

printf '\nSummary: %s failure(s)\n' "$failures"
[ "$failures" -eq 0 ]
