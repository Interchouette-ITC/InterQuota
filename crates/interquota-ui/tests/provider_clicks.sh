#!/usr/bin/env bash
# Linux desktop regression check. Run from the workspace root with Xvfb,
# xdotool, ImageMagick, xauth and a software Vulkan driver installed.
set -euo pipefail
cargo build --locked -p interquota-ui
export binary="${CARGO_TARGET_DIR:-target}/debug/interquota-ui"
xvfb-run -a -s '-screen 0 1600x1000x24' bash -euo pipefail <<'TEST'
unset WAYLAND_DISPLAY
sandbox=$(mktemp -d)
export HOME="$sandbox"
export XDG_DATA_HOME="$HOME/data" XDG_CONFIG_HOME="$HOME/config" XDG_RUNTIME_DIR="$HOME"
export DBUS_SESSION_BUS_ADDRESS="unix:path=$HOME/bus" CODEX_HOME="$HOME/.codex"
export GROK_HOME="$HOME/.grok"
export LIBGL_ALWAYS_SOFTWARE=1 VK_LOADER_DRIVERS_SELECT='*lvp*'
export PATH="$HOME:$PATH"
mkdir -p "$XDG_CONFIG_HOME/InterQuota" "$CODEX_HOME"
echo '{"x":0,"y":0,"width":1600,"height":975,"mode":"windowed"}' > "$XDG_CONFIG_HOME/InterQuota/window-state.json"
printf '#!/bin/sh\necho opened >> "$HOME/opened"\n' > "$HOME/xdg-open"
chmod +x "$HOME/xdg-open"
"$binary" > "$HOME/log" 2>&1 &
app=$!
trap 'kill "$app" 2>/dev/null || true; wait "$app" || true; cat "$HOME/log"; rm -rf "$sandbox"' EXIT
window=$(timeout 15 xdotool search --sync --onlyvisible --name '^InterQuota$' | head -1)
xdotool windowfocus "$window"
sleep 3
click() {
    xdotool mousemove --window "$window" "$1" "$2" click 1 mousemove 160 185
    sleep .5
    kill -0 "$app"
}

# The app opens on Home; switch to the Providers tab.
click 130 97

# Auto-submit used to re-enter the page update. Cancel and restart it.
for attempt in 1 2; do
    click 1470 248
    test "$(wc -l < "$HOME/opened")" = "$attempt"
    xdotool key Escape
    sleep .4
done

# A Cursor sign-in without an account ID must show a warning above the
# footer on the right. The opposite corner must stay unchanged.
mkdir -p "$XDG_CONFIG_HOME/cursor"
echo '{"accessToken":"fixture.e30.fixture"}' > "$XDG_CONFIG_HOME/cursor/auth.json"
corners() {
    for x in 20 1200; do
        import -window "$window" -crop "370x90+${x}+835" -depth 8 "rgb:$HOME/$1-$x.rgb"
    done
}
corners before
click 1320 476
corners after
cmp "$HOME/before-20.rgb" "$HOME/after-20.rgb"
if cmp -s "$HOME/before-1200.rgb" "$HOME/after-1200.rgb"; then
    echo "Missing bottom-right Cursor notification" >&2
    exit 1
fi

# A synthetic API key exercises local discovery without an HTTP request.
echo '{"OPENAI_API_KEY":"fixture"}' > "$CODEX_HOME/auth.json"
click 1320 399
click 420 399
rm "$CODEX_HOME/auth.json"
mkfifo "$CODEX_HOME/auth.json"

# Hold the account read open and compare the modal and provider rows.
# The bottom notification area and the clock are outside this region.
capture() {
    import -window "$window" -crop 1540x435+20+212 +repage "$HOME/$1.png"
    convert "$HOME/$1.png" -fill black -draw 'rectangle 796,224 956,300' -depth 8 "rgb:$HOME/$1.rgb"
}
capture idle
click 892 474
capture refreshing
cmp "$HOME/idle.rgb" "$HOME/refreshing.rgb"
# Release the reader. A timeout means Refresh never reached the local file.
timeout 5 bash -c 'echo invalid > "$CODEX_HOME/auth.json"'
sleep .5
capture done
kill -0 "$app"
# A new failure must be visible and the dialog header must stay put.
for phase in idle done; do
    convert "$HOME/$phase.png" -crop 600x32+460+193 +repage -depth 8 "rgb:$HOME/$phase-title.rgb"
done
cmp "$HOME/idle-title.rgb" "$HOME/done-title.rgb"
if cmp -s "$HOME/idle.rgb" "$HOME/done.rgb"; then
    echo "Missing refresh result" >&2
    exit 1
fi
# Import seven expired test accounts through the production Grok reader.
# Expired entries exercise discovery without making any network requests.
xdotool key Escape
sleep .5
mkdir -p "$GROK_HOME"
{
    printf '{'
    for name in alex blair.sullivan.engineering casey drew ellis frankie gio; do
        if [[ "$name" != alex ]]; then printf ','; fi
        printf '"%s":{"key":"fixture-%s","email":"%s@example.invalid","expires_at":1}' "$name" "$name" "$name"
    done
    printf '}'
} > "$GROK_HOME/auth.json"
# The two button columns must stay unchanged as the account list grows.
# Include the gap between the last profile and Import local.
action_side() {
    import -window "$window" -crop 355x68+1245+593 +repage -depth 8 "rgb:$HOME/$1-actions.rgb"
}
action_side before
click 1320 627
action_side after
cmp "$HOME/before-actions.rgb" "$HOME/after-actions.rgb"

# Locate the +N control from the rendered strip. Its position depends on
# the account names and font metrics, even at the same window size.
list_capture() {
    import -window "$window" -crop 600x300+500+315 +repage -depth 8 "rgb:$HOME/$1.rgb"
}
list_capture closed
import -window "$window" -crop 890x52+360+601 +repage "$HOME/strip.png"
read -r strip_width strip_x < <(convert "$HOME/strip.png" -trim -format '%w %X\n' info:)
click "$((360 + strip_x + strip_width - 20))" 627
list_capture opened
xdotool mousemove --window "$window" 675 510 click --repeat 6 5 mousemove 160 185
sleep .5
list_capture scrolled
if cmp -s "$HOME/closed.rgb" "$HOME/opened.rgb" || cmp -s "$HOME/opened.rgb" "$HOME/scrolled.rgb"; then
    echo "Missing or unscrollable account list" >&2
    exit 1
fi
xdotool key Escape
sleep .5
list_capture dismissed
cmp "$HOME/closed.rgb" "$HOME/dismissed.rgb"
echo "Provider clicks passed"
TEST
