#[cfg(target_os = "linux")]
use std::{fs, io};
use std::{sync::Arc, time::Duration};

use gpui::{
    App, Context, Entity, FocusHandle, KeyBinding, Menu, MenuItem, MouseButton,
    NavigationDirection, RenderImage, Subscription, Window, actions, div, img, linear_color_stop,
    linear_gradient, prelude::*, px, rgb, size, svg,
};
use gpui_kit::component::{
    ActiveTheme, Icon, IconName, ThemeMode, WindowExt, notification::Notification,
};
#[cfg(not(target_os = "macos"))]
use gpui_kit::component::{global_state::GlobalState, menu::AppMenuBar};
use jiff::{Timestamp, tz::TimeZone};
use num_traits::ToPrimitive as _;
use sysinfo::{
    CpuRefreshKind, MemoryRefreshKind, Pid, ProcessRefreshKind, ProcessesToUpdate, RefreshKind,
    System,
};

use crate::preferences::{
    DesktopSection, OverviewOrder, ProviderOrder, QuotaDisplay, Surface, Views,
};
use crate::{
    about::{self, REPOSITORY},
    branding, components, datetime,
    home::HomePage,
    logs::LogsPage,
    providers::ProvidersPage,
    theme::{self, DEEP_PURPLE, LAVENDER, VIOLET},
};

const LOGO_WIDTH: f32 = 144.;
const LOGO_HEIGHT: f32 = 24.;

#[allow(
    clippy::derive_partial_eq_without_eq,
    reason = "GPUI action macro generates PartialEq"
)]
mod menu_actions {
    use super::{DesktopSection, OverviewOrder, QuotaDisplay, Surface, actions};

    actions!(
        interquota,
        [
            Quit,
            SendToTray,
            Minimize,
            ToggleFullScreen,
            RefreshHomeQuotas,
            ResetCustomOrder,
            ResetHomeColumns,
            ThemeLight,
            ThemeDark,
            ThemeSystem,
            Documentation,
            SendFeedback,
            SupportDevelopment,
            About,
        ]
    );

    #[derive(Clone, PartialEq, Eq, gpui::Action)]
    #[action(namespace = interquota, no_json)]
    pub(super) struct ToggleSection(pub DesktopSection);

    #[derive(Clone, PartialEq, Eq, gpui::Action)]
    #[action(namespace = interquota, no_json)]
    pub(super) struct SetQuotaDisplay(pub Surface, pub QuotaDisplay);

    #[derive(Clone, PartialEq, Eq, gpui::Action)]
    #[action(namespace = interquota, no_json)]
    pub(super) struct SetOverviewOrder(pub Surface, pub OverviewOrder);

    #[derive(Clone, PartialEq, Eq, gpui::Action)]
    #[action(namespace = interquota, no_json)]
    pub(super) struct ToggleCardsExpanded(pub Surface);
}

use menu_actions::{
    About, Documentation, Minimize, Quit, RefreshHomeQuotas, ResetCustomOrder, ResetHomeColumns,
    SendFeedback, SendToTray, SetOverviewOrder, SetQuotaDisplay, SupportDevelopment, ThemeDark,
    ThemeLight, ThemeSystem, ToggleCardsExpanded, ToggleFullScreen, ToggleSection,
};

/// Registers native application menus.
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
    Views::init(cx);
    cx.bind_keys([
        shortcut!("q", Quit),
        shortcut!("m", Minimize),
        shortcut!("r", RefreshHomeQuotas),
        KeyBinding::new("f11", ToggleFullScreen, None),
    ]);
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &Documentation, cx| {
        about::open_link(&format!("{REPOSITORY}/blob/dev/docs/README.md"), cx);
    });
    cx.on_action(|_: &SendFeedback, cx| about::open_link(&format!("{REPOSITORY}/issues/new"), cx));
    set_menus(theme::saved_mode(), cx);
}

