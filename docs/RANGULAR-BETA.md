# InterQuota as a Rangular GPUI beta test

**15 December 2026 update.** [Cargo.lock](../Cargo.lock) now pins Rangular
[9f599dd](https://github.com/Interchouette-ITC/rangular/commit/9f599dd7096e39ee70cf10e8ebd58e48f952a18c).
The parser issue below is fixed on that revision. The
[consumer tests](../crates/interquota-ui/tests/rangular_gpui.rs) cover dotted
bindings and recovery. When updating the dependency, review the generator
and runtime changes before updating the [approved revision](../make/quality/check_rangular.py)
alongside the lockfile.

## Original beta results from 14 December 2026

The InterQuota migration works on Linux X11. Across 37 screenshot pairs, all
compared static pixels matched the original GPUI build. A common attempt to
bind the width of a usage bar stalled the template compiler and consumed several
GiB. The shipped templates use a native GPUI width for the meter.

The original checks compared InterQuota `53d0ca4` with a migrated build using
[b41800c](https://github.com/Interchouette-ITC/rangular/tree/b41800c75370109ecdc82dd82ea551cfbf677a8e)
from Rangular's [dev branch](https://github.com/Interchouette-ITC/rangular/tree/dev).
All account and usage examples in the visual checks are **synthetic**.

## Parser recovery on b41800c

The width binding in `<div [style.width]="percent"></div>` stalled an isolated
call to `compile_named_gpui_with_styles`. After 15 seconds the process had about
3.6 GiB resident and was still running. I stopped it. This input is excluded
from the normal compiler probe.

In the [attribute parser](https://github.com/Interchouette-ITC/rangular/blob/b41800c75370109ecdc82dd82ea551cfbf677a8e/crates/rangular-parser/src/parser.rs#L630-L705),
the binding parser consumes `style` and expects a closing bracket. It stops at
the dot. The static attribute fallback can warn without consuming a character,
so the loop retries the same position. Support for dynamic width can come
later. Unsupported syntax must terminate with a useful diagnostic.

**Upstream regression check.** Require every iteration to advance or exit,
including malformed attribute recovery. Skip to the end of the invalid binding
and report the source span once. After fixing recovery, run this case in a
separate test process with a one-second deadline and a memory limit. Assert
that the parser returns a bounded diagnostic or a valid binding. Also check that
the following attribute is preserved and that `[class.dark]` still works.

## What moved

The [32 components](../crates/interquota-ui/src/components/) each have an HTML
template, SCSS and a Rust module. The build script compiles them in strict GPUI
mode. Generated views stay in Cargo's output directory. The desktop uses a
single native renderer. Rust owns the live entities and supplies read-only
display values to each view.

| Area | Rangular components | Remaining native work and reason |
| --- | --- | --- |
| Desktop | `app_shell`, `header`, `clock_bar`, `brand_bar`, `navigation`, `footer` | Menus, actions, focus, live theme changes, measured wordmark, gradient, individual border edges, flex spacers and tooltip links need window or GPUI APIs. |
| Providers | `providers_page`, `provider_row`, `provider_details`, `provider_actions` | Rust iterates typed providers, computes the available width and places identities. Native scroll state, SVG assets, ellipsis, action IDs, accessibility labels and loading states stay intact. |
| Profiles | `account_profile`, `account_summary`, `avatar` | GPUI measures the actual font and overflow count. The gradient circle, variable spacing, account separators and clickable profile group stay native. |
| Accounts | `accounts_dialog`, `account_row`, `account_info`, `account_actions` | The GPUI Kit dialog owns its lifetime and scrolling. Rust keeps account-specific refresh, removal, reconnection and disabled states. The footer reuses `provider_actions`. |
| Sign-in | `connect_dialog`, `device_code`, `connect_actions` | Masked input, paste, focus, monospace code, clipboard, browser and cancellation need native controls. Entered credentials never pass through the template host. |
| About | `about_dialog`, `about_links`, `build_info`, `information_row`, `acknowledgments` | Inline links require character ranges, hover labels and window callbacks. The scaled owl and buttons remain native. |
| Support | `support_dialog`, `support_card` | The reasons use `@for`. Native hitboxes retain hover borders, URLs and tooltips. |
| Tray | `usage_popup`, `usage_card`, `usage_identity`, `usage_meter`, `popup_footer` | Rust filters and formats readings, sizes and colors meter fills, and owns scrolling, focus dismissal, Escape, Close and Quit. |

The GPUI backend compiles colors ahead of time. The shared SCSS palette has
a test against the Rust theme. Template slots are positional at the Rust call
site. Each native control is consumed once per render. Keep repeated typed
controls in their Rust loop and give each row its own slots.

## Prioritized Rangular feedback

Run the [compiler probe](../crates/interquota-ui/examples/rangular_probe.rs)
with `cargo run --locked -p interquota-ui --example rangular_probe`.
It prints diagnostics or emitted Rust for each small input. It exercises
click and template outlet lowering separately from application controls.

| Priority | Observed behavior at b41800c | Suggested change |
| --- | --- | --- |
| High | `flex: 1` and `flex: none` both produce `.flex()`. They lose growth, shrink and basis. | Emit `.flex_1()` and `.flex_none()` or diagnose unsupported values. |
| High | `gap: 0 12px` emits a uniform 12px gap. Wrapping the heading moved the list down 12px at 491 and 492px. A right margin on the heading restored parity. | Emit independent row and column gaps. Include a wrapped row in the demo tests. |
| High | Strict mode accepts `overflow-y: scroll`, `white-space: nowrap`, `text-overflow: ellipsis` and a simple `:hover` rule without emitting their behavior. A bound title also disappeared. | Support these properties or flag each dropped declaration, pseudo and binding in strict mode. Include the source location. |
| High | A plain text branch in `@if (show) { Hello } @else { Bye }` triggers RANG001. Wrapping the text in spans compiles. A conditional also inserts a div even when false. | Terminate text correctly at a block boundary. Attach conditional children directly so hidden branches cannot add gaps. |
| High | The GPUI list evaluator keeps string values only. Projected factories take no item argument. Generated loop IDs use indices and explicit HTML IDs can repeat. | Pass the typed item, index and track key into projected content. Use the key for GPUI identity and namespace IDs per component instance. |
| High | The generated click closure receives the window but the host gets only values. A GPUI Kit control with listeners is consumed once, while a slot requires a cloneable reusable factory. | Provide a window-aware action adapter, typed native child slots and a single-use projection path. This would remove the local slot adapter and many Rust wrappers. |
| Medium | `border-bottom` reports RANG322 and a linear gradient reports RANG324. A fixed inner height beside a native border shifted the tray divider by a device pixel at 1.5×. | Add edge borders, gradients, runtime theme colors and relative size bindings. The tray uses a 38px outer box and 100% inner height. |
| Medium | Password input correctly reports RANG411. A simple template input cannot replace the existing masked editor. | Allow a native input adapter with focus, selection, masking and clipboard semantics. Keep the diagnostic until masking is supported. |
| Medium | `rangular-build` writes and watches an unused CSS placeholder. Two unchanged builds took 1.41s and 1.44s. Cargo verbose output identified that file as dirty. | Skip the CSS path entirely for GPUI. InterQuota stabilizes only the placeholder timestamp. A no-op build then took 0.22s and touching SCSS rebuilt in 1.39s. |
| Medium | Eight named slots generated a nine-argument function and failed strict Clippy. Splitting build information into its own component fixed it. Reordering two slots of the same type still compiles. | Generate a named slot struct or builder. Support component tags and typed child inputs directly. |
| Low | Literal text is trimmed and wrapped in a div. Footer separator spaces needed interpolation. | Preserve explicit text spacing and avoid redundant text wrappers where safe. |

## Validation and repeatability

All comparisons used the same Linux software Vulkan renderer, isolated home
directories and Xvfb. The original executable was saved before changing the
dependencies. Pixel counts exclude the clock and live CPU/RAM text. Only
three sign-in captures needed a further exclusion, the 17×17 animated loading
icon behind each dialog. Their dialogs matched. Tray captures had no exclusions.

| Capture group | Pairs | Result |
| --- | ---: | --- |
| Empty, populated, dark, accounts, Support and About at 1600×975 | 6 | Matched |
| Dark dashboard widths 491, 492, 519, 520, 574, 575, 579, 580, 719, 720, 899, 900 and 1000 | 13 | Matched |
| Stacked and inline accounts, empty accounts, narrow and wide About and Support | 8 | Matched |
| Browser sign-in, empty and filled masked API key | 3 | Matched outside the background spinner |
| File menu, system theme, maximized and F11 fullscreen | 4 | Matched. Metacity confirmed fullscreen entry and exit. |
| Empty, populated and scrolled tray at 1.5× | 3 | Matched, including unknown and past-reset readings |

On one 1000×760 debug run per build, end-of-sample RSS was 262.8 MiB before
and 265.6 MiB after. Five idle seconds used 0.44 and 0.36 CPU seconds.
Median time for eight scripted resizes including an X11 pixel read was 95ms
and 99ms. These are local observations with software rendering and command
overhead. They do not establish frame latency or a performance regression.

For a new revision, save the previous executable outside Cargo's binary
output before rebuilding. Both binaries must have the same package version.
Pass the short Git SHA displayed in the saved binary's footer as argument two.
The example uses `53d0ca4`, the original baseline. The candidate debug build
displays that SHA for the comparison, including in About.
The [pixel test](../crates/interquota-ui/tests/rangular_parity.sh)
repeats the first 19 pairs and saves both sets of screenshots under the target
directory. It needs Xvfb, xauth, xdotool, ImageMagick and Mesa software Vulkan.
Tray checks also require the GNOME Flashback, Metacity and XEmbed tools listed
in their script.

```bash
bash crates/interquota-ui/tests/rangular_parity.sh /path/to/saved/interquota-ui 53d0ca4
bash crates/interquota-ui/tests/provider_clicks.sh
bash crates/interquota-ui/tests/tray_clicks.sh
TRAY_HOST=xembed bash crates/interquota-ui/tests/tray_clicks.sh
make ci
make machete
make deny
```

- Rust 1.100.1 with CI warning flags passed the workspace checks, strict Clippy,
  formatting and 126 tests. Dependency usage passed.
- Provider clicks passed, including repeated browser cancellation, delayed
  refresh, error placement, account overflow and scrolling. Both GNOME
  Flashback and XEmbed tray checks passed. A GNOME run hit a portal cleanup
  race after the assertions passed. The complete rerun exited successfully.
- `make deny` passed sources and bans. Both the original and migrated trees
  failed the same license checks for `enum-iterator`, `enum-iterator-derive`
  and `xxhash-rust` and maintenance advisories for `instant`, `paste` and
  `rustls-pemfile`. No license or advisory exemptions were added.
- Live provider authorization, device-code clipboard transfer, system appearance
  changes while running, Wayland, Windows and macOS were not verified.
