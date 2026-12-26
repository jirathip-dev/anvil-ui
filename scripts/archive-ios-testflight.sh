#!/usr/bin/env bash
# Builds the release iOS XCFramework via scripts/build-apple-ffi.sh (unless --skip-ffi),
# archives Anvil.app for generic iOS devices, and exports/uploads to TestFlight.
#
# Supports two signing modes:
#   1. App Store Connect API key cloud signing via ASC_KEY_ID, ASC_ISSUER_ID, ASC_KEY_P8
#      (used by .github/workflows/testflight.yml; automatically resolves team ID and next
#      TestFlight build number, and exports with destination=export unless --upload or
#      TESTFLIGHT_UPLOAD=true is set).
#   2. Local Xcode signing via --team / DEVELOPMENT_TEAM, or unsigned archive if neither
#      ASC credentials nor --team are provided.
#
# Usage:
#   scripts/archive-ios-testflight.sh [--upload] [--skip-ffi] [--platforms LIST] [--team TEAM_ID] [--bundle-id ID] [--archive PATH]
#
# Examples:
#   scripts/archive-ios-testflight.sh
#   scripts/archive-ios-testflight.sh --team ABCDE12345 --bundle-id com.jirathip.anvil --upload
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
project="$root/apple/AnvilApp/Anvil.xcodeproj"
export_plist="$root/apple/AnvilApp/ExportOptions-TestFlight.plist"
archive_path="$root/target/apple-archive/Anvil.xcarchive"
export_dir="$root/target/apple-archive/export"
team="${DEVELOPMENT_TEAM:-}"
bundle_id="${PRODUCT_BUNDLE_IDENTIFIER:-com.jirathip.anvil}"
platforms="macos,ios,ios-sim"
skip_ffi=0
do_upload=0

case "${TESTFLIGHT_UPLOAD:-false}" in
    true | 1) do_upload=1 ;;
    false | 0 | "") ;;
    *) echo "archive-ios-testflight.sh: TESTFLIGHT_UPLOAD must be true or false (got: ${TESTFLIGHT_UPLOAD})" >&2; exit 2 ;;
esac

while (($#)); do
    case "$1" in
        --upload) do_upload=1 ;;
        --skip-ffi) skip_ffi=1 ;;
        --platforms) platforms="${2:?--platforms needs a list}"; shift ;;
        --team) team="${2:?--team needs an Apple Developer Team ID}"; shift ;;
        --bundle-id) bundle_id="${2:?--bundle-id needs a bundle identifier}"; shift ;;
        --archive) archive_path="${2:?--archive needs a path}"; shift ;;
        -h | --help) sed -n '2,18p' "$0"; exit 0 ;;
        *) echo "unknown option: $1" >&2; exit 2 ;;
    esac
    shift
done

tmp="$(mktemp -d)"
kc=""
default_kc=""
prev_kcs=()
archiving=0
certs_before="$tmp/certificates-before.json"
log_file="$tmp/xcodebuild.log"
touch "$log_file"

explain_failure() {
    # At the limit Xcode also reports missing certificates and profiles, which is only a result of it.
    if grep -qi 'error: .*maximum number of certificates' "$log_file"; then
        echo "error: The Apple account has no room for another certificate. Revoke old development certificates marked \"Created via API\" at https://developer.apple.com/account/resources/certificates/list, then rerun." >&2
    elif grep -qiE 'cloud signing permission|no signing certificate|not have permission' "$log_file"; then
        echo "error: The App Store Connect API key cannot cloud-sign. Give the key the Admin role in App Store Connect -> Users and Access -> Integrations -> Team Keys." >&2
    fi
}

asc_api() {
    curl -gsS --fail-with-body \
        -H "Authorization: Bearer $asc_token" \
        -H 'Content-Type: application/json' \
        "https://api.appstoreconnect.apple.com/v1/$1" "${@:2}"
}

