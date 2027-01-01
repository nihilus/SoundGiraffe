#!/bin/sh
# Build the SoundGiraffe example plugins for the current platform.
set -eu

SCRIPT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
ROOT=$(CDPATH= cd -- "$SCRIPT_DIR/../.." && pwd)
INCLUDE_DIR=$ROOT/include
BUILD_DIR=${SG_BUILD_DIR:-$SCRIPT_DIR/build}
mkdir -p "$BUILD_DIR"

case "$(uname -s)" in
    Linux*) os=linux; dll_ext=so; rust_prefix=lib ;;
    Darwin*) os=macos; dll_ext=dylib; rust_prefix=lib ;;
    MINGW*|MSYS*|CYGWIN*) os=windows; dll_ext=dll; rust_prefix= ;;
    *) echo "build.sh: unsupported OS: $(uname -s)" >&2; exit 1 ;;
esac

find_program() {
    for name in "$@"; do
        if command -v "$name" >/dev/null 2>&1; then
            printf '%s\n' "$name"
            return 0
        fi
    done
    return 1
}

if [ -n "${CC:-}" ]; then
    if command -v "$CC" >/dev/null 2>&1; then
        compiler=$CC
    else
        echo "build.sh: CC='$CC' not found" >&2
        exit 1
    fi
elif [ "$os" = windows ]; then
    compiler=$(find_program gcc clang cl cc) || {
        echo "build.sh: no C compiler found (install MinGW-w64 or MSVC)" >&2
        exit 1
    }
elif [ "$os" = macos ]; then
    compiler=$(find_program clang cc gcc) || {
        echo "build.sh: no C compiler found (install Xcode Command Line Tools)" >&2
        exit 1
    }
else
    compiler=$(find_program cc clang gcc) || {
        echo "build.sh: no C compiler found" >&2
        exit 1
    }
fi

compiler_base=${compiler##*/}
compiler_base=${compiler_base%.exe}
case "$compiler_base" in
    cl) msvc=1 ;;
    *) msvc=0 ;;
esac

if [ "$os" = windows ]; then
    if [ -n "${APPDATA:-}" ]; then
        appdata=$(printf '%s' "$APPDATA" | sed 's/\\/\//g; s/\/*$//')
        default_dir=$appdata/soundgiraffe/plugins
    else
        default_dir=$HOME/AppData/Roaming/soundgiraffe/plugins
    fi
else
    default_dir=$HOME/.config/soundgiraffe/plugins
fi
plugin_dir=${SG_PLUGIN_DIR:-$default_dir}
mkdir -p "$plugin_dir"

compile_c() {
    src=$1
    stem=$2
    out=$BUILD_DIR/$stem.$dll_ext
    if [ "$msvc" = 1 ]; then
        src_arg=$src
        include_arg=$INCLUDE_DIR
        if command -v cygpath >/dev/null 2>&1; then
            src_arg=$(cygpath -w "$src")
            include_arg=$(cygpath -w "$INCLUDE_DIR")
        fi
        (cd "$BUILD_DIR" && cl /nologo /LD /O2 /utf-8 "/I$include_arg" "$src_arg" "/Fe:$stem.$dll_ext")
    elif [ "$os" = macos ]; then
        "$compiler" -std=c11 -I"$INCLUDE_DIR" -fPIC -dynamiclib -O2 -Wall -Wextra "$src" -o "$out"
    else
        "$compiler" -std=c11 -I"$INCLUDE_DIR" -fPIC -shared -O2 -Wall -Wextra "$src" -o "$out"
    fi
    printf '%s\n' "$out"
}

write_manifest() {
    file=$1
    name=$2
    entry=$3
    cat > "$file" <<EOF
name=$name
kind=native
entry=$entry
enabled=1
EOF
}

echo "build.sh: OS=$os compiler=$compiler"
echo "build.sh: plugin dir=$plugin_dir"

run_hello=0
run_rust=0

if [ -f "$SCRIPT_DIR/hello.c" ]; then
    out=$(compile_c "$SCRIPT_DIR/hello.c" hello_plugin)
    cp "$out" "$plugin_dir/"
    write_manifest "$plugin_dir/hello-native.sgplugin" "Hello Native" "hello_plugin.$dll_ext"
    echo "built $out -> $plugin_dir/hello_plugin.$dll_ext"
    run_hello=1
fi

if [ -f "$SCRIPT_DIR/gain_ladspa.c" ]; then
    if [ "$os" = windows ]; then
        gain_stem=gain_ladspa
    else
        gain_stem=libgain_ladspa
    fi
    out=$(compile_c "$SCRIPT_DIR/gain_ladspa.c" "$gain_stem")
    cp "$out" "$plugin_dir/"
    echo "built $out -> $plugin_dir/$gain_stem.$dll_ext"
else
    echo "build.sh: gain_ladspa.c not found in $SCRIPT_DIR; skipping LADSPA example"
fi

if command -v cargo >/dev/null 2>&1 && [ -f "$SCRIPT_DIR/rust-plugin/Cargo.toml" ]; then
    cargo build --release --manifest-path "$SCRIPT_DIR/rust-plugin/Cargo.toml"
    built=$SCRIPT_DIR/rust-plugin/target/release/${rust_prefix}rust_example.$dll_ext
    cp "$built" "$BUILD_DIR/rust_example.$dll_ext"
    cp "$built" "$plugin_dir/rust_example.$dll_ext"
    write_manifest "$plugin_dir/rust-example.sgplugin" "Rust Example" "rust_example.$dll_ext"
    echo "built $built -> $plugin_dir/rust_example.$dll_ext"
    run_rust=1
else
    echo "build.sh: cargo unavailable or rust-plugin/Cargo.toml missing; skipping Rust example"
fi

printf '\nVerify with:\n'
printf '  soundgiraffe --list-plugins --plugin-dir "%s"\n' "$plugin_dir"
if [ "$run_hello" = 1 ]; then
    printf '  soundgiraffe --plugin-dir "%s" --run-plugin "Hello Native"\n' "$plugin_dir"
fi
if [ "$run_rust" = 1 ]; then
    printf '  soundgiraffe --plugin-dir "%s" --run-plugin "Rust Example"\n' "$plugin_dir"
fi
