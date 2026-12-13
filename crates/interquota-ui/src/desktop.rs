use std::{sync::Arc, time::Duration};

use gpui::{
    App, Context, Div, Entity, FocusHandle, FontWeight, KeyBinding, Menu, MenuItem, RenderImage,
    SharedString, Stateful, Subscription, Window, actions, div, img, linear_color_stop,
    linear_gradient, prelude::*, px, rgb, size, svg,
};
use gpui_kit::component::{ActiveTheme, Icon, IconName, ThemeMode};
#[cfg(not(target_os = "macos"))]
use gpui_kit::component::{global_state::GlobalState, menu::AppMenuBar};
use jiff::{Timestamp, tz::TimeZone};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

use crate::{
    about::{self, REPOSITORY},
    branding,
    providers::ProvidersPage,
    theme::{self, DEEP_PURPLE, LAVENDER, LIGHT_BACKGROUND, VIOLET, WHITE},
};

const LOGO_WIDTH: f32 = 144.;
const LOGO_HEIGHT: f32 = 24.;

#[allow(
    clippy::derive_partial_eq_without_eq,
    reason = "GPUI action macro generates PartialEq"
)]
mod menu_actions {
    use super::actions;

    actions!(
        interquota,
        [
            Quit,
            SendToTray,
            Minimize,
            ToggleFullScreen,
            ThemeLight,
            ThemeDark,
            ThemeSystem,
            Documentation,
            SendFeedback,
            SupportDevelopment,
            About,
        ]
    );
}

use menu_actions::{
    About, Documentation, Minimize, Quit, SendFeedback, SendToTray, SupportDevelopment, ThemeDark,
    ThemeLight, ThemeSystem, ToggleFullScreen,
};

pub fn register_menus(cx: &mut App) {
    macro_rules! shortcut {
        ($key:literal, $action:expr) => {{
            #[cfg(target_os = "macos")]
            let key = concat!("cmd-", $key);
            #[cfg(not(target_os = "macos"))]
            let key = concat!("ctrl-", $key);
            KeyBinding::new(key, $action, None)
        }};
    }
    cx.bind_keys([
        shortcut!("q", Quit),
        shortcut!("m", Minimize),
        KeyBinding::new("f11", ToggleFullScreen, None),
    ]);
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &Documentation, cx| {
        about::open_link(&format!("{REPOSITORY}/blob/dev/docs/README.md"), cx);
    });
    cx.on_action(|_: &SendFeedback, cx| about::open_link(&format!("{REPOSITORY}/issues/new"), cx));
    set_menus(theme::saved_mode(), cx);
}

/// Installs the application menus; `theme` is the checked Settings > Theme choice.
fn set_menus(theme: Option<ThemeMode>, cx: &mut App) {
    let menus = [
        Menu::new("File").items([
            MenuItem::submenu(Menu::new("Settings").items([MenuItem::submenu(
                Menu::new("Theme").items([
                    MenuItem::action("Light", ThemeLight).checked(theme == Some(ThemeMode::Light)),
                    MenuItem::action("Dark", ThemeDark).checked(theme == Some(ThemeMode::Dark)),
                    MenuItem::action("System", ThemeSystem).checked(theme.is_none()),
                ]),
            )])),
            MenuItem::separator(),
            MenuItem::action("Send to system tray", SendToTray),
            MenuItem::action("Quit", Quit),
        ]),
        Menu::new("View").items([
            MenuItem::action("Toggle Full Screen", ToggleFullScreen),
            MenuItem::action("Minimize Window", Minimize),
        ]),
        Menu::new("Help").items([
            MenuItem::action("Documentation", Documentation),
            MenuItem::action("Send Feedback", SendFeedback),
            MenuItem::action("Support Development", SupportDevelopment),
            MenuItem::separator(),
            MenuItem::action("About InterQuota", About),
        ]),
    ];
    #[cfg(not(target_os = "macos"))]
    GlobalState::global_mut(cx).set_app_menus(menus.into_iter().map(Menu::owned).collect());
    #[cfg(target_os = "macos")]
    cx.set_menus(menus);
}

