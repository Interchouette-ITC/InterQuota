//! Linux `StatusNotifierItem` for the desktop shell.

use crate::branding::icons;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{AsyncApp, Render, WindowHandle};
use ksni::{Icon, MenuItem, Tray, blocking::TrayMethods, menu::StandardItem};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

static AVAILABLE: AtomicBool = AtomicBool::new(false);

/// Whether the tray icon is running, so a minimized window can be restored from it.
pub fn available() -> bool {
    AVAILABLE.load(Ordering::Relaxed)
}

enum Request {
    Show,
    Quit,
}

struct QuotaTray {
    requests: UnboundedSender<Request>,
    icons: Vec<Icon>,
}

impl Tray for QuotaTray {
    fn id(&self) -> String {
        "interquota".into()
    }

    fn title(&self) -> String {
        "InterQuota".into()
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        self.icons.clone()
    }

    fn activate(&mut self, _: i32, _: i32) {
        let _ = self.requests.send(Request::Show);
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        vec![
            StandardItem {
                label: "Show InterQuota".into(),
                activate: Box::new(|tray: &mut Self| {
                    let _ = tray.requests.send(Request::Show);
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "Quit".into(),
                activate: Box::new(|tray: &mut Self| {
                    let _ = tray.requests.send(Request::Quit);
                }),
                ..Default::default()
            }
            .into(),
        ]
    }
}

fn q_icons() -> Result<Vec<Icon>, image::ImageError> {
    Ok(icons([16, 22, 32, 48])?
        .into_iter()
        .map(|pixels| {
            let size = i32::try_from(pixels.width()).expect("tray icon dimension fits in i32");
            let mut data = pixels.into_raw();
            for rgba in data.as_chunks_mut::<4>().0 {
                rgba.rotate_right(1); // The status notifier expects ARGB.
            }
            Icon {
                width: size,
                height: size,
                data,
            }
        })
        .collect())
}

// Window updates must run on GPUI's foreground executor.
#[allow(clippy::future_not_send)]
pub async fn listen<V: Render + 'static>(handle: WindowHandle<V>, cx: &AsyncApp) {
    let (requests, mut receiver) = unbounded_channel();
    let tray = cx
        .background_executor()
        .spawn(async move {
            let icons = q_icons().map_err(|error| error.to_string())?;
            QuotaTray { requests, icons }
                .spawn()
                .map_err(|error| error.to_string())
        })
        .fallible()
        .await
        .unwrap_or_else(|| Err("tray startup stopped".to_owned()));
    let _tray = match tray {
        Ok(tray) => {
            AVAILABLE.store(true, Ordering::Relaxed);
            tray
        }
        Err(error) => {
            eprintln!("System tray unavailable: {error}");
            return;
        }
    };
    while let Some(request) = receiver.recv().await {
        match request {
            Request::Show => cx.update(|app| {
                app.activate(true);
                let _ = handle.update(app, |_, window, _| window.activate_window());
            }),
            Request::Quit => {
                cx.update(|app| app.quit());
                break;
            }
        }
    }
}
