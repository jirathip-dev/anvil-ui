#!/usr/bin/env bash
# Builds anvil-ffi for Apple and lays out the `AnvilFFI` Swift package in apple/AnvilFFI:
#   AnvilFFIRust.xcframework             static library for macOS (arm64 + x86_64), iOS device, and iOS Simulator (arm64)
#   Sources/AnvilFFI/anvil_ffi.swift     UniFFI 0.33 Swift 6 bindings, generated from the same build
# Both outputs are generated (git-ignored); rerun after any change to crates/anvil-ffi.
#
# Usage: scripts/build-apple-ffi.sh [--release] [--platforms macos,ios,ios-sim]
#   --release     optimized libraries (default: debug, quicker for local tests)
#   --platforms   only these slices (default: all three); `swift test` needs `macos`
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
pkg="$root/apple/AnvilFFI"
profile=debug
cargo_profile=()
platforms="macos,ios,ios-sim"

while (($#)); do
    case "$1" in
        --release) profile=release; cargo_profile=(--release) ;;
        --platforms) platforms="${2:?--platforms needs a list}"; shift ;;
        -h | --help) sed -n '2,9p' "$0"; exit 0 ;;
        *) echo "unknown option: $1" >&2; exit 2 ;;
    esac
    shift
done

targets_for() {
    case "$1" in
        macos) echo "aarch64-apple-darwin x86_64-apple-darwin" ;;
        ios) echo "aarch64-apple-ios" ;;
        ios-sim) echo "aarch64-apple-ios-sim" ;;
        *) echo "unknown platform: $1 (macos, ios, ios-sim)" >&2; exit 2 ;;
    esac
}

IFS=, read -r -a wanted <<<"$platforms"
if ((${#wanted[@]} == 0)); then
    echo "empty --platforms list (macos, ios, ios-sim)" >&2
    exit 2
fi
seen_platforms=" "
for platform in "${wanted[@]}"; do
    platform_targets="$(targets_for "$platform")"
    if [[ "$seen_platforms" == *" $platform "* ]]; then
        echo "duplicate platform: $platform (macos, ios, ios-sim)" >&2
        exit 2
    fi
    seen_platforms+="$platform "
    for target in $platform_targets; do
        if ! rustup target list --installed | grep -qx "$target"; then
            echo "missing Rust target $target: rustup target add $target" >&2
            exit 1
        fi
    done
done

# Deployment floor matching Apple Swift 6 targets (Wave 3 Package.swift).
export MACOSX_DEPLOYMENT_TARGET=15.0 IPHONEOS_DEPLOYMENT_TARGET=18.0

cd "$root"
host="$(rustc -vV | sed -n 's/^host: //p')"
work="$root/target/apple-ffi/$profile"
rm -rf "$work"
mkdir -p "$work/headers"

# Build the library for every requested slice, plus the host dylib for UniFFI library mode.
for platform in "${wanted[@]}"; do
    platform_targets="$(targets_for "$platform")"
    for target in $platform_targets; do
        echo "==> anvil-ffi for $target ($profile)"
        cargo build -p anvil-ffi --lib --target "$target" ${cargo_profile[@]+"${cargo_profile[@]}"}
    done
done
cargo build -p anvil-ffi --lib ${cargo_profile[@]+"${cargo_profile[@]}"}

echo "==> Swift 6 bindings"
cargo run -q -p anvil-ffi --features bindgen --bin uniffi-bindgen -- generate \
    --library "$root/target/$profile/libanvil_ffi.dylib" --language swift --out-dir "$work/gen"
cp "$work/gen/anvil_ffiFFI.h" "$work/headers/"
cp "$work/gen/anvil_ffiFFI.modulemap" "$work/headers/module.modulemap"

# One static archive per platform: macOS arm64 + x86_64 lipo'd together.
libraries=()
for platform in "${wanted[@]}"; do
    platform_targets="$(targets_for "$platform")"
    read -r -a targets <<<"$platform_targets"
    out="$work/$platform/libanvil_ffi.a"
    mkdir -p "$work/$platform"
    inputs=()
    for target in "${targets[@]}"; do inputs+=("$root/target/$target/$profile/libanvil_ffi.a"); done
    if ((${#inputs[@]} > 1)); then lipo -create "${inputs[@]}" -output "$out"; else cp "${inputs[0]}" "$out"; fi
    libraries+=(-library "$out" -headers "$work/headers")
done

echo "==> AnvilFFIRust.xcframework"
rm -rf "$pkg/AnvilFFIRust.xcframework"
xcodebuild -create-xcframework "${libraries[@]}" -output "$pkg/AnvilFFIRust.xcframework" >/dev/null
mkdir -p "$pkg/Sources/AnvilFFI"
cp "$work/gen/anvil_ffi.swift" "$pkg/Sources/AnvilFFI/anvil_ffi.swift"
echo "==> $pkg ready (host $host)"
