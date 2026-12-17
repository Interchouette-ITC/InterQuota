//! Keep the icon in the panel's application group. When no native menu
//! is exported, GNOME Panel forwards right clicks to the item's `ContextMenu`.
//! `XEmbed` is a fallback for panels without a `StatusNotifier` watcher.
mod xembed;

use std::{
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

use futures_lite::StreamExt;
use gpui::{AsyncApp, Bounds, Render, WindowHandle, point, px, size};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use tokio::sync::mpsc::UnboundedSender;
use x11rb::{
    connection::Connection,
    protocol::{randr::ConnectionExt as _, xproto::ConnectionExt as _},
    rust_connection::RustConnection,
};
use zbus::{Proxy, connection::Builder};

use super::{AVAILABLE, Anchor, Request};
use crate::branding::icons;

const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const ITEM: &str = "/StatusNotifierItem";

/// Starts the Linux tray integration.
pub fn start<V: Render + 'static>(
    dashboard: WindowHandle<V>,
    requests: UnboundedSender<Request>,
    cx: &AsyncApp,
) {
    let scale = cx.update(|app| {
        dashboard
            .update(app, |_, window, _| {
                matches!(
                    HasWindowHandle::window_handle(window).ok()?.as_raw(),
                    RawWindowHandle::Xcb(_)
                )
                .then(|| window.scale_factor())
            })
            .ok()
            .flatten()
    });
    cx.background_executor()
        .spawn(async move {
            if let Err(error) = serve(requests.clone(), scale).await {
                AVAILABLE.store(false, Ordering::Relaxed);
                if let Some(scale) = scale {
                    match xembed::start(scale, requests) {
                        Ok(true) => return,
                        Ok(false) => {}
                        Err(error) => tracing::warn!(%error, "X11 tray unavailable"),
                    }
                }
                tracing::warn!(%error, "System tray unavailable");
            }
        })
        .detach();
}

async fn serve(
    requests: UnboundedSender<Request>,
    scale: Option<f32>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let notifier = Notifier::new(requests, scale)?;
    let conn = Builder::session().serve_at(ITEM, notifier).build().await?;
    let watcher = Proxy::new(&conn, WATCHER, "/StatusNotifierWatcher", WATCHER).await?;
    let mut owners = watcher.receive_owner_changed().await?;
    let mut hosts = watcher
        .receive_property_changed::<bool>("IsStatusNotifierHostRegistered")
        .await;
    // The watcher can outlive the panel. Keep the taskbar entry reachable
    // while no host is displaying icons, and re-register on watcher restart.
    register(&watcher).await?;
    loop {
        tokio::select! {
            owner = owners.next() => {
                AVAILABLE.store(false, Ordering::Relaxed);
                let Some(owner) = owner else { return Ok(()) };
                if owner.is_some() {
                    register(&watcher).await?;
                }
            }
            Some(host) = hosts.next() => {
                AVAILABLE.store(host.get().await.unwrap_or(false), Ordering::Relaxed);
            }
        }
    }
}

async fn register(watcher: &Proxy<'_>) -> zbus::Result<()> {
    watcher
        .call::<_, _, ()>("RegisterStatusNotifierItem", &ITEM)
        .await?;
    let visible = watcher
        .get_property("IsStatusNotifierHostRegistered")
        .await?;
    AVAILABLE.store(visible, Ordering::Relaxed);
    Ok(())
}

type Pixmap = (i32, i32, Vec<u8>);

struct Notifier {
    requests: UnboundedSender<Request>,
    icons: Vec<Pixmap>,
    scale: Option<f32>,
    last_press: Option<Instant>,
}

impl Notifier {
    fn new(
        requests: UnboundedSender<Request>,
        scale: Option<f32>,
    ) -> Result<Self, image::ImageError> {
        let icons = icons([16, 22, 32, 48])?
            .into_iter()
            .map(|pixels| {
                let size = i32::try_from(pixels.width()).expect("tray icon dimension fits in i32");
                let mut data = pixels.into_raw();
                for rgba in data.as_chunks_mut::<4>().0 {
                    rgba.rotate_right(1); // The panel expects ARGB.
                }
                (size, size, data)
            })
            .collect();
        Ok(Self {
            requests,
            icons,
            scale,
            last_press: None,
        })
    }
}

#[allow(
    clippy::unused_self,
    reason = "D-Bus property getters require a receiver"
)]
#[zbus::interface(name = "org.kde.StatusNotifierItem")]
impl Notifier {
    #[zbus(property)]
    const fn id(&self) -> &'static str {
        "interquota"
    }

    #[zbus(property)]
    const fn category(&self) -> &'static str {
        "ApplicationStatus"
    }

    #[zbus(property)]
    const fn title(&self) -> &'static str {
        "InterQuota"
    }

    #[zbus(property)]
    const fn status(&self) -> &'static str {
        "Active"
    }

    #[zbus(property)]
    fn icon_pixmap(&self) -> Vec<Pixmap> {
        self.icons.clone()
    }

    fn activate(&self, x: i32, y: i32) {
        let _ = (x, y);
        let _ = self.requests.send(Request::Show);
    }

    fn context_menu(&mut self, x: i32, y: i32) -> zbus::fdo::Result<()> {
        // GNOME Panel sends a second ContextMenu for GTK's double/triple
        // press event immediately after the physical press.
        let now = Instant::now();
        if self
            .last_press
            .is_some_and(|last| now.duration_since(last) < Duration::from_millis(20))
        {
            return Ok(());
        }
        self.last_press = Some(now);
        if let Some(scale) = self.scale {
            let pos = panel_anchor(x, y, scale)
                .map_err(|error| zbus::fdo::Error::Failed(error.to_string()))?;
            let _ = self.requests.send(Request::Toggle(pos));
        }
        Ok(())
    }
}

type ResultBox<T> = Result<T, Box<dyn std::error::Error>>;

fn panel_anchor(x: i32, y: i32, scale: f32) -> ResultBox<Anchor> {
    let (conn, screen) = x11rb::connect(None)?;
    let root = conn.setup().roots[screen].root;
    // The panel supplies a point on the edge facing the desktop.
    anchor(&conn, root, scale, x.try_into()?, y.try_into()?, 0, 0)
}

fn anchor(
    conn: &RustConnection,
    root: u32,
    scale: f32,
    x: i16,
    y: i16,
    width: u16,
    height: u16,
) -> ResultBox<Anchor> {
    let bounds = |x: i16, y: i16, w: u16, h: u16| {
        Bounds::new(
            point(px(f32::from(x) / scale), px(f32::from(y) / scale)),
            size(px(f32::from(w) / scale), px(f32::from(h) / scale)),
        )
    };
    let icon = bounds(x, y, width, height);
    // GPUI exposes a whole X screen, which may span several RandR monitors.
    let monitor = conn
        .randr_get_monitors(root, true)
        .ok()
        .and_then(|reply| reply.reply().ok())
        .and_then(|reply| {
            reply
                .monitors
                .iter()
                .map(|m| bounds(m.x, m.y, m.width, m.height))
                .find(|screen| screen.contains(&icon.center()))
        });
    let screen = if let Some(monitor) = monitor {
        monitor
    } else {
        let root = conn.get_geometry(root)?.reply()?;
        bounds(0, 0, root.width, root.height)
    };
    Ok(Anchor {
        icon,
        screen,
        display: None,
    })
}
