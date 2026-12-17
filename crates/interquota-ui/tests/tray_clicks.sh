#!/usr/bin/env bash
# Run from the workspace root with Xvfb, GNOME Flashback, GNOME Panel,
# Metacity, xdotool, wmctrl, dbus-run-session, busctl, xauth and software Vulkan.
# Use TRAY_HOST=xembed with stalonetray to check the legacy X11 fallback.
set -euo pipefail
cargo build --locked -p interquota-ui
export binary="${CARGO_TARGET_DIR:-target}/debug/interquota-ui"
sandbox=$(mktemp -d)
trap 'rm -rf "$sandbox"' EXIT
xvfb-run -a -s '-screen 0 1920x1200x24' env -u WAYLAND_DISPLAY HOME="$sandbox" \
    XDG_CONFIG_HOME="$sandbox/config" XDG_DATA_HOME="$sandbox/data" XDG_RUNTIME_DIR="$sandbox" \
    GSETTINGS_BACKEND=keyfile NO_AT_BRIDGE=1 dbus-run-session -- bash -euo pipefail <<'TEST'
export LIBGL_ALWAYS_SOFTWARE=1 VK_LOADER_DRIVERS_SELECT='*lvp*' GPUI_X11_SCALE_FACTOR=1.5
mkdir -p "$XDG_CONFIG_HOME/InterQuota"
echo '{"x":60,"y":50,"width":940,"height":700,"mode":"windowed"}' > "$XDG_CONFIG_HOME/InterQuota/window-state.json"
metacity --no-composite >"$HOME/wm.log" 2>&1 &
wm=$!
cleanup() {
    kill "$wm" ${tray:+"$tray"} ${flash:+"$flash"} ${app:+"$app"} 2>/dev/null || true
    if [[ -f "$HOME/app.log" ]]; then cat "$HOME/app.log"; fi
}
trap cleanup EXIT
timeout 10 bash -c 'until wmctrl -m > /dev/null 2>&1; do sleep .1; done'
if [[ ${TRAY_HOST:-flashback} == xembed ]]; then
    stalonetray --geometry 1x1-0-0 --icon-size 24 >"$HOME/tray.log" 2>&1 &
    tray=$!
    timeout 10 xdotool search --onlyvisible --sync --name '^stalonetray$' >/dev/null
    export DBUS_SESSION_BUS_ADDRESS="unix:path=$HOME/missing"
else
    # Put the two groups on opposite ends. Clicking the right end can only
    # hit the application icon if the StatusNotifier registration succeeded.
    mkdir -p "$XDG_CONFIG_HOME/gnome-panel/layouts"
    for setting in $(gsettings list-keys org.gnome.gnome-flashback); do
        if [[ $setting != status-notifier-watcher ]]; then
            gsettings set org.gnome.gnome-flashback "$setting" false
        fi
    done
    gsettings set org.gnome.gnome-flashback status-notifier-watcher true
    gsettings set org.gnome.gnome-panel.general default-layout test
    cat > "$XDG_CONFIG_HOME/gnome-panel/layouts/test.layout" <<'LAYOUT'
[Toplevel panel]
expand=true
orientation=bottom
size=28

[Object status-notifier]
module-id=org.gnome.gnome-panel.status-notifier
applet-id=status-notifier
toplevel-id=panel
pack-type=end
pack-index=0

[Object notification-area]
module-id=org.gnome.gnome-panel.notification-area
applet-id=notification-area
toplevel-id=panel
pack-type=start
pack-index=0

[Object window-list]
module-id=org.gnome.gnome-panel.wncklet
applet-id=window-list
toplevel-id=panel
pack-type=start
pack-index=1
LAYOUT
    gnome-flashback >"$HOME/flash.log" 2>&1 &
    flash=$!
    gnome-panel >"$HOME/tray.log" 2>&1 &
    tray=$!
    timeout 15 bash -c 'until busctl --user get-property org.kde.StatusNotifierWatcher /StatusNotifierWatcher org.kde.StatusNotifierWatcher IsStatusNotifierHostRegistered 2>/dev/null | grep -q true; do sleep .2; done'
