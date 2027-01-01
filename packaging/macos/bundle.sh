#!/bin/sh
# Wraps a macOS build of SoundGiraffe in SoundGiraffe.app, so Finder and the Dock show its icon.
#   packaging/macos/bundle.sh [binary] [output-directory]
set -eu

root=$(cd "$(dirname "$0")/../.." && pwd)
binary=${1:-$root/target/release/soundgiraffe}
app=${2:-$root/target}/SoundGiraffe.app
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$root/Cargo.toml" | head -n 1)

mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$binary" "$app/Contents/MacOS/soundgiraffe"
chmod 755 "$app/Contents/MacOS/soundgiraffe"
cp "$root/packaging/macos/soundgiraffe.icns" "$app/Contents/Resources/soundgiraffe.icns"
cat >"$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleExecutable</key>
	<string>soundgiraffe</string>
	<key>CFBundleIconFile</key>
	<string>soundgiraffe</string>
	<key>CFBundleIdentifier</key>
	<string>io.github.nihilus.soundgiraffe</string>
	<key>CFBundleName</key>
	<string>SoundGiraffe</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>CFBundleShortVersionString</key>
	<string>$version</string>
	<key>CFBundleVersion</key>
	<string>$version</string>
	<key>NSHighResolutionCapable</key>
	<true/>
	<key>NSAppleMusicUsageDescription</key>
	<string>SoundGiraffe reads your music library to play and organise tracks.</string>
</dict>
</plist>
EOF
printf 'built %s\n' "$app"