# Fails on a second page, because an incomplete list could make an older certificate look new.
list_certificates() {
    asc_api "certificates?limit=200&fields[certificates]=serialNumber,certificateType" --retry 3 --max-time 60 -o "$tmp/certificates.json" &&
        jq -e 'if .links.next then error("more than one page of certificates") else
            [.data[] | {id, type: .attributes.certificateType, serial: (.attributes.serialNumber // "" | ascii_upcase | sub("^0+"; ""))}] end' "$tmp/certificates.json"
}

# Xcode makes a development certificate for each archive, and its private key is lost with the temporary keychain.
revoke_own_certificates() {
    local line pem="" serial serials="" ids id
    ((archiving)) && [[ -n "$kc" && -f "$kc" ]] || return 0
    if [[ ! -s "$certs_before" ]]; then
        echo "warning: The certificates in the Apple account could not be read before the archive, so this run revokes none. Look for a new development certificate marked \"Created via API\" at developer.apple.com." >&2
        return 0
    fi
    # Read from a file, because a pipe into the loop would hide a failed lookup.
    security find-certificate -a -c "Apple Development" -p "$kc" > "$tmp/own-certificates.pem" || return 1
    while IFS= read -r line; do
        pem+="$line"$'\n'
        if [[ "$line" == "-----END CERTIFICATE-----" ]]; then
            serial="$(openssl x509 -noout -serial <<< "$pem")" || return 1
            serials+="${serial#serial=} "
            pem=""
        fi
    done < "$tmp/own-certificates.pem"
    if [[ -z "$serials" ]]; then
        echo "==> No Apple Development certificate in this run's keychain, nothing to revoke"
        return 0
    fi
    # The first token can expire during the build.
    asc_token="$(swift "$root/scripts/asc-token.swift")" || return 1
    list_certificates > "$tmp/certificates-after.json" || return 1
    ids="$(jq -r --arg serials "$serials" --slurpfile before "$certs_before" '
        ($serials | ascii_upcase | split(" ") | map(sub("^0+"; "")) | map(select(. != ""))) as $own
        | .[]
        | select(.type | IN("DEVELOPMENT", "IOS_DEVELOPMENT", "MAC_APP_DEVELOPMENT"))
        | select(.serial | IN($own[]))
        | select(.id as $id | .serial as $serial | $before[0] | any(.id == $id or .serial == $serial) | not)
        | .id' "$tmp/certificates-after.json")" || return 1
    if [[ -z "$ids" ]]; then
        echo "==> The Apple account lists no new development certificate from this run, nothing to revoke"
    fi
    for id in $ids; do
        if asc_api "certificates/$id" -X DELETE --retry 3 --max-time 60 >&2; then
            echo "==> Revoked development certificate $id, made by this run"
        else
            echo "warning: Could not revoke development certificate $id, made by this run. Revoke it at developer.apple.com." >&2
        fi
    done
}

cleanup() {
    local status=$?
    if ((status != 0)); then
        explain_failure || true
    fi
    revoke_own_certificates ||
        echo "warning: Could not look up the development certificate this run made, so it was not revoked. Revoke it at developer.apple.com." >&2
    if [[ -n "$kc" && -f "$kc" ]]; then
        security delete-keychain "$kc" 2>/dev/null || true
    fi
    if [[ -n "$default_kc" ]]; then
        security default-keychain -d user -s "$default_kc" 2>/dev/null || true
    fi
    if ((${#prev_kcs[@]} > 0)); then
        security list-keychains -d user -s "${prev_kcs[@]}" 2>/dev/null || true
    fi
    rm -rf "${tmp:?}"
    exit "$status"
}
trap cleanup EXIT

if ((!skip_ffi)); then
    echo "==> Building release AnvilFFI XCFramework ($platforms)"
    "$root/scripts/build-apple-ffi.sh" --release --platforms "$platforms"
fi

use_asc=0
if [[ -n "${ASC_KEY_ID:-}" && -n "${ASC_ISSUER_ID:-}" && -n "${ASC_KEY_P8:-}" ]]; then
    use_asc=1
fi

asc_auth_args=()
build_number=""
asc_app_id=""

if ((use_asc)); then
    if [[ -n "${GITHUB_ACTIONS:-}" ]]; then
        default_kc="$(security default-keychain -d user | tr -d '" ')"
        while IFS= read -r line; do
            line="$(printf '%s' "$line" | tr -d '" ')"
            [[ -n "$line" ]] && prev_kcs+=("$line")
        done < <(security list-keychains -d user)
        kc="$tmp/build.keychain-db"
        kcpw="$(openssl rand -hex 16)"
        security create-keychain -p "$kcpw" "$kc"
        security set-keychain-settings -lut 3600 "$kc"
        security unlock-keychain -p "$kcpw" "$kc"
        security list-keychains -d user -s "$kc" "${prev_kcs[@]}"
        security default-keychain -d user -s "$kc"
    fi

    export ASC_KEY_PATH="$tmp/AuthKey.p8"
    if [[ "$ASC_KEY_P8" == *"-----BEGIN"* ]]; then
        (umask 077 && printf '%s\n' "$ASC_KEY_P8" > "$ASC_KEY_PATH")
    else
        (umask 077 && printf '%s' "$ASC_KEY_P8" | base64 --decode > "$ASC_KEY_PATH")
    fi

    asc_token="$(swift "$root/scripts/asc-token.swift")"

    if [[ -z "$team" ]]; then
        team="$(asc_api "bundleIds?filter[identifier]=$bundle_id&fields[bundleIds]=identifier,seedId" \
            | jq -r --arg b "$bundle_id" '.data | map(select(.attributes.identifier == $b))[0].attributes.seedId // empty')"
        if [[ -z "$team" ]]; then
            body="$(jq -n --arg b "$bundle_id" '{data: {type: "bundleIds", attributes: {identifier: $b, name: "Anvil", platform: "IOS"}}}')"
            team="$(asc_api bundleIds -X POST -d "$body" | jq -r '.data.attributes.seedId // empty')"
            echo "==> Registered bundle identifier $bundle_id (team $team)"
        fi
    fi

    asc_app_id="$(asc_api "apps?filter[bundleId]=$bundle_id&fields[apps]=bundleId" \
        | jq -r --arg b "$bundle_id" '.data | map(select(.attributes.bundleId == $b))[0].id // empty')"
    if [[ -n "$asc_app_id" ]]; then
        latest="$(asc_api "builds?filter[app]=$asc_app_id&filter[preReleaseVersion.platform]=IOS&sort=-uploadedDate&limit=1&fields[builds]=version" \
            | jq -r '.data[0].attributes.version // "0"')"
        if [[ "$latest" =~ ^[0-9]+$ ]]; then
            build_number="$((latest + 1))"
        fi
    elif ((do_upload)); then
        echo "error: No App Store Connect app for $bundle_id. Create it once in App Store Connect (Apps -> + -> New App), then rerun this workflow." >&2
        exit 1
    fi

    asc_auth_args=(
        -authenticationKeyPath "$ASC_KEY_PATH"
        -authenticationKeyID "$ASC_KEY_ID"
        -authenticationKeyIssuerID "$ASC_ISSUER_ID"
    )
fi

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

if [[ -n "$build_number" ]]; then
    xcode_args+=("CURRENT_PROJECT_VERSION=$build_number")
fi

if [[ -n "$team" ]]; then
    xcode_args+=(
        "DEVELOPMENT_TEAM=$team"
        "CODE_SIGN_STYLE=Automatic"
        -allowProvisioningUpdates
        ${asc_auth_args[@]+"${asc_auth_args[@]}"}
    )
else
    xcode_args+=("CODE_SIGNING_ALLOWED=NO")
    echo "==> No --team / DEVELOPMENT_TEAM / ASC credentials specified; building unsigned archive"
fi

if [[ -n "$kc" ]]; then
    list_certificates > "$certs_before" || rm -f "$certs_before"
fi
archiving=1

echo "==> Archiving Anvil.app -> $archive_path"
xcodebuild "${xcode_args[@]}" archive 2>&1 | tee -a "$log_file"

if ((use_asc || do_upload)); then
    if [[ -z "$team" ]]; then
        echo "archive-ios-testflight.sh: --upload requires --team, DEVELOPMENT_TEAM, or ASC_KEY_* credentials" >&2
        exit 2
    fi
    rm -rf "$export_dir"
    mkdir -p "$export_dir"

    effective_plist="$export_plist"
    if ((use_asc)); then
        dest="export"
        if ((do_upload)); then
            dest="upload"
        fi
        effective_plist="$tmp/ExportOptions.plist"
        cat > "$effective_plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>destination</key>
	<string>${dest}</string>
	<key>manageAppVersionAndBuildNumber</key>
	<false/>
	<key>method</key>
	<string>app-store-connect</string>
	<key>signingStyle</key>
	<string>automatic</string>
	<key>stripSwiftSymbols</key>
	<true/>
	<key>teamID</key>
	<string>${team}</string>
	<key>uploadSymbols</key>
	<true/>
</dict>
</plist>
EOF
    fi

    if ((do_upload)); then
        echo "==> Exporting and uploading to App Store Connect / TestFlight"
    else
        echo "==> Exporting signed IPA (upload=false; not uploading to TestFlight)"
    fi
    xcodebuild -exportArchive \
        -archivePath "$archive_path" \
        -exportPath "$export_dir" \
        -exportOptionsPlist "$effective_plist" \
        -allowProvisioningUpdates \
        ${asc_auth_args[@]+"${asc_auth_args[@]}"} 2>&1 | tee -a "$log_file"

    if ((do_upload)) && [[ -n "$asc_app_id" ]]; then
        echo "==> Uploaded Anvil (${build_number:-auto}) to TestFlight: https://appstoreconnect.apple.com/apps/${asc_app_id}/testflight/ios"
    fi
fi

echo "==> Done: $archive_path"