/// The quota display, overview order and card details items for one surface.
fn surface_menu(surface: Surface, cx: &App) -> [MenuItem; 3] {
    let display = surface.display(cx);
    let order = surface.order(cx);
    let providers = ProviderOrder::current(cx);
    let (title, name) = match surface {
        Surface::Tray => ("Tray", "tray"),
        Surface::Home => ("Home", "Home"),
    };
    let title = |text: &str| format!("{title} {text}");
    [
        MenuItem::submenu(
            Menu::new(title("quota display")).items([
                MenuItem::action(
                    "Remaining quota",
                    SetQuotaDisplay(surface, QuotaDisplay::Left),
                )
                .checked(display == QuotaDisplay::Left),
                MenuItem::action("Used quota", SetQuotaDisplay(surface, QuotaDisplay::Used))
                    .checked(display == QuotaDisplay::Used),
            ]),
        ),
        MenuItem::submenu(
            Menu::new(title("overview order")).items(
                [
                    OverviewOrder::LowestFirst,
                    OverviewOrder::HighestFirst,
                    OverviewOrder::WindowOrder,
                ]
                .map(|choice| {
                    MenuItem::action(
                        choice.label(display, providers),
                        SetOverviewOrder(surface, choice),
                    )
                    .checked(order == choice)
                }),
            ),
        ),
        MenuItem::action(
            format!("Expand {name} cards by default"),
            ToggleCardsExpanded(surface),
        )
        .checked(surface.cards_expanded(cx)),
    ]
}

