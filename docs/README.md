# InterQuota

<p align="center">
  <a href="https://github.com/Interchouette-ITC/InterQuota/actions/workflows/ci-rust.yml"><img src="https://github.com/Interchouette-ITC/InterQuota/actions/workflows/ci-rust.yml/badge.svg?branch=dev" alt="Rust CI" /></a>
  <a href="https://codecov.io/gh/Interchouette-ITC/InterQuota"><img src="https://codecov.io/gh/Interchouette-ITC/InterQuota/branch/dev/graph/badge.svg" alt="codecov" /></a>
</p>

InterQuota is a native Rust application for reading coding-agent quotas. The
workspace is being rebuilt around a shared core, with CLI, MCP, and GPUI
interfaces. The local readers from Quota are the first working foundation;
connected account flows follow in later phases.

## Workspace

- `interquota-core`: local provider readers and shared services.
- `interquota-cli`: command-line client (shell created; commands pending).
- `interquota-mcp`: MCP server (shell created; transport pending).
- `interquota-ui`: GPUI Providers page; account connections pending.

The desktop compiles [Rangular templates to GPUI](RANGULAR-BETA.md). The beta
report covers component boundaries, visual checks and compiler feedback.

The Providers page uses [GPUI Kit](https://gpui-kit.com) components themed with
the Interchouette purple palette and provider icons, shown in a scrollable list
of rows. Choose Light, Dark, or System under **File > Settings > Theme**, or
switch between light and dark with the header icon. Minimizing the window moves
it to the system tray; reopen it from the tray icon. **+ Import local** reads usage from the provider's sign-in already on
this computer without changing credentials. **Connect**'s sign-in flow is not implemented yet. Kimi supports Import local
only; GitHub Copilot supports Connect only.

Run `make ui` (or `make run`) to open the desktop window. `make cli` and
`make mcp` run the current command-line and MCP placeholders; pass arguments
with `ARGS="..."`. Use `make build` or `make release` to build the workspace,
and `make package` to build a release archive for the local target in `dist/`
(override with `TARGET=...`). Packaging requires Python 3.11 or newer.

The desktop window opens maximized on first launch and remembers its size,
position, and maximized/fullscreen state. Press F11 to enter or exit fullscreen.
On Wayland, window positioning is controlled by the compositor.

On Linux, InterQuota tries the GPU first. Wgpu backend errors during
initialization trigger a one-time restart requesting Mesa software rendering.
Wgpu HAL and core errors trigger a retry only if opening the window also fails,
allowing GPUI to use another working adapter.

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

Run `make help` for all targets, or `make check`, `make lint`, and `make test`
to validate the current code.

The manually dispatched pre-release workflow builds demo binaries for five
targets and updates the rolling `interquota-pre-release` release. The release
workflow checks the release gate and version tag, runs CI, and prepares a draft.
Archives are unsigned and do not yet include desktop installers.

## Documentation

- [Changelog](CHANGELOG.md)
- [Contributing](CONTRIBUTING.md)
- [Code of conduct](CODE_OF_CONDUCT.md)
- [Security policy](SECURITY.md)
- [Third-party notices](THIRD_PARTY_NOTICES.md)

Licensed under Apache-2.0.
