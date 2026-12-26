#!/bin/sh
# Re-render every PNG icon from the two approved logos, assets/logo/anvil-light.svg and anvil-dark.svg
# (dev-only, not part of the gate). The SVGs are used as they are and are already full-bleed: iOS, macOS and
# Android apply their own corner mask. dist/@/icon-light.svg and icon-dark.svg are plain copies of them.
#
#   scripts/icons.sh            # needs a headless Chrome; set CHROME=/path/to/chrome to choose one
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
out=$root/dist/@
catalog=$root/apple/AnvilApp/Resources/Assets.xcassets
if [ -z "${CHROME:-}" ]; then
    for c in "$HOME"/Library/Caches/ms-playwright/chromium_headless_shell-*/chrome-headless-shell-*/chrome-headless-shell \
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
        "$(command -v chromium 2>/dev/null || true)" "$(command -v google-chrome 2>/dev/null || true)"; do
        [ -n "$c" ] && [ -x "$c" ] && CHROME=$c && break
    done
fi
[ -n "${CHROME:-}" ] || { echo "icons.sh: no headless Chrome found; set CHROME" >&2; exit 2; }
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cp "$root/assets/logo/anvil-light.svg" "$tmp/light.svg"
cp "$root/assets/logo/anvil-dark.svg" "$tmp/dark.svg"

# shot <html file> <width> <height> <output png>
shot() {
    perl -e 'alarm 50; exec @ARGV' "$CHROME" --headless --hide-scrollbars --force-device-scale-factor=1 \
        --allow-file-access-from-files --window-size="$2,$3" --virtual-time-budget=2000 \
        --screenshot="$tmp/shot.png" "file://$1" >/dev/null 2>&1
    mv "$tmp/shot.png" "$4"
    echo "wrote ${4#"$root"/}"
}

# icon <svg name> <size> <output png>
icon() {
    printf '<!doctype html><style>body{margin:0}img{display:block}</style><img src="%s.svg" width="%s" height="%s">' "$1" "$2" "$2" > "$tmp/icon.html"
    shot "$tmp/icon.html" "$2" "$2" "$3"
}

cp "$tmp/light.svg" "$out/icon-light.svg"
cp "$tmp/dark.svg" "$out/icon-dark.svg"
for n in 180 192 512; do icon light "$n" "$out/icon-$n.png"; done

# Maskable: the art at 75% over the same full-bleed background, so the horn, the base and the branch mark
# stay inside Android's 80% safe circle.
tile='<rect width="100" height="100" fill="url(#g)"\/>'
sed -e "s/$tile/&<g transform=\"translate(50 50) scale(.75) translate(-50 -53)\">/" -e 's/<\/svg>/<\/g><\/svg>/' \
    "$tmp/light.svg" > "$tmp/maskable.svg"
grep -q 'scale(.75)' "$tmp/maskable.svg" || { echo "icons.sh: the logo's background tile changed; fix the maskable render" >&2; exit 1; }
icon maskable 512 "$out/icon-maskable-512.png"

icon light 1024 "$catalog/AppIcon.appiconset/light.png"
icon dark 1024 "$catalog/AppIcon.appiconset/dark.png"
cp "$catalog/AppIcon.appiconset/light.png" "$catalog/AppIconLight.appiconset/light.png"
cp "$catalog/AppIcon.appiconset/dark.png" "$catalog/AppIconDark.appiconset/dark.png"

# Review sheet: both icons at their real pixel sizes, on a light and a dark background.
{
    printf '<!doctype html><style>body{margin:0;display:grid;grid-template-columns:1456px 1456px}div{display:flex;align-items:flex-end;gap:24px;padding:24px;height:1024px}img{border-radius:22.5%%}</style>'
    for art in light dark; do
        for page in '#ffffff' '#161616'; do
            printf '<div style="background:%s">' "$page"
            for n in 1024 180 60 32 16; do printf '<img src="%s.svg" width="%s" height="%s">' "$art" "$n" "$n"; done
            printf '</div>'
        done
    done
} > "$tmp/sheet.html"
shot "$tmp/sheet.html" 2912 2144 "$root/docs/design/app-icon.png"
