mod about;
mod branding;
mod components;
mod datetime;
mod desktop;
mod diagnostics;
mod home;
mod instance_lock;
mod logs;
mod preferences;
mod providers;
mod quota;
#[cfg(target_os = "linux")]
mod renderer;
mod theme;
mod tray;
mod usage;
mod window_state;
#[cfg(target_os = "linux")]
mod window_x11;

use gpui::{App, AppContext, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px, size};
use gpui_kit::component::Root;
use providers::ProvidersPage;

fn main() {
    if let Err(error) = diagnostics::init() {
        eprintln!("Could not initialize InterQuota diagnostics: {error}");
        std::process::exit(1);
    }
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "Starting InterQuota");
    let instance_lock = match instance_lock::acquire() {
        Ok(Some(lock)) => Some(lock),
        Ok(None) => {
            tracing::warn!("InterQuota is already running");
            return;
        }
        Err(error) => {
            tracing::warn!(%error, "Could not acquire the instance lock; continuing without it");
            None
        }
    };
    let can_save_window_state = instance_lock.is_some();
    #[cfg(target_os = "linux")]
    renderer::init();

    gpui_platform::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx: &mut App| {
            gpui_kit::init(cx);
            theme::apply(
                theme::saved_mode().unwrap_or_else(|| cx.window_appearance().into()),
                cx,
            );
            #[cfg(target_os = "linux")]
            theme::follow_desktop_font(cx);
            desktop::register_menus(cx);
            let bounds = Bounds::centered(None, size(px(1000.0), px(760.0)), cx);
            let restore = window_state::load(cx);
            let window = cx.open_window(
                WindowOptions {
                    window_bounds: Some(
                        restore
                            .window_bounds()
                            .unwrap_or(WindowBounds::Maximized(bounds)),
                    ),
                    titlebar: Some(TitlebarOptions {
                        title: Some("InterQuota".into()),
                        ..Default::default()
                    }),
                    app_id: Some("interquota".into()),
                    ..Default::default()
                },
                move |window, cx| {
                    #[cfg(target_os = "linux")]
                    renderer::startup_finished();
                    let providers = cx.new(|cx| ProvidersPage::new(window, cx));
                    let desktop = cx.new(|cx| {
                        // Restore the position first: building the icon takes long enough for
                        // the window to be seen where the window manager placed it.
                        window_state::observe(window, cx, restore, can_save_window_state);
                        desktop::Desktop::new(providers, window, cx)
                    });
                    #[cfg(target_os = "linux")]
                    if let Err(error) = window_x11::set_icon(window) {
                        tracing::warn!(%error, "Could not set the InterQuota window icon");
                    }
                    tracing::info!("Desktop window opened");
                    cx.new(|cx| Root::new(desktop, window, cx))
                },
            );
            cx.spawn(async move |cx| match window.await {
                Ok(handle) => tray::listen(handle, cx).await,
                Err(error) => {
                    tracing::error!(%error, "Could not open the InterQuota window");
                    #[cfg(target_os = "linux")]
                    renderer::retry_after_window_error();
                    cx.update(|app| app.quit());
                }
            })
            .detach();
            cx.activate(true);
        });
}