/// Installs the application menus; `theme` is the checked Settings > Theme choice.
fn set_menus(theme: Option<ThemeMode>, cx: &mut App) {
    let [tray_display, tray_order, tray_cards] = surface_menu(Surface::Tray, cx);
    let [home_display, home_order, home_cards] = surface_menu(Surface::Home, cx);
    let menus = [
        Menu::new("File").items([
            MenuItem::action("Send to system tray", SendToTray),
            MenuItem::submenu(
                Menu::new("Settings").items([
                    MenuItem::submenu(
                        Menu::new("Theme").items([
                            MenuItem::action("Light", ThemeLight)
                                .checked(theme == Some(ThemeMode::Light)),
                            MenuItem::action("Dark", ThemeDark)
                                .checked(theme == Some(ThemeMode::Dark)),
                            MenuItem::action("System", ThemeSystem).checked(theme.is_none()),
                        ]),
                    ),
                    MenuItem::separator(),
                    tray_display,
                    tray_order,
                    tray_cards,
                    MenuItem::separator(),
                    home_display,
                    home_order,
                    home_cards,
                    MenuItem::separator(),
                    MenuItem::action("Show Clock", ToggleSection(DesktopSection::Clock))
                        .checked(DesktopSection::Clock.visible(cx)),
                    MenuItem::action("Show Header", ToggleSection(DesktopSection::Header))
                        .checked(DesktopSection::Header.visible(cx)),
                    MenuItem::action("Show Footer", ToggleSection(DesktopSection::Footer))
                        .checked(DesktopSection::Footer.visible(cx)),
                ]),
            ),
            MenuItem::separator(),
            MenuItem::action("Quit", Quit),
        ]),
        Menu::new("View").items([
            MenuItem::action("Toggle Full Screen", ToggleFullScreen),
            MenuItem::action("Minimize Window", Minimize),
            MenuItem::separator(),
            MenuItem::action("Refresh Home Quotas", RefreshHomeQuotas),
            MenuItem::action("Reset Custom Order to A–Z", ResetCustomOrder),
            MenuItem::action("Reset Home Columns", ResetHomeColumns),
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Home,
    Providers,
    Logs,
}

impl Page {
    const ALL: [Self; 3] = [Self::Home, Self::Providers, Self::Logs];

    const fn label(self) -> &'static str {
        match self {
            Self::Home => "Home",
            Self::Providers => "Providers",
            Self::Logs => "Logs",
        }
    }
}

/// Visited pages, browsed with the mouse back and forward buttons like a website.
#[derive(Debug)]
struct History {
    current: Page,
    back: Vec<Page>,
    forward: Vec<Page>,
}

impl History {
    const LIMIT: usize = 50;

    const fn new(current: Page) -> Self {
        Self {
            current,
            back: Vec::new(),
            forward: Vec::new(),
        }
    }

    /// Opens a page and forgets the forward pages; returns whether it changed.
    fn visit(&mut self, page: Page) -> bool {
        if page == self.current {
            return false;
        }
        if self.back.len() == Self::LIMIT {
            self.back.remove(0);
        }
        self.back.push(self.current);
        self.forward.clear();
        self.current = page;
        true
    }

    fn step(&mut self, direction: NavigationDirection) -> bool {
        let (from, to) = match direction {
            NavigationDirection::Back => (&mut self.back, &mut self.forward),
            NavigationDirection::Forward => (&mut self.forward, &mut self.back),
        };
        let Some(page) = from.pop() else {
            return false;
        };
        to.push(self.current);
        self.current = page;
        true
    }
}

/// Root desktop application state.
pub struct Desktop {
    home: Entity<HomePage>,
    providers: Entity<ProvidersPage>,
    logs: Entity<LogsPage>,
    history: History,
    #[cfg(not(target_os = "macos"))]
    menu_bar: Entity<AppMenuBar>,
    focus: FocusHandle,
    wordmark: Option<Arc<RenderImage>>,
    logo_pixel_width: u32,
    version: String,
    clock: String,
    resource_usage: Option<ResourceUsage>,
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
        cx.observe_global::<Views>(Self::views_changed).detach();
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
        let zone = TimeZone::system();
        let clock = clock_label(&zone);
        cx.spawn(async move |desktop, cx| {
            let pid = Pid::from_u32(std::process::id());
            let mut monitor = ResourceMonitor::default();
            loop {
                let (next_monitor, usage) = cx
                    .background_executor()
                    .spawn(async move {
                        let usage = monitor.sample(pid);
                        (monitor, usage)
                    })
                    .fallible()
                    .await
                    .unwrap_or_default();
                monitor = next_monitor;

                if desktop
                    .update(cx, |desktop, cx| {
                        desktop.clock = clock_label(&zone);
                        desktop.resource_usage = usage;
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

        Self {
            home: cx.new(HomePage::new),
            providers,
            logs: cx.new(|cx| LogsPage::new(window, cx)),
            history: History::new(Page::Home),
            #[cfg(not(target_os = "macos"))]
            menu_bar: AppMenuBar::new(cx),
            focus,
            wordmark: None,
            logo_pixel_width: 0,
            version: version_label(),
            clock,
            resource_usage: None,
            follow_system_theme,
            #[cfg(target_os = "linux")]
            x11: crate::window_x11::X11Window::new(window)
                .inspect_err(|error| tracing::warn!(%error, "Could not connect to the X11 window"))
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

    fn navigate(&mut self, update: impl FnOnce(&mut History) -> bool, cx: &mut Context<Self>) {
        if update(&mut self.history) {
            let page = self.history.current;
            if page == Page::Home {
                self.home.update(cx, |_, cx| HomePage::reload(cx));
            }
            self.logs
                .update(cx, |logs, cx| logs.set_active(page == Page::Logs, cx));
            cx.notify();
        }
    }

    fn views_changed(&mut self, cx: &mut Context<Self>) {
        set_menus(theme::saved_mode(), cx);
        #[cfg(not(target_os = "macos"))]
        self.menu_bar.update(cx, AppMenuBar::reload);
        cx.notify();
    }

    fn refresh_home_quotas(
        &mut self,
        _: &RefreshHomeQuotas,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.home
            .update(cx, |home, cx| home.refresh_all(window, cx));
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
    pub(crate) fn send_to_tray(&mut self, window: &Window, _: &App) {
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
                Err(error) => tracing::warn!(%error, "Could not update the taskbar entry"),
            }
        }
    }

    #[cfg(any(target_os = "windows", target_os = "macos"))]
    #[allow(
        clippy::unused_self,
        reason = "shares the call signature of the Linux variant, which updates tray state"
    )]
    pub(crate) fn send_to_tray(&self, window: &Window, cx: &App) {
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

    fn clock_bar(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let desktop = cx.weak_entity();
        let toggle = components::theme_toggle::render(
            theme.is_dark(),
            svg()
                .path(if theme.is_dark() {
                    "icons/sun.svg"
                } else {
                    "icons/moon.svg"
                })
                .size(px(16.))
                .text_color(rgb(LAVENDER)),
            move |action, _, window, cx| {
                if action == "toggleTheme" {
                    desktop
                        .update(cx, |desktop, cx| desktop.toggle_theme(window, cx))
                        .ok();
                }
            },
        );
        div()
            .bg(linear_gradient(
                105.,
                linear_color_stop(rgb(DEEP_PURPLE), 0.),
                linear_color_stop(rgb(VIOLET), 1.),
            ))
            .child(components::clock_bar::render(&self.clock, toggle))
    }

    fn header(&self, cx: &Context<Self>) -> impl IntoElement {
        let dark = cx.theme().is_dark();
        let clock = DesktopSection::Clock
            .visible(cx)
            .then(|| self.clock_bar(cx));
        let brand = DesktopSection::Header.visible(cx).then(|| {
            components::brand_bar::render(
                dark,
                components::optional(
                    self.wordmark
                        .clone()
                        .map(|wordmark| img(wordmark).w(px(LOGO_WIDTH)).h(px(LOGO_HEIGHT))),
                ),
            )
        });
        let navigation = components::nav_bar::render(
            dark,
            Page::ALL.map(|page| {
                let label = page.label();
                div()
                    .id(label)
                    .cursor_pointer()
                    .child(components::navigation::render(
                        dark,
                        label,
                        self.history.current == page,
                    ))
                    .on_click(cx.listener(move |desktop, _, _, cx| {
                        desktop.navigate(|history| history.visit(page), cx);
                    }))
            }),
        );
        components::header::render(
            components::optional(clock),
            components::optional(brand),
            navigation,
        )
    }

    fn footer(&self, compact: bool, cx: &Context<Self>) -> impl IntoElement {
        let dark = cx.theme().is_dark();
        let text = if dark { LAVENDER } else { DEEP_PURPLE };
        let usage = (!compact).then(|| {
            self.resource_usage
                .as_ref()
                .map_or_else(|| ResourceUsage::default().labels(), ResourceUsage::labels)
        });
        let version = self.version.clone();
        components::footer::render(
            dark,
            Icon::new(IconName::Heart)
                .size(px(12.))
                .text_color(rgb(text)),
            &self.version,
            REPOSITORY,
            usage
                .as_ref()
                .map(|(system, app)| (system.as_str(), app.as_str())),
            move |action, _, window, cx| match action {
                "openSupport" => about::open_support(window, cx),
                "openRepository" => about::open_link(REPOSITORY, cx),
                "openAbout" => about::open_about(version.clone().into(), window, cx),
                _ => {}
            },
        )
    }

    fn shell(&self, window: &Window, cx: &Context<Self>) -> impl IntoElement {
        let min_footer_width = if cfg!(target_os = "linux") {
            980.
        } else {
            860.
        };
        let footer = DesktopSection::Footer
            .visible(cx)
            .then(|| self.footer(window.viewport_size().width < px(min_footer_width), cx));
        components::app_shell::render(
            self.header(cx),
            match self.history.current {
                Page::Home => self.home.clone().into_any_element(),
                Page::Providers => self.providers.clone().into_any_element(),
                Page::Logs => self.logs.clone().into_any_element(),
            },
            components::optional(footer),
        )
    }
}

fn toggle_section(action: &ToggleSection, window: &mut Window, cx: &mut App) {
    if let Err(error) = action.0.toggle(cx) {
        tracing::error!(%error, "Could not save desktop visibility");
        window.push_notification(
            Notification::error(format!("Could not save desktop visibility: {error}")),
            cx,
        );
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
                .inspect_err(
                    |error| tracing::warn!(%error, "Could not load the InterQuota wordmark"),
                )
                .ok();
        }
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
            .on_action(toggle_section)
            .on_action(|action: &SetOverviewOrder, _, cx| action.0.set_order(action.1, cx))
            .on_action(|action: &SetQuotaDisplay, _, cx| action.0.set_display(action.1, cx))
            .on_action(|action: &ToggleCardsExpanded, _, cx| action.0.toggle_cards_expanded(cx))
            .on_action(cx.listener(|desktop, _: &About, window, cx| {
                about::open_about(desktop.version.clone().into(), window, cx);
            }))
            .on_action(|_: &SupportDevelopment, window, cx| about::open_support(window, cx))
            .on_action(|_: &ToggleFullScreen, window, _| window.toggle_fullscreen())
            .on_action(cx.listener(Self::refresh_home_quotas))
            .on_action(|_: &ResetCustomOrder, window, cx| {
                if let Err(error) = Views::reset_order(cx) {
                    tracing::error!(%error, "Could not reset custom order");
                    window.push_notification(
                        Notification::error(format!("Could not reset custom order: {error}")),
                        cx,
                    );
                }
            })
            .on_action(|_: &ResetHomeColumns, window, cx| {
                if let Err(error) = Views::reset_home_columns(cx) {
                    tracing::error!(%error, "Could not reset Home columns");
                    window.push_notification(
                        Notification::error(format!("Could not reset Home columns: {error}")),
                        cx,
                    );
                }
            })
            .on_action(cx.listener(|desktop, _: &SendToTray, window, cx| {
                desktop.send_to_tray(window, cx);
            }))
            .on_action(|_: &Minimize, window, _| window.minimize_window());
        let root = [NavigationDirection::Back, NavigationDirection::Forward]
            .into_iter()
            .fold(root, |root, direction| {
                root.on_mouse_down(
                    MouseButton::Navigate(direction),
                    cx.listener(move |desktop, _, _, cx| {
                        desktop.navigate(|history| history.step(direction), cx);
                    }),
                )
            });
        #[cfg(not(target_os = "macos"))]
        let root = root.when(!window.is_fullscreen(), |root| {
            root.child(components::menu_bar::render(
                cx.theme().is_dark(),
                self.menu_bar.clone(),
            ))
        });
        root.child(self.shell(window, cx))
    }
}

fn version_label() -> String {
    let version = env!("CARGO_PKG_VERSION");
    // Keep the full footer and About dialog comparable across debug builds.
    #[cfg(debug_assertions)]
    if let Ok(revision) = std::env::var("INTERQUOTA_PARITY_REVISION") {
        return format!("v{version} ({revision})");
    }
    option_env!("INTERQUOTA_REVISION").map_or_else(
        || format!("v{version}"),
        |revision| format!("v{version} ({revision})"),
    )
}

#[derive(Default)]
struct ResourceUsage {
    system_used: u64,
    system_total: u64,
    system_cpu: Option<f32>,
    app_resident: Option<u64>,
    #[cfg(target_os = "linux")]
    app_memory_kib: Option<u64>,
    app_cpu: Option<f32>,
}

#[derive(Default)]
struct ResourceMonitor {
    system: Option<System>,
    #[cfg(target_os = "linux")]
    memory_failed: bool,
}

impl ResourceMonitor {
    fn sample(&mut self, pid: Pid) -> Option<ResourceUsage> {
        if self.system.is_none() {
            self.system = System::new_with_specifics(
                RefreshKind::nothing().with_cpu(CpuRefreshKind::nothing()),
            )
            .inspect_err(|error| tracing::warn!(%error, "Could not initialize resource monitoring"))
            .ok();
        }
        #[cfg(target_os = "linux")]
        let app_memory_kib = self.sample_app_memory();
        let system = self.system.as_mut()?;
        let has_previous_sample = system.process(pid).is_some();
        system.refresh_memory_specifics(MemoryRefreshKind::nothing().with_ram());
        system.refresh_cpu_usage();
        system.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[pid]),
            true,
            ProcessRefreshKind::nothing().with_cpu().with_memory(),
        );
        system.process(pid).map(|process| ResourceUsage {
            system_used: system.used_memory(),
            system_total: system.total_memory(),
            system_cpu: has_previous_sample.then(|| system.global_cpu_usage()),
            app_resident: Some(process.memory()),
            #[cfg(target_os = "linux")]
            app_memory_kib,
            app_cpu: has_previous_sample
                .then(|| machine_cpu_percent(process.cpu_usage(), system.cpus().len()))
                .flatten(),
        })
    }

    #[cfg(target_os = "linux")]
    fn sample_app_memory(&mut self) -> Option<u64> {
        // GNOME System Monitor's "Memory" is statm resident − shared, i.e. RssAnon.
        let value = fs::read_to_string("/proc/self/status")
            .and_then(|text| parse_rss_anon_kib(&text))
            .inspect_err(|error| {
                if !self.memory_failed {
                    tracing::warn!(%error, "Could not read app memory");
                }
            })
            .ok();
        self.memory_failed = value.is_none();
        value
    }
}

impl ResourceUsage {
    /// The system and app halves of the footer, shown after bold "System" and "App".
    fn labels(&self) -> (String, String) {
        const MIB: u64 = 1024 * 1024;
        const GIB: f64 = 1024. * 1024. * 1024.;
        let system_ram = self
            .system_used
            .to_f64()
            .zip(self.system_total.to_f64().filter(|&total| total > 0.))
            .map_or_else(
                || "…".into(),
                |(used, total)| format!("{:.1}/{:.1} GiB", used / GIB, total / GIB),
            );
        let percent =
            |value: Option<f32>| value.map_or_else(|| "…".into(), |value| format!("{value:.1}%"));
        let app_resident = self
            .app_resident
            .map_or_else(|| "…".into(), |bytes| format!("{} MiB", bytes / MIB));
        let app_ram = format!("RSS {app_resident}");
        #[cfg(target_os = "linux")]
        let app_ram = self.app_memory_kib.map_or_else(
            || format!("{app_ram} · Mem …"),
            |kib| format!("{app_ram} · Mem {} MiB", kib / 1024),
        );
        (
            format!("RAM {system_ram} · CPU {}", percent(self.system_cpu)),
            format!("{app_ram} · CPU {}", percent(self.app_cpu)),
        )
    }
}

#[cfg(target_os = "linux")]
fn parse_rss_anon_kib(text: &str) -> io::Result<u64> {
    text.lines()
        .find_map(|line| line.strip_prefix("RssAnon:"))
        .and_then(|value| value.trim().strip_suffix(" kB"))
        .and_then(|value| value.trim_end().parse().ok())
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "Missing or invalid RssAnon field",
            )
        })
}

