//! Left click restores the dashboard. Right click toggles a transient summary.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod native;
mod popup;

use gpui::{
    App, AppContext, AsyncApp, Bounds, DisplayId, Pixels, WindowBounds, WindowHandle, WindowKind,
    WindowOptions, point, px, size,
};
use gpui_kit::component::Root;
use tokio::sync::mpsc::unbounded_channel;

use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(target_os = "windows")]
pub use native::set_visible;

static AVAILABLE: AtomicBool = AtomicBool::new(false);

/// True when a system tray backend is available.
pub fn available() -> bool {
    AVAILABLE.load(Ordering::Relaxed)
}

enum Request {
    Show,
    Toggle(Anchor),
}

struct Anchor {
    icon: Bounds<Pixels>,
    screen: Bounds<Pixels>,
    display: Option<DisplayId>,
}

impl Anchor {
    fn bounds(&self) -> Bounds<Pixels> {
        let margin = px(8.);
        // The panel hangs from the top and runs down to the screen edge.
        let top_gap = margin * 4.;
        let screen = self.screen;
        let left = screen.left() + margin;
        let right = screen.right() - margin;
        let top = screen.top() + top_gap;
        let bottom = screen.bottom();
        let width = px(360.).min(right - left);
        let icon = self.icon;

        // A side panel can use the full height without covering the icon.
        let side_gap = (icon.left() - screen.left()).min(screen.right() - icon.right());
        let vertical_gap = (icon.top() - screen.top()).min(screen.bottom() - icon.bottom());
        if side_gap + icon.size.height + margin < vertical_gap {
            let beside_right = (icon.right() + margin).max(left);
            let beside_left = (icon.left() - margin).min(right) - width;
            if beside_right + width <= right
                && (icon.center().x < screen.center().x || beside_left < left)
            {
                return Bounds::new(point(beside_right, top), size(width, bottom - top));
            }
            if beside_left >= left {
                return Bounds::new(point(beside_left, top), size(width, bottom - top));
            }
        }

        let x = (icon.center().x - width / 2.).clamp(left, right - width);
        let above = (icon.top() - px(1.)).min(bottom);
        let below = (icon.bottom() + top_gap).max(top);
        let (y, height) = if above - top > bottom - below {
            (top, above - top)
        } else {
            (below, bottom - below)
        };
        Bounds::new(point(x, y), size(width, height))
    }
}

/// Starts tray event listening.
#[allow(
    clippy::future_not_send,
    reason = "window updates run on GPUI's single-threaded foreground executor"
)]
pub async fn listen(dashboard: WindowHandle<Root>, cx: &AsyncApp) {
    let (requests, mut receiver) = unbounded_channel();
    #[cfg(target_os = "linux")]
    linux::start(dashboard, requests, cx);
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    let _tray = match native::start(requests) {
        Ok(tray) => {
            AVAILABLE.store(true, Ordering::Relaxed);
            tray
        }
        Err(error) => {
            tracing::warn!(%error, "System tray unavailable");
            return;
        }
    };
    let mut popup: Option<WindowHandle<Root>> = None;
    while let Some(request) = receiver.recv().await {
        // A dismissed popup leaves a stale handle. Only a live one consumes a toggle.
        let closed = popup.take().is_some_and(|handle| {
            cx.update(|app| {
                handle
                    .update(app, |_, window, _| window.remove_window())
                    .is_ok()
            })
        });
        match request {
            Request::Show => cx.update(|app| {
                app.activate(true);
                let _ = dashboard.update(app, |_, window, _| {
                    #[cfg(target_os = "windows")]
                    set_visible(window, true);
                    window.activate_window();
                });
            }),
            Request::Toggle(anchor) if !closed => {
                let summary = cx
                    .background_executor()
                    .spawn(async { crate::providers::tray_usage() })
                    .fallible()
                    .await
                    .unwrap_or_else(|| Err("Could not load usage".into()));
                let options = WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(anchor.bounds())),
                    display_id: anchor.display,
                    titlebar: None,
                    kind: WindowKind::PopUp,
                    is_resizable: false,
                    is_minimizable: false,
                    is_movable: false,
                    app_id: Some("interquota".into()),
                    ..Default::default()
                };
                match cx
                    .open_window(options, move |window, cx| {
                        let view = cx.new(|cx| popup::Popup::new(summary, dashboard, window, cx));
                        cx.new(|cx| Root::new(view, window, cx))
                    })
                    .await
                {
                    Ok(handle) => {
                        #[cfg(target_os = "linux")]
                        cx.update(|app| {
                            let _ = handle.update(app, |_, window, _| {
                                if let Err(error) = crate::window_x11::focus_popup(window) {
                                    tracing::warn!(%error, "Could not focus tray popup");
                                    window.remove_window();
                                }
                            });
                        });
                        popup = Some(handle);
                    }
                    Err(error) => tracing::warn!(%error, "Could not open tray popup"),
                }
            }
            Request::Toggle(_) => {}
        }
    }
}

fn close_dashboard(dashboard: WindowHandle<Root>, cx: &mut App) {
    if let Err(error) = dashboard.update(cx, |root, window, cx| {
        let Ok(desktop) = root.view().clone().downcast::<crate::desktop::Desktop>() else {
            tracing::warn!("Could not find the desktop view to send to the tray");
            return;
        };
        desktop.update(cx, |desktop, cx| desktop.send_to_tray(window, cx));
    }) {
        tracing::warn!(%error, "Could not close the main window from the tray");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bottom_panel_on_offset_monitor_keeps_popup_above_icon() {
        let anchor = Anchor {
            screen: Bounds::new(point(px(0.), px(541.)), size(px(1920.), px(1080.))),
            icon: Bounds::new(point(px(1880.), px(1597.)), size(px(24.), px(24.))),
            display: None,
        };
        let bounds = anchor.bounds();
        assert_eq!(bounds.right(), px(1912.));
        assert_eq!(bounds.top(), px(573.));
        assert_eq!(bounds.bottom(), px(1596.));
        assert_eq!(bounds.size.height, px(1023.));
    }

    #[test]
    fn short_display_reserves_the_bottom_panel() {
        let anchor = Anchor {
            screen: Bounds::new(point(px(0.), px(0.)), size(px(800.), px(480.))),
            icon: Bounds::new(point(px(600.), px(456.)), size(px(24.), px(24.))),
            display: None,
        };
        let bounds = anchor.bounds();
        assert_eq!(bounds.top(), px(32.));
        assert_eq!(bounds.bottom(), px(455.));
    }

    #[test]
    fn top_panel_and_small_negative_origin_monitor() {
        let anchor = Anchor {
            screen: Bounds::new(point(px(-320.), px(-50.)), size(px(320.), px(480.))),
            icon: Bounds::new(point(px(-312.), px(-74.)), size(px(20.), px(24.))),
            display: None,
        };
        let bounds = anchor.bounds();
        assert_eq!(bounds.origin, point(px(-312.), px(-18.)));
        assert_eq!(bounds.size, size(px(304.), px(448.)));
    }

    #[test]
    fn side_panels_leave_the_icon_clear_without_losing_height() {
        for (icon_x, popup_x) in [(0., 32.), (976., 608.)] {
            let anchor = Anchor {
                screen: Bounds::new(point(px(0.), px(0.)), size(px(1000.), px(800.))),
                icon: Bounds::new(point(px(icon_x), px(150.)), size(px(24.), px(24.))),
                display: None,
            };
            assert_eq!(
                anchor.bounds(),
                Bounds::new(point(px(popup_x), px(32.)), size(px(360.), px(768.)))
            );
        }
    }
}
