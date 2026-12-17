#!/usr/bin/env bash
# X11, software Vulkan, xdotool and ImageMagick, as in provider_clicks.sh.
# Compare two builds of the same version. Never use the desktop's real accounts.
set -euo pipefail

reference=$(realpath "${1:?Pass the path to the original GPUI binary}")
# The saved pre-migration binary was built at 53d0ca4. For another baseline
# pass its displayed short SHA as argument two. Keep all version pixels visible.
reference_revision=${2:-53d0ca4}
if [[ ! $reference_revision =~ ^[0-9a-f]{4,40}$ ]]; then
    echo "Expected the reference binary's short Git revision" >&2
    exit 1
fi
unset INTERQUOTA_PARITY_REVISION
test -x "$reference"
cargo build --locked -p interquota-ui
candidate=$(realpath "${CARGO_TARGET_DIR:-target}/debug/interquota-ui")
if [[ "$reference" -ef "$candidate" ]]; then
    echo "Expected two different binaries" >&2
    exit 1
fi
results=$(mktemp -d "${CARGO_TARGET_DIR:-target}/parity.XXXXXXXX")
echo "Synthetic screenshots in $results"

capture() {
    xvfb-run -a -s '-screen 0 1700x1050x24' bash -euo pipefail -s -- "$1" "$results/$2" <<'TEST'
unset WAYLAND_DISPLAY
export HOME=$(mktemp -d)
export XDG_DATA_HOME="$HOME/data" XDG_CONFIG_HOME="$HOME/config" XDG_RUNTIME_DIR="$HOME"
export DBUS_SESSION_BUS_ADDRESS="unix:path=$HOME/bus" CODEX_HOME="$HOME/.codex" GROK_HOME="$HOME/.grok"
export LIBGL_ALWAYS_SOFTWARE=1 VK_LOADER_DRIVERS_SELECT='*lvp*' GPUI_X11_SCALE_FACTOR=1
out=$2
mkdir -p "$out" "$XDG_CONFIG_HOME/InterQuota" "$CODEX_HOME" "$GROK_HOME"
echo '{"x":0,"y":0,"width":1600,"height":975,"mode":"windowed"}' > "$XDG_CONFIG_HOME/InterQuota/window-state.json"
echo light > "$XDG_CONFIG_HOME/InterQuota/theme"
echo '{"OPENAI_API_KEY":"fixture"}' > "$CODEX_HOME/auth.json"
cat > "$GROK_HOME/auth.json" <<'JSON'
{
    "alex": {"key":"fixture-a","email":"alex@example.invalid","expires_at":1},
    "blair": {"key":"fixture-b","email":"blair@example.invalid","expires_at":1},
    "casey": {"key":"fixture-c","email":"casey@example.invalid","expires_at":1}
}
JSON
"$1" > "$out/app.log" 2>&1 &
app=$!
trap 'kill "$app" 2>/dev/null || true; wait "$app" || true; rm -rf "$HOME"' EXIT
win=$(timeout 15 xdotool search --sync --onlyvisible --name '^InterQuota$' | head -1)
xdotool windowfocus "$win"
sleep 3
click() {
    xdotool mousemove --window "$win" "$1" "$2" click 1 mousemove 160 185
    sleep .5
}
snap() {
    sleep .5
    import -window "$win" "$out/$1.png"
}
snap empty
click 1320 399
click 1320 627
sleep 5
snap populated
click 420 399
snap accounts
xdotool key Escape
sleep .5
click 51 960
snap support
xdotool key Escape
sleep .5
click 890 960
snap about
xdotool key Escape
sleep .5
click 1570 43
snap dark
for width in 1000 900 899 720 719 580 579 575 574 520 519 492 491; do
    xdotool windowsize --sync "$win" "$width" 975
    snap "w$width"
done
# A missed import or click must not silently pass on both builds.
for state in empty accounts support about dark; do
    for image in populated "$state"; do
        convert "$out/$image.png" -crop 1600x880+0+60 +repage -depth 8 "rgb:$HOME/$image.rgb"
    done
    if cmp -s "$HOME/populated.rgb" "$HOME/$state.rgb"; then
        echo "Missing visual transition for $state" >&2
        exit 1
    fi
done
TEST
}
capture "$reference" before
INTERQUOTA_PARITY_REVISION="$reference_revision" capture "$candidate" after

for file in "$results"/before/*.png; do
    name=${file##*/}
    width=$(identify -format %w "$file")
    # Ignore the running clock and live CPU/RSS text. Preserve the theme icon.
    mask="rectangle $((width-180)),29 $((width-48)),56"
    if ((width >= 520)); then
        mask+=" rectangle $((width-200)),944 $((width-1)),974"
    fi
    for side in before after; do
        convert "$results/$side/$name" -fill black -draw "$mask" -depth 8 "rgb:$results/$side.rgb"
    done
    cmp "$results/before.rgb" "$results/after.rgb" || { echo "Mismatch in $name" >&2; exit 1; }
done
rm "$results/before.rgb" "$results/after.rgb"
echo "Dashboard and dialog pixel comparisons passed"