pub struct Desktop {
    providers: Entity<ProvidersPage>,
    #[cfg(not(target_os = "macos"))]
    menu_bar: Entity<AppMenuBar>,
    focus: FocusHandle,
    wordmark: Option<Arc<RenderImage>>,
    logo_pixel_width: u32,
    version: String,
    clock: String,
    process_usage: Option<ProcessUsage>,
    follow_system_theme: bool,
    #[cfg(target_os = "linux")]
    x11: Option<crate::window_x11::X11Window>,
    #[cfg(target_os = "linux")]
    in_tray: bool,
    _appearance: Subscription,
    #[cfg(target_os = "linux")]
    _activation: Subscription,
}

impl Desktop {
    pub fn new(
        providers: Entity<ProvidersPage>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let follow_system_theme = theme::saved_mode().is_none();
        if follow_system_theme {
            theme::apply(window.appearance().into(), cx);
        }
        let appearance = cx.observe_window_appearance(window, |desktop, window, cx| {
            if desktop.follow_system_theme {
                theme::apply(window.appearance().into(), cx);
            }
        });
        let desktop = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            let _ = desktop.update(cx, |desktop, cx| desktop.send_to_tray(window, cx));
            false
        });
        #[cfg(target_os = "linux")]
        let activation = cx.observe_window_activation(window, |desktop, window, _| {
            // Dismissing a menu can briefly report focus on the iconified
            // dashboard. Only restore its taskbar entry once it is visible.
            if desktop.in_tray
                && window.is_window_active()
                && let Some(x11) = &desktop.x11
                && matches!(x11.is_minimized(), Ok(false))
            {
                desktop.set_in_tray(false);
            }
        });
        let zone = TimeZone::get("Europe/Dublin").unwrap_or(TimeZone::UTC);
        let clock = clock_label(&zone);
        cx.spawn(async move |desktop, cx| {
            let pid = Pid::from_u32(std::process::id());
            let mut system = System::new();
            loop {
                let (next_system, usage) = cx
                    .background_executor()
                    .spawn(async move {
                        system.refresh_processes_specifics(
                            ProcessesToUpdate::Some(&[pid]),
                            ProcessRefreshKind::new().with_cpu().with_memory(),
                        );
                        let usage = system.process(pid).map(|process| ProcessUsage {
                            rss_mib: process.memory() / (1024 * 1024),
                            cpu_percent: process.cpu_usage(),
                        });
                        (system, usage)
                    })
                    .fallible()
                    .await
                    .unwrap_or_else(|| (System::new(), None));
                system = next_system;

                if desktop
                    .update(cx, |desktop, cx| {
                        desktop.clock = clock_label(&zone);
                        desktop.process_usage = usage;
                        #[cfg(target_os = "linux")]
                        if desktop.in_tray && !crate::tray::available() {
                            desktop.set_in_tray(false);
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }

                cx.background_executor().timer(Duration::from_secs(1)).await;
            }
        })
        .detach();

        let version = env!("CARGO_PKG_VERSION");
        let version = option_env!("INTERQUOTA_REVISION").map_or_else(
            || format!("v{version}"),
            |revision| format!("v{version} ({revision})"),
        );
        Self {
            providers,
            #[cfg(not(target_os = "macos"))]
            menu_bar: AppMenuBar::new(cx),
            focus,
            wordmark: None,
            logo_pixel_width: 0,
            version,
            clock,
            process_usage: None,
            follow_system_theme,
            #[cfg(target_os = "linux")]
            x11: crate::window_x11::X11Window::new(window)
                .inspect_err(|error| eprintln!("Could not connect to the X11 window: {error}"))
                .ok()
                .flatten(),
            #[cfg(target_os = "linux")]
            in_tray: false,
            _appearance: appearance,
            #[cfg(target_os = "linux")]
            _activation: activation,
        }
    }

    /// Applies and saves a theme; `None` follows the system appearance.
    fn set_theme(&mut self, mode: Option<ThemeMode>, window: &Window, cx: &mut Context<Self>) {
        self.follow_system_theme = mode.is_none();
        theme::apply(mode.unwrap_or_else(|| window.appearance().into()), cx);
        theme::save_mode(mode);
        set_menus(mode, cx);
        #[cfg(not(target_os = "macos"))]
        self.menu_bar.update(cx, AppMenuBar::reload);
    }

    fn toggle_theme(&mut self, window: &Window, cx: &mut Context<Self>) {
        let mode = if cx.theme().is_dark() {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        };
        self.set_theme(Some(mode), window, cx);
    }

    #[cfg(target_os = "linux")]
    fn send_to_tray(&mut self, window: &Window, _: &App) {
        self.set_in_tray(crate::tray::available());
        window.minimize_window();
    }

    #[cfg(target_os = "linux")]
    fn set_in_tray(&mut self, hidden: bool) {
        if self.in_tray != hidden
            && let Some(x11) = &self.x11
        {
            match x11.set_skip_taskbar(hidden) {
                Ok(()) => self.in_tray = hidden,
                Err(error) => eprintln!("Could not update the taskbar entry: {error}"),
            }
        }
    }

    #[cfg(any(target_os = "windows", target_os = "macos"))]
    #[allow(clippy::unused_self)]
    fn send_to_tray(&self, window: &Window, cx: &App) {
        if !crate::tray::available() {
            window.minimize_window();
            return;
        }
        #[cfg(target_os = "macos")]
        cx.hide();
        #[cfg(target_os = "windows")]
        {
            let _ = cx;
            if !crate::tray::set_visible(window, false) {
                window.minimize_window();
            }
        }
    }

    fn header(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .flex()
            .flex_col()
            .flex_none()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap_2()
                    .h(px(28.))
                    .px_5()
                    .bg(linear_gradient(
                        105.,
                        linear_color_stop(rgb(DEEP_PURPLE), 0.),
                        linear_color_stop(rgb(VIOLET), 1.),
                    ))
                    .text_color(rgb(LAVENDER))
                    .text_size(px(13.))
                    .child(self.clock.clone())
                    .child(
                        div()
                            .id("theme-toggle")
                            .tooltip(about::tooltip(if theme.is_dark() {
                                "Switch to light theme"
                            } else {
                                "Switch to dark theme"
                            }))
                            .size(px(20.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .on_click(cx.listener(|desktop, _, window, cx| {
                                desktop.toggle_theme(window, cx);
                            }))
                            .child(
                                svg()
                                    .path(if theme.is_dark() {
                                        "icons/sun.svg"
                                    } else {
                                        "icons/moon.svg"
                                    })
                                    .size(px(16.))
                                    .text_color(rgb(LAVENDER)),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(48.))
                    .px_5()
                    .bg(rgb(WHITE))
                    .border_b_1()
                    .border_color(theme.border)
                    .when_some(self.wordmark.clone(), |header, wordmark| {
                        header.child(img(wordmark).w(px(LOGO_WIDTH)).h(px(LOGO_HEIGHT)))
                    }),
            )
            .child(
                div()
                    .h(px(40.))
                    .px_5()
                    .flex()
                    .items_end()
                    .bg(theme.background)
                    .border_b_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .px_3()
                            .py_2()
                            .border_b_2()
                            .border_color(theme.primary)
                            .text_sm()
                            .text_color(theme.primary)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Providers"),
                    ),
            )
    }

    fn footer(&self, compact: bool, cx: &Context<Self>) -> impl IntoElement {
        let (background, text) = if cx.theme().is_dark() {
            (LIGHT_BACKGROUND, DEEP_PURPLE)
        } else {
            (DEEP_PURPLE, LAVENDER)
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(32.))
            .px_5()
            .border_t_1()
            .border_color(rgb(VIOLET))
            .bg(rgb(background))
            .text_size(px(12.))
            .text_color(rgb(text))
            .child(
                div().flex_1().child(
                    div()
                        .id("footer-support")
                        .tooltip(about::tooltip("Support development"))
                        .flex()
                        .items_center()
                        .gap_1()
                        .w_auto()
                        .cursor_pointer()
                        .hover(Styled::underline)
                        .child(
                            Icon::new(IconName::Heart)
                                .size(px(12.))
                                .text_color(rgb(text)),
                        )
                        .child("Support")
                        .on_click(|_, window, cx| about::open_support(window, cx)),
                ),
            )
            .child("InterQuota · ")
            .child(
                footer_link("footer-version", self.version.clone())
                    .tooltip(about::tooltip(REPOSITORY))
                    .on_click(|_, _, cx| about::open_link(REPOSITORY, cx)),
            )
            .child(" · ")
            .child(
                footer_link("footer-about", "About")
                    .tooltip(about::tooltip("About InterQuota"))
                    .on_click(cx.listener(|desktop, _, window, cx| {
                        about::open_about(desktop.version.clone().into(), window, cx);
                    })),
            )
            .child(div().flex_1().flex().justify_end().when(!compact, |right| {
                right.child(self.process_usage.as_ref().map_or_else(
                    || "RAM … · CPU …".into(),
                    |usage| format!("RAM {} MiB · CPU {:.0}%", usage.rss_mib, usage.cpu_percent),
                ))
            }))
    }
}

impl Render for Desktop {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let logo_size =
            size(px(LOGO_WIDTH), px(LOGO_HEIGHT)).to_device_pixels(window.scale_factor());
        let logo_pixel_width = u32::from(logo_size.width);
        if logo_pixel_width != self.logo_pixel_width {
            self.logo_pixel_width = logo_pixel_width;
            if let Some(old) = self.wordmark.take() {
                cx.drop_image(old, Some(window));
            }
            self.wordmark = branding::wordmark(logo_pixel_width, u32::from(logo_size.height))
                .inspect_err(|error| eprintln!("Could not load the InterQuota wordmark: {error}"))
                .ok();
        }
        let compact = window.viewport_size().width < px(520.);
        let root = div()
            .size_full()
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .on_action(cx.listener(|desktop, _: &ThemeLight, window, cx| {
                desktop.set_theme(Some(ThemeMode::Light), window, cx);
            }))
            .on_action(cx.listener(|desktop, _: &ThemeDark, window, cx| {
                desktop.set_theme(Some(ThemeMode::Dark), window, cx);
            }))
            .on_action(cx.listener(|desktop, _: &ThemeSystem, window, cx| {
                desktop.set_theme(None, window, cx);
            }))
            .on_action(cx.listener(|desktop, _: &About, window, cx| {
                about::open_about(desktop.version.clone().into(), window, cx);
            }))
            .on_action(|_: &SupportDevelopment, window, cx| about::open_support(window, cx))
            .on_action(|_: &ToggleFullScreen, window, _| window.toggle_fullscreen())
            .on_action(cx.listener(|desktop, _: &SendToTray, window, cx| {
                desktop.send_to_tray(window, cx);
            }))
            .on_action(|_: &Minimize, window, _| window.minimize_window());
        #[cfg(not(target_os = "macos"))]
        let root = root.when(!window.is_fullscreen(), |root| {
            root.child(
                div()
                    .h(px(29.))
                    .flex_none()
                    .px_2()
                    .bg(cx.theme().popover)
                    .text_color(cx.theme().popover_foreground)
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(self.menu_bar.clone()),
            )
        });
        root.child(self.header(cx))
            .child(div().flex_1().min_h_0().child(self.providers.clone()))
            .child(self.footer(compact, cx))
    }
}

fn footer_link(id: &'static str, label: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .cursor_pointer()
        .hover(Styled::underline)
        .child(label.into())
}

struct ProcessUsage {
    rss_mib: u64,
    cpu_percent: f32,
}

fn clock_label(zone: &TimeZone) -> String {
    Timestamp::now()
        .to_zoned_datetime(zone.clone())
        .strftime("%-d %b %Y %H:%M:%S")
        .to_string()
        .replace(" Sep ", " Sept ")
}
