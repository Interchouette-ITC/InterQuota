mod about;
mod branding;
mod desktop;
mod instance_lock;
mod providers;
#[cfg(target_os = "linux")]
mod renderer;
mod theme;
#[cfg(target_os = "linux")]
mod tray;
mod window_state;
#[cfg(target_os = "linux")]
mod window_x11;

use gpui::{App, AppContext, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px, size};
use gpui_kit::component::Root;
use providers::ProvidersPage;

fn main() {
    let instance_lock = match instance_lock::acquire() {
        Ok(Some(lock)) => Some(lock),
        Ok(None) => {
            eprintln!("InterQuota is already running");
            return;
        }
        Err(error) => {
            eprintln!("Could not acquire InterQuota instance lock: {error}; continuing without it");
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
                        eprintln!("Could not set the InterQuota window icon: {error}");
                    }
                    cx.new(|cx| Root::new(desktop, window, cx))
                },
            );
            cx.spawn(async move |cx| match window.await {
                Ok(handle) => {
                    #[cfg(target_os = "linux")]
                    tray::listen(handle, cx).await;
                    #[cfg(not(target_os = "linux"))]
                    let _ = handle;
                }
                Err(error) => {
                    eprintln!("Could not open InterQuota window: {error}");
                    #[cfg(target_os = "linux")]
                    renderer::retry_after_window_error();
                    cx.update(|app| app.quit());
                }
            })
            .detach();
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            cx.activate(true);
        });
}
