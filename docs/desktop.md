# Desktop

The InterQuota GPUI desktop app shares `interquota-core` with the
[`interquota`](cli.md) CLI and [`interquota-mcp`](mcp.md). This page covers
Home, Providers, the system tray, Logs, window behaviour, and Linux graphics.

HTML/SCSS templates compile to native GPUI. Dates in the desktop app start with
the local weekday.

Run `make ui` (or `make run`) to open the window. On Linux, see
[Window & graphics](#window--graphics) if the GPU path fails.

## Home

**Home**, the first page, shows the quota overview in a left sidebar and one
card per account, in up to three columns. The order reads left to right,
row by row, skipping empty slots. Each card lists every saved usage
window, including 5-hour, weekly and model-specific limits, with its
percentage, time left and reset date, plus provider notes and connection
errors. Each card has its own **Refresh** button, and the page header holds
the **Left**/**Used** switch and a **Refresh** button for all accounts. You can
also refresh all accounts with **View > Refresh Home Quotas** or **Ctrl+R**
(**Cmd+R** on macOS). Home reloads when you connect, import, refresh or remove
an account on **Providers**. While the app runs, every account refreshes in
the background every 5 minutes. Use the mouse back and forward buttons to move
between **Home**, **Providers** and **Logs** like in a browser.

Providers start in **A–Z** order. Drag a provider by its icon in **Providers**
to reorder providers, or drag an account card by its header on **Home** to move
that account independently. Drop in the gap between two cards, or over the
adjacent half of either card. The colored line marks the insertion point. On
Home you can also drop below the last card or into an empty column. Columns can
have different lengths; Home card order is saved, and column sizes are saved for each number of
columns. The Home overview starts in **A–Z** and shows the active sort in
its subtitle. Once providers are reordered, **Custom order** replaces **A–Z**
in the overview's sort choices. Use **View > Reset Custom Order to A–Z** to
restore alphabetical order without changing Home's column sizes.
Use **View > Reset Home Columns** to clear saved column sizes and restore the
default balanced layout at every window width without changing card order.

Home keeps its own **Left**/**Used** switch and overview order under
**File > Settings > Home quota display** and **Home overview order**;
remaining quota fills the bar from the right, usage from the left. Each account
shows its main quota, both the 5h and weekly limits when it has the pair, or
Premium for GitHub Copilot; the rest sit behind its arrow. Check
**Expand Home cards by default** under **File > Settings** to open those arrows
by default. Accounts without usable quota data are only shown in Providers.

## Providers & accounts

The Providers page uses [GPUI Kit](https://gpui-kit.com) components themed with
the Interchouette purple palette and provider icons, shown in a scrollable list
of rows. Choose Light, Dark, or System under **File > Settings > Theme**, or
switch between light and dark from the clock bar. Under **File > Settings**,
**Show Clock** toggles the clock and theme bar, **Show Header** toggles the
logo row, and **Show Footer** toggles the status strip. These choices are
saved, and the navigation tabs stay visible. The footer shows **System** RAM
used out of total RAM and total CPU, then **App** RSS (InterQuota's resident
memory) and CPU. On Linux it also shows the app's Mem: resident memory minus
shared memory, the same figure GNOME System Monitor shows. Both CPU percentages are
relative to all logical CPUs combined.

**+ Import local** reads usage from the provider's sign-in already on
this computer without changing credentials. For Claude, this is a Claude Code login or a Claude
Desktop sign-in; free Claude plans show "No usage limits on this plan". For Mistral, this is a
Vibe CLI or Vibe Desktop sign-in and shows monthly Vibe and API budgets when the plan reports
them. **Connect**'s sign-in flow is not implemented yet. Kimi and Mistral support Import local
only; GitHub Copilot supports Connect only and reads quota snapshots directly
from GitHub using the connected account.

## Tray

Minimizing the window moves it to the system tray; reopen it from the tray
icon. Right-click the icon to see each provider's lowest remaining quota and
the next known reset. Gauges show five at a time; use the arrows to see more.
They are ordered least remaining first; click the current order in the overview
to cycle through the three options, or choose one under
**File > Settings > Tray overview order**. Choose whether the tray shows
**Remaining quota** or **Used quota** under
**File > Settings > Tray quota display**, or with the **Left**/**Used** switch
in the tray footer. The account rows show the quota and known reset dates;
hover a reset date to see the days and hours left. Each account shows its main
quota, both the 5h and weekly limits when it has the pair, or Premium for
GitHub Copilot; the rest sit behind its arrow. Check
**Expand tray cards by default** under **File > Settings** to open those arrows
by default. The tray leaves out quotas with no reported value or a passed
reset. The panel uses the available screen height and scrolls only when needed.
**Close** in the tray footer dismisses the popup and sends the main window to
the tray; **Quit** exits InterQuota.

## Logs

Open **Logs** for desktop diagnostics from the current run,
including startup, provider operations, and dependency warnings and errors.
Info events record accounts being connected, imported, refreshed and removed, refresh results,
provider and card moves, and settings changes.
Click a row's **+** for selectable details or its copy icon to copy that event.
Combine the level chips (**Debug** includes trace) and search the message,
target, level, and fields; **Copy** copies every matching event. Scrolling back
clears **Follow** without stopping capture. InterQuota keeps the latest 3,000 events in memory; **Clear** empties
that history, and nothing is saved across restarts. Provider notifications
still appear as toasts.

## Window & graphics

The desktop window opens maximized on first launch and remembers its size,
position, and maximized/fullscreen state. Press F11 to enter or exit fullscreen.
On Wayland, window positioning is controlled by the compositor.

On Linux, InterQuota tries the GPU first. Wgpu backend errors and shader
translation failures (e.g. older GPUs that lack vertex storage buffers) during
initialization trigger a one-time restart requesting Mesa software rendering.
Other wgpu HAL and core errors trigger a retry only if opening the window also
fails, allowing GPUI to use another working adapter.

Use `make ui-software` (or `INTERQUOTA_UI_NATIVE_GPU=0 make ui`) to request
software rendering. Unset `WGPU_BACKEND` first; incompatible
`VK_LOADER_DRIVERS_SELECT` or `LIBGL_ALWAYS_SOFTWARE` values are reported.
Set `INTERQUOTA_UI_NATIVE_GPU=1` to leave graphics settings unchanged without
automatic retry. The retry is also disabled when `DRI_PRIME`, `GALLIUM_DRIVER`,
`LIBGL_ALWAYS_SOFTWARE`, `MESA_LOADER_DRIVER_OVERRIDE`, `MESA_VK_DEVICE_SELECT`,
`VK_ADD_DRIVER_FILES`, `VK_DRIVER_FILES`, `VK_ICD_FILENAMES`,
`VK_LOADER_DRIVERS_DISABLE`, `VK_LOADER_DRIVERS_SELECT`, `WGPU_ADAPTER_NAME`,
`WGPU_BACKEND`, or `ZED_DEVICE_ID` is set. The GL loader must honor the software
request; some proprietary drivers may still use hardware GL.
