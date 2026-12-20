#!/usr/bin/env bash
# Builds the release iOS XCFramework via scripts/build-apple-ffi.sh, archives Anvil.app
# for generic iOS devices, and optionally exports/uploads to TestFlight using
# apple/AnvilApp/ExportOptions-TestFlight.plist.
#
# Usage:
#   scripts/archive-ios-testflight.sh [--upload] [--team TEAM_ID] [--bundle-id ID] [--archive PATH]
#
# Examples:
#   scripts/archive-ios-testflight.sh
#   scripts/archive-ios-testflight.sh --team ABCDE12345 --bundle-id dev.anvil.ui --upload
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
project="$root/apple/AnvilApp/Anvil.xcodeproj"
export_plist="$root/apple/AnvilApp/ExportOptions-TestFlight.plist"
archive_path="$root/target/apple-archive/Anvil.xcarchive"
export_dir="$root/target/apple-archive/export"
team="${DEVELOPMENT_TEAM:-}"
bundle_id="${PRODUCT_BUNDLE_IDENTIFIER:-dev.anvil.ui}"
do_upload=0

while (($#)); do
    case "$1" in
        --upload) do_upload=1 ;;
        --team) team="${2:?--team needs an Apple Developer Team ID}"; shift ;;
        --bundle-id) bundle_id="${2:?--bundle-id needs a bundle identifier}"; shift ;;
        --archive) archive_path="${2:?--archive needs a path}"; shift ;;
        -h | --help) sed -n '2,12p' "$0"; exit 0 ;;
        *) echo "unknown option: $1" >&2; exit 2 ;;
    esac
    shift
done

echo "==> Building release AnvilFFI XCFramework for iOS"
"$root/scripts/build-apple-ffi.sh" --release --platforms macos,ios,ios-sim

mkdir -p "$(dirname "$archive_path")"
rm -rf "$archive_path"

xcode_args=(
    -project "$project"
    -scheme Anvil
    -configuration Release
    -destination "generic/platform=iOS"
    -archivePath "$archive_path"
    "PRODUCT_BUNDLE_IDENTIFIER=$bundle_id"
)

if [[ -n "$team" ]]; then
    xcode_args+=("DEVELOPMENT_TEAM=$team" -allowProvisioningUpdates)
else
    xcode_args+=("CODE_SIGNING_ALLOWED=NO")
    echo "==> No --team / DEVELOPMENT_TEAM specified; building unsigned archive (pass --team to sign/upload)"
fi

echo "==> Archiving Anvil.app -> $archive_path"
xcodebuild "${xcode_args[@]}" archive

if ((do_upload)); then
    if [[ -z "$team" ]]; then
        echo "archive-ios-testflight.sh: --upload requires --team or DEVELOPMENT_TEAM" >&2
        exit 2
    fi
    rm -rf "$export_dir"
    mkdir -p "$export_dir"
    echo "==> Exporting and uploading to App Store Connect / TestFlight"
    xcodebuild -exportArchive \
        -archivePath "$archive_path" \
        -exportPath "$export_dir" \
        -exportOptionsPlist "$export_plist" \
        -allowProvisioningUpdates
fi

echo "==> Done: $archive_path"
