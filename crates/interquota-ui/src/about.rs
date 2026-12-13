//! About and Support Development dialogs.

use std::{cell::RefCell, sync::Arc};

use gpui::{
    AnyView, App, ElementId, FontWeight, HighlightStyle, InteractiveText, IntoElement,
    ParentElement, RenderImage, SharedString, Styled, StyledText, UnderlineStyle, Window, div, img,
    prelude::*, px, svg,
};
use gpui_kit::component::{
    ActiveTheme, Icon, IconName, WindowExt,
    button::{Button, ButtonVariants},
    tooltip::Tooltip,
};

use crate::branding;

pub const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");
const LICENSE: &str = env!("CARGO_PKG_LICENSE");

const INTERCHOUETTE: &str = "https://interchouette.net";

const SUPPORT_LINKS: [(&str, &str, &[u8]); 3] = [
    (
        "Buy Me a Coffee",
        "https://buymeacoffee.com/interchouette",
        include_bytes!("../assets/support-icons/buymeacoffee.svg"),
    ),
    (
        "PayPal",
        "https://paypal.me/interchouette",
        include_bytes!("../assets/support-icons/paypal.svg"),
    ),
    (
        "Revolut",
        "https://revolut.me/interchouette",
        include_bytes!("../assets/support-icons/revolut.svg"),
    ),
];

const OWL: &[u8] = include_bytes!("../assets/brand/interchouette-owl.png");
const OWL_HEIGHT: f32 = 18.;
const OWL_ASPECT: f32 = 98. / 107.;

thread_local! {
    static OWL_CACHE: RefCell<Option<(u32, Arc<RenderImage>)>> = const { RefCell::new(None) };
}

/// The Interchouette owl, resampled once per display height.
fn owl(window: &Window) -> impl IntoElement {
    let scale = window.scale_factor();
    let height = (OWL_HEIGHT * scale).round();
    let width = (OWL_HEIGHT * OWL_ASPECT * scale).round();
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "small positive pixel sizes"
    )]
    let (width, height) = (width as u32, height as u32);
    let image = OWL_CACHE.with_borrow_mut(|cache| {
        if let Some((cached, image)) = cache.as_ref()
            && *cached == height
        {
            return Some(image.clone());
        }
        let image = branding::resized(OWL, width, height)
            .inspect_err(|error| eprintln!("Could not load the Interchouette owl: {error}"))
            .ok()?;
        *cache = Some((height, image.clone()));
        Some(image)
    });
    #[allow(clippy::cast_precision_loss, reason = "small pixel sizes")]
    let size = (px(width as f32 / scale), px(height as f32 / scale));
    div().w(size.0).h(size.1).when_some(image, |owl, image| {
        owl.child(img(image).w(size.0).h(size.1))
    })
}

/// A hover label for links and buttons.
pub fn tooltip(text: &'static str) -> impl Fn(&mut Window, &mut App) -> AnyView {
    move |window, cx| Tooltip::new(text).build(window, cx)
}

const BUILT_BY: &str = "InterQuota is built independently by Interchouette. It is open source and \
                        not VC-funded. Ongoing work has real costs:";
const STACK: &str = "Desktop UI: GPUI + GPUI Kit";
const ICONS: &str = "Thanks to Lobe Icons and Simple Icons. ♡";
const LIBRARIES: &str = "Built with GPUI, GPUI Kit, Tokio, ksni, x11rb, jiff, and sysinfo.";

const GPUI: (&str, &str) = ("GPUI", "https://www.gpui.rs");
const GPUI_KIT: (&str, &str) = ("GPUI Kit", "https://gpui-kit.com");

/// Opens a link in the default browser without the browser's startup output reaching
/// the app logs.
pub fn open_link(url: &str, cx: &App) {
    #[cfg(target_os = "linux")]
    {
        use std::process::{Command, Stdio};

        match Command::new("xdg-open")
            .arg(url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(mut child) => {
                std::thread::spawn(move || child.wait());
                return;
            }
            Err(error) => eprintln!("Could not run xdg-open: {error}"),
        }
    }
    cx.open_url(url);
}

