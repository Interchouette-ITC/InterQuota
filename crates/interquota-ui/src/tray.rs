//! Left click restores the dashboard. Right click toggles a transient summary.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod native;
mod popup;

use gpui::{
    AppContext, AsyncApp, Bounds, DisplayId, Pixels, Render, WindowBounds, WindowHandle,
    WindowKind, WindowOptions, point, px, size,
};
use gpui_kit::component::Root;
use tokio::sync::mpsc::unbounded_channel;

use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(target_os = "windows")]
pub use native::set_visible;

static AVAILABLE: AtomicBool = AtomicBool::new(false);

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
    fn bounds(&self, height: f32) -> Bounds<Pixels> {
        let margin = px(8.);
        let screen = self.screen;
        let width = px(360.).min(screen.size.width - margin * 2.);
        let x = (self.icon.center().x - width / 2.)
            .min(screen.right() - margin - width)
            .max(screen.left() + margin);

        // Reserve the panel's space even when scaling leaves less than the
        // normal popup height. The list scrolls instead of covering the icon.
        let top = screen.top() + margin;
        let bottom = screen.bottom() - margin;
        let above = (self.icon.top() - margin).min(bottom) - top;
        let below = bottom - (self.icon.bottom() + margin).max(top);
        let height = px(height.min(540.)).min(above.max(below));
        let y = if above > below {
            top + above - height
        } else {
            bottom - below
        };
        Bounds::new(point(x, y), size(width, height))
    }
}

// Window updates must run on GPUI's foreground executor.
#[allow(clippy::future_not_send)]
pub async fn listen<V: Render + 'static>(dashboard: WindowHandle<V>, cx: &AsyncApp) {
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
            eprintln!("System tray unavailable: {error}");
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
                    window_bounds: Some(WindowBounds::Windowed(
                        anchor.bounds(popup::height(&summary)),
                    )),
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
                        let view = cx.new(|cx| popup::Popup::new(summary, window, cx));
                        cx.new(|cx| Root::new(view, window, cx))
                    })
                    .await
                {
                    Ok(handle) => {
                        #[cfg(target_os = "linux")]
                        cx.update(|app| {
                            let _ = handle.update(app, |_, window, _| {
                                if let Err(error) = crate::window_x11::focus_popup(window) {
                                    eprintln!("Could not focus tray popup: {error}");
                                    window.remove_window();
                                }
                            });
                        });
                        popup = Some(handle);
                    }
                    Err(error) => eprintln!("Could not open tray popup: {error}"),
                }
            }
            Request::Toggle(_) => {}
        }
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
        let bounds = anchor.bounds(800.);
        assert_eq!(bounds.right(), px(1912.));
        assert_eq!(bounds.bottom(), px(1589.));
        assert_eq!(bounds.size.height, px(540.));
    }

    #[test]
    fn short_display_reserves_the_bottom_panel() {
        let anchor = Anchor {
            screen: Bounds::new(point(px(0.), px(0.)), size(px(800.), px(480.))),
            icon: Bounds::new(point(px(600.), px(456.)), size(px(24.), px(24.))),
            display: None,
        };
        let bounds = anchor.bounds(600.);
        assert_eq!(bounds.top(), px(8.));
        assert_eq!(bounds.bottom(), px(448.));
    }

    #[test]
    fn top_panel_and_small_negative_origin_monitor() {
        let anchor = Anchor {
            screen: Bounds::new(point(px(-320.), px(-50.)), size(px(320.), px(480.))),
            icon: Bounds::new(point(px(-312.), px(-74.)), size(px(20.), px(24.))),
            display: None,
        };
        let bounds = anchor.bounds(600.);
        assert_eq!(bounds.origin, point(px(-312.), px(-42.)));
        assert_eq!(bounds.size, size(px(304.), px(464.)));
    }
}