fn machine_cpu_percent(process_cpu: f32, logical_cpus: usize) -> Option<f32> {
    // sysinfo counts one fully used logical CPU as 100%.
    logical_cpus
        .to_f32()
        .filter(|&count| count > 0.)
        .map(|count| process_cpu / count)
}

fn clock_label(zone: &TimeZone) -> String {
    datetime::format(Timestamp::now(), zone, "%-d %b %Y %H:%M:%S").replace(" Sep ", " Sept ")
}

#[cfg(test)]
mod tests {
    use super::{History, NavigationDirection, Page, ResourceUsage, machine_cpu_percent};

    #[test]
    fn footer_separates_system_usage_from_app_usage_and_normalizes_app_cpu() {
        let usage = ResourceUsage {
            system_used: 6 * 1024 * 1024 * 1024,
            system_total: 16 * 1024 * 1024 * 1024,
            system_cpu: Some(12.34),
            app_resident: Some(250 * 1024 * 1024),
            #[cfg(target_os = "linux")]
            app_memory_kib: Some(70 * 1024),
            app_cpu: machine_cpu_percent(150., 8),
        };
        let app_ram = if cfg!(target_os = "linux") {
            "RSS 250 MiB · Mem 70 MiB"
        } else {
            "RSS 250 MiB"
        };
        assert_eq!(
            usage.labels(),
            (
                "RAM 6.0/16.0 GiB · CPU 12.3%".into(),
                format!("{app_ram} · CPU 18.8%")
            )
        );
        assert_eq!(machine_cpu_percent(150., 0), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn reads_app_memory_from_rss_anon_in_kib() {
        assert_eq!(
            super::parse_rss_anon_kib("VmRSS: 305992 kB\nRssAnon:\t   72192 kB\nRssFile: 1 kB")
                .unwrap(),
            72_192
        );
        assert!(super::parse_rss_anon_kib("RssFile: 123000 kB").is_err());
        assert!(super::parse_rss_anon_kib("RssAnon: 72192 MB").is_err());
    }

    #[test]
    fn history_steps_back_and_forward_like_a_browser() {
        let mut history = History::new(Page::Home);
        assert!(!history.visit(Page::Home));
        assert!(!history.step(NavigationDirection::Back));
        assert!(history.visit(Page::Providers));
        assert!(history.visit(Page::Logs));
        assert!(history.step(NavigationDirection::Back));
        assert_eq!(history.current, Page::Providers);
        assert!(history.step(NavigationDirection::Forward));
        assert_eq!(history.current, Page::Logs);
        assert!(!history.step(NavigationDirection::Forward));
        history.step(NavigationDirection::Back);
        history.visit(Page::Home);
        assert!(!history.step(NavigationDirection::Forward));
        for _ in 0..History::LIMIT {
            history.visit(Page::Logs);
            history.visit(Page::Home);
        }
        assert_eq!(history.back.len(), History::LIMIT);
    }
}