/// Shows build information, acknowledgments and project links.
pub fn open_about(version: SharedString, window: &mut Window, cx: &mut App) {
    window.open_dialog(cx, move |dialog, window, cx| {
        let build_mode = if cfg!(debug_assertions) {
            "Development"
        } else {
            "Release"
        };
        let platform = format!("{} {}", std::env::consts::OS, std::env::consts::ARCH);
        let narrow = window.viewport_size().width < px(492.);
        let dialog = dialog.centered().title("About InterQuota").w(px(460.));
        dialog.child(
            div()
                .flex()
                .flex_col()
                .gap_4()
                .text_sm()
                .child(
                    section()
                        .child(
                            div()
                                .text_base()
                                .font_weight(FontWeight::BOLD)
                                .child("InterQuota"),
                        )
                        .child(linked_text(
                            "about-description",
                            "Native desktop app for reading coding-agent quotas and usage across \
                             providers. Development by Interchouette.",
                            &[("Interchouette", INTERCHOUETTE)],
                            cx,
                        )),
                )
                .child(
                    section()
                        .child(row("Version", version.clone(), cx))
                        .child(row("Build mode", build_mode.into(), cx))
                        .child(row("Platform", platform.into(), cx))
                        .child(row("License", LICENSE.into(), cx)),
                )
                .child(
                    section()
                        .child(heading("Technical stack"))
                        .child(linked_text("about-stack", STACK, &[GPUI_KIT, GPUI], cx))
                        .child("Core: Rust provider readers and shared services")
                        .child("Interfaces: desktop app, CLI, and MCP server"),
                )
                .child(acknowledgments(cx))
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .when(narrow, |links| links.flex_col().gap_2())
                        .child(
                            Button::new("about-source")
                                .outline()
                                .icon(IconName::Github)
                                .label("Source code")
                                .tooltip(REPOSITORY)
                                .cursor_pointer()
                                .on_click(|_, _, cx| open_link(REPOSITORY, cx)),
                        )
                        .child(
                            Button::new("about-support")
                                .primary()
                                .icon(IconName::Heart)
                                .label("Support dev")
                                .tooltip("Support development")
                                .cursor_pointer()
                                .on_click(|_, window, cx| {
                                    window.close_dialog(cx);
                                    open_support(window, cx);
                                }),
                        )
                        .child(
                            Button::new("about-interchouette")
                                .outline()
                                .tooltip(INTERCHOUETTE)
                                .cursor_pointer()
                                .child(owl(window))
                                .child("Interchouette")
                                .on_click(|_, _, cx| open_link(INTERCHOUETTE, cx)),
                        ),
                ),
        )
    });
}

/// Shows the project's funding options in the current window.
pub fn open_support(window: &mut Window, cx: &mut App) {
    window.open_dialog(cx, |dialog, window, cx| {
        let narrow = window.viewport_size().width < px(575.);
        let cards = SUPPORT_LINKS.iter().map(|&(label, url, icon)| {
            div()
                .id(label)
                .when(!narrow, Styled::flex_1)
                .flex()
                .flex_col()
                .gap_1()
                .p_3()
                .rounded(cx.theme().radius)
                .border_1()
                .border_color(cx.theme().border)
                .bg(cx.theme().secondary)
                .cursor_pointer()
                .hover(|card| card.border_color(cx.theme().primary))
                .tooltip(tooltip(url))
                .on_click(move |_, _, cx| open_link(url, cx))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            svg()
                                .data(icon)
                                .size(px(16.))
                                .text_color(cx.theme().primary),
                        )
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(label)),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child("Open in browser"),
                )
        });
        let title = div()
            .flex()
            .items_center()
            .gap_2()
            .child(Icon::new(IconName::Heart).text_color(cx.theme().primary))
            .child("Support");
        dialog.centered().title(title).w(px(560.)).child(
            div()
                .flex()
                .flex_col()
                .gap_4()
                .text_sm()
                .child(
                    section()
                        .child(heading("Why support InterQuota?"))
                        .child(linked_text(
                            "support-author",
                            BUILT_BY,
                            &[("Interchouette", INTERCHOUETTE)],
                            cx,
                        ))
                        .child(bullet(
                            "Provider integrations (maintenance, testing, API changes)",
                        ))
                        .child(bullet("Builds, signing, and releases for five platforms"))
                        .child(bullet(
                            "Continued product development (desktop app, CLI, MCP server)",
                        ))
                        .child(muted(
                            "Backing development keeps the tool maintained and speeds the \
                             roadmap. Support is entirely optional: the app stays fully usable without it.",
                            cx,
                        )),
                )
                .child(
                    section()
                        .child(heading("Support now"))
                        .child(muted(
                            "One-time or recurring contributions while the project is in active development.",
                            cx,
                        ))
                        .child(div().flex().gap_3().pt_1().when(narrow, Styled::flex_col).children(cards)),
                ),
        )
    });
}

