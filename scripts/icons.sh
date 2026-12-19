#!/bin/sh
# Re-render the PWA PNG icons in dist/@/ from assets/logo/anvil.svg (dev-only, not part of the gate).
# The PNGs are full-bleed: the tile's rounded corners are removed, because iOS, macOS and Android
# apply their own mask. The favicon (dist/@/icon.svg) is drawn by hand and is not touched here.
#
#   scripts/icons.sh            # needs a headless Chrome; set CHROME=/path/to/chrome to choose one
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
master=$root/assets/logo/anvil.svg
out=$root/dist/@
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
# Full bleed: square tile, no clip radius.
sed 's/rx="112"/rx="0"/' "$master" > "$tmp/square.svg"
for n in 180 192 512; do
    printf '<!doctype html><style>html,body{margin:0;background:#1e2939}img{display:block}</style><img src="square.svg" width="%s" height="%s">' "$n" "$n" > "$tmp/$n.html"
    perl -e 'alarm 50; exec @ARGV' "$CHROME" --headless --hide-scrollbars --force-device-scale-factor=1 \
        --allow-file-access-from-files --window-size="$n,$n" --virtual-time-budget=2000 \
        --screenshot="$tmp/$n.png" "file://$tmp/$n.html" >/dev/null 2>&1
    mv "$tmp/$n.png" "$out/icon-$n.png"
    echo "wrote dist/@/icon-$n.png"
done
# Maskable: the art at 80% on a full-bleed tile, so the corner embers stay inside the 80% safe circle.
printf '<!doctype html><style>html,body{margin:0;background:#1e2939}img{display:block;margin:51px}</style><img src="square.svg" width="410" height="410">' > "$tmp/m.html"
perl -e 'alarm 50; exec @ARGV' "$CHROME" --headless --hide-scrollbars --force-device-scale-factor=1 \
    --allow-file-access-from-files --window-size=512,512 --virtual-time-budget=2000 \
    --screenshot="$tmp/m.png" "file://$tmp/m.html" >/dev/null 2>&1
mv "$tmp/m.png" "$out/icon-maskable-512.png"
echo "wrote dist/@/icon-maskable-512.png"
