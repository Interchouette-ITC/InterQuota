//! About and Support Development dialogs.

use std::{cell::RefCell, sync::Arc};

use gpui::{
    AnyView, App, ElementId, HighlightStyle, InteractiveText, IntoElement, ParentElement,
    RenderImage, SharedString, Styled, StyledText, UnderlineStyle, Window, div, img, prelude::*,
    px, svg,
};
use gpui_kit::component::{
    ActiveTheme, Icon, IconName, WindowExt,
    button::{Button, ButtonVariants},
    tooltip::Tooltip,
};

use crate::{branding, components};

pub const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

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
        let links = components::about_links::render(
            window.viewport_size().width < px(492.),
            Button::new("about-source")
                .outline()
                .icon(IconName::Github)
                .label("Source code")
                .tooltip(REPOSITORY)
                .cursor_pointer()
                .on_click(|_, _, cx| open_link(REPOSITORY, cx)),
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
            Button::new("about-interchouette")
                .outline()
                .tooltip(INTERCHOUETTE)
                .cursor_pointer()
                .child(owl(window))
                .child("Interchouette")
                .on_click(|_, _, cx| open_link(INTERCHOUETTE, cx)),
        );
        dialog
            .centered()
            .title("About InterQuota")
            .w(px(460.))
            .child(components::about_dialog::render(
                cx.theme().is_dark(),
                &version,
                linked_text(
                    "about-description",
                    "Native desktop app for reading coding-agent quotas and usage across \
                             providers. Development by Interchouette.",
                    &[("Interchouette", INTERCHOUETTE)],
                    cx,
                ),
                linked_text("about-stack", STACK, &[GPUI_KIT, GPUI], cx),
                acknowledgments(cx),
                links,
            ))
    });
}

/// Shows the project's funding options in the current window.
pub fn open_support(window: &mut Window, cx: &mut App) {
    window.open_dialog(cx, |dialog, window, cx| {
        let narrow = window.viewport_size().width < px(575.);
        let [coffee, paypal, revolut] = SUPPORT_LINKS.map(|(label, url, icon)| {
            div()
                .id(label)
                .when(!narrow, Styled::flex_1)
                .flex()
                .flex_col()
                .rounded(cx.theme().radius)
                .border_1()
                .border_color(cx.theme().border)
                .bg(cx.theme().secondary)
                .cursor_pointer()
                .hover(|card| card.border_color(cx.theme().primary))
                .tooltip(tooltip(url))
                .on_click(move |_, _, cx| open_link(url, cx))
                .child(components::support_card::render(
                    cx.theme().is_dark(),
                    label,
                    svg()
                        .data(icon)
                        .size(px(16.))
                        .text_color(cx.theme().primary),
                ))
        });
        let title = div()
            .flex()
            .items_center()
            .gap_2()
            .child(Icon::new(IconName::Heart).text_color(cx.theme().primary))
            .child("Support");
        dialog
            .centered()
            .title(title)
            .w(px(560.))
            .child(components::support_dialog::render(
                cx.theme().is_dark(),
                narrow,
                linked_text(
                    "support-author",
                    BUILT_BY,
                    &[("Interchouette", INTERCHOUETTE)],
                    cx,
                ),
                coffee,
                paypal,
                revolut,
            ))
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
    components::acknowledgments::render(
        linked_text(
            "about-icons",
            ICONS,
            &[
                ("Lobe Icons", "https://github.com/lobehub/lobe-icons"),
                ("Simple Icons", "https://simpleicons.org"),
            ],
            cx,
        ),
        linked_text(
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
        ),
    )
}