fi
window() { timeout 15 xdotool search --sync --onlyvisible --name "^InterQuota$1$"; }
start_app() {
    "$binary" >>"$HOME/app.log" 2>&1 &
    app=$!
    dashboard=$(window '')
    if [[ ${TRAY_HOST:-flashback} == xembed ]]; then
        window ' Tray' >/dev/null
    else
        timeout 15 bash -c 'until busctl --user get-property org.kde.StatusNotifierWatcher /StatusNotifierWatcher org.kde.StatusNotifierWatcher RegisteredStatusNotifierItems | grep -q /StatusNotifierItem; do sleep .2; done'
        if xdotool search --onlyvisible --name '^InterQuota Tray$'; then
            echo 'Duplicate XEmbed tray icon' >&2
            exit 1
        fi
        sleep .5
    fi
}
expect_quit() {
    timeout 5 tail --pid="$app" -f /dev/null
    wait "$app"
    unset app
}
click_footer() {
    local popup height
    popup=$(window ' Usage')
    height=$(xdotool getwindowgeometry --shell "$popup" | awk -F= '/^HEIGHT=/{print $2}')
    xdotool mousemove --window "$popup" "$1" "$((height - 28))" click 1
}
start_app
popup_closed() {
    sleep .4
    kill -0 "$app"
    if xdotool search --onlyvisible --name '^InterQuota Usage$'; then
        echo 'Expected popup to be closed' >&2
        exit 1
    fi
}

# One press opens above the tray on the scaled display. A second closes it.
xdotool mousemove 1906 1186 click 3
popup=$(window ' Usage')
xdotool getwindowgeometry --shell "$popup" | grep -Fx 'WIDTH=540'
xdotool getwindowgeometry --shell "$popup" | awk -F= '/^Y=/{y=$2} /^HEIGHT=/{h=$2} END{exit !(y>0 && h>0 && y+h<=1176)}'
xdotool click 3
popup_closed

# Focus loss dismisses the original popup. A fast toggle must leave the new one alone.
xdotool click 3
window ' Usage' >/dev/null
xdotool mousemove --window "$dashboard" 200 200 click 1
popup_closed
xdotool mousemove 1906 1186 click --repeat 2 --delay 80 3
popup_closed
xdotool click --repeat 3 --delay 60 3
sleep .5
test "$(window ' Usage')" = "$(xdotool getwindowfocus)"
xdotool key Escape
popup_closed

state() { xprop -id "$dashboard" _NET_WM_STATE; }
expect_tray() {
    sleep .5
    kill -0 "$app"
    state | grep _NET_WM_STATE_HIDDEN
    state | grep _NET_WM_STATE_SKIP_TASKBAR
}
restore() {
    xdotool mousemove 1906 1186 click 1
    popup_closed
    test "$(xdotool getwindowfocus)" = "$dashboard"
    [[ "$(state)" != *SKIP_TASKBAR* ]]
}
file_item() {
    xdotool mousemove --window "$dashboard" 40 20 click 1
    sleep .3
    xdotool mousemove --window "$dashboard" 80 "$1" click 1
}

# GNOME Window List owns the taskbar menu. Its last action is Close.
if [[ ${TRAY_HOST:-flashback} == flashback ]]; then
    xdotool mousemove 90 1186 click 3
    sleep .4
    xdotool key End Return
    expect_tray
    restore
fi

# Ordinary minimize must keep its taskbar entry, including after a clock tick.
xdotool windowminimize "$dashboard"
sleep 1.3
state | grep _NET_WM_STATE_HIDDEN
[[ "$(state)" != *SKIP_TASKBAR* ]]
restore

# File > Send to system tray and the window manager close button hide the same window.
file_item 125
expect_tray
xdotool mousemove 1906 1186 click 3
window ' Usage' >/dev/null
expect_tray
# Close on the right dismisses only the popup.
click_footer 490
popup_closed
expect_tray
restore
wmctrl -ic "$dashboard"
expect_tray
restore

# Minimize must still work normally after restoring from the tray.
xdotool key ctrl+m
sleep 1.3
state | grep _NET_WM_STATE_HIDDEN
[[ "$(state)" != *SKIP_TASKBAR* ]]
restore
file_item 165
expect_quit

# Quit on the left exits the app even with the dashboard hidden.
start_app
wmctrl -ic "$dashboard"
expect_tray
xdotool mousemove 1906 1186 click 3
click_footer 44
expect_quit
echo 'Tray clicks, minimize, close to tray and Quit passed'
TEST
