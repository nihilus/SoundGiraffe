#!/bin/sh
# Release checks, build and artifact checksums.
# Usage: scripts/release.sh [--icons]
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"

refresh_icons=0
for arg in "$@"; do
	case "$arg" in
	--icons)
		refresh_icons=1
		;;
	-h|--help)
		printf 'usage: %s [--icons]\n' "$0"
		exit 0
		;;
	*)
		printf 'unknown argument: %s\n' "$arg" >&2
		printf 'usage: %s [--icons]\n' "$0" >&2
		exit 2
		;;
	esac
done

print_checksums() {
	# shellcheck disable=SC3043
	local file
	for file in "$@"; do
		[ -f "$file" ] || continue
		if command -v sha256sum >/dev/null 2>&1; then
			sha256sum "$file"
		else
			shasum -a 256 "$file"
		fi
	done
}

if [ "$refresh_icons" -eq 1 ]; then
	sh packaging/icons.sh
fi

cargo fmt --check
cargo clippy --all-targets --locked
cargo test --locked --all-targets
cargo build --release --locked

binary='target/release/soundgiraffe'
if [ -f "$binary.exe" ]; then
	binary="$binary.exe"
fi

printf '\nArtifact SHA-256 checksums\n'
if [ "$(uname -s)" = "Darwin" ]; then
	sh packaging/macos/bundle.sh
	print_checksums \
		"$binary" \
		target/SoundGiraffe.app/Contents/MacOS/soundgiraffe \
		target/SoundGiraffe.app/Contents/Resources/soundgiraffe.icns \
		target/SoundGiraffe.app/Contents/Info.plist
else
	print_checksums "$binary"
fi

if [ "$refresh_icons" -eq 1 ]; then
	print_checksums \
		docs/icon.png \
		packaging/macos/icon.png \
		packaging/windows/soundgiraffe.ico \
		packaging/macos/soundgiraffe.icns \
		packaging/icons/*.png
fi