/// Muted text whose `links` labels open their URL when clicked.
fn linked_text(
    id: impl Into<ElementId>,
    text: &'static str,
    links: &[(&'static str, &'static str)],
    cx: &App,
) -> impl IntoElement {
    let primary = cx.theme().primary;
    let style = HighlightStyle {
        color: Some(primary),
        underline: Some(UnderlineStyle {
            thickness: px(1.),
            color: Some(primary),
            wavy: false,
        }),
        ..HighlightStyle::default()
    };
    let mut targets: Vec<_> = links
        .iter()
        .filter_map(|&(label, url)| {
            text.find(label)
                .map(|start| (start..start + label.len(), url))
        })
        .collect();
    targets.sort_by_key(|(range, _)| range.start);
    let ranges: Vec<_> = targets.iter().map(|(range, _)| range.clone()).collect();
    let urls: Arc<[&str]> = targets.iter().map(|&(_, url)| url).collect();
    let tooltip_targets: Arc<[_]> = targets.iter().cloned().collect();
    let styled =
        StyledText::new(text).with_highlights(ranges.iter().map(|range| (range.clone(), style)));
    div().text_color(cx.theme().muted_foreground).child(
        InteractiveText::new(id, styled)
            .on_click(ranges, move |index, _, cx| open_link(urls[index], cx))
            // The tooltip callback receives the hovered character index, not a link index.
            .tooltip(move |offset, window, cx| {
                tooltip_targets
                    .iter()
                    .find(|(range, _)| range.contains(&offset))
                    .map(|&(_, url)| Tooltip::new(url).build(window, cx))
            }),
    )
}

fn acknowledgments(cx: &App) -> impl IntoElement {
    section()
        .child(heading("Open source acknowledgments"))
        .child(linked_text(
            "about-icons",
            ICONS,
            &[
                ("Lobe Icons", "https://github.com/lobehub/lobe-icons"),
                ("Simple Icons", "https://simpleicons.org"),
            ],
            cx,
        ))
        .child(linked_text(
            "about-libraries",
            LIBRARIES,
            &[
                GPUI_KIT,
                GPUI,
                ("Tokio", "https://tokio.rs"),
                ("ksni", "https://github.com/iovxw/ksni"),
                ("x11rb", "https://github.com/psychon/x11rb"),
                ("jiff", "https://github.com/BurntSushi/jiff"),
                ("sysinfo", "https://github.com/GuillaumeGomez/sysinfo"),
            ],
            cx,
        ))
}

fn section() -> gpui::Div {
    div().flex().flex_col().gap_1p5()
}

fn heading(text: &'static str) -> impl IntoElement {
    div().font_weight(FontWeight::SEMIBOLD).child(text)
}

fn muted(text: &'static str, cx: &App) -> impl IntoElement {
    div().text_color(cx.theme().muted_foreground).child(text)
}

fn bullet(text: &'static str) -> impl IntoElement {
    div()
        .flex()
        .gap_2()
        .pl_1()
        .child("•")
        .child(div().flex_1().min_w_0().child(text))
}

fn row(key: &'static str, value: SharedString, cx: &App) -> impl IntoElement {
    div()
        .flex()
        .justify_between()
        .gap_4()
        .child(div().text_color(cx.theme().muted_foreground).child(key))
        .child(div().font_weight(FontWeight::SEMIBOLD).child(value))
}
