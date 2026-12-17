//! About and Support Development dialogs.

use std::{cell::RefCell, sync::Arc};

use gpui::{
    App, ClipboardItem, ElementId, HighlightStyle, InteractiveText, IntoElement, ParentElement,
    RenderImage, SharedString, Styled, StyledText, UnderlineStyle, Window, img, px, size, svg,
};
use gpui_kit::component::{
    ActiveTheme, Icon, IconName, Sizable, WindowExt,
    button::{Button, ButtonVariants},
    tooltip::Tooltip,
};

use crate::{branding, components};

/// `GitHub` repository URL shown in About.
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
    let device = size(px(OWL_HEIGHT * OWL_ASPECT), px(OWL_HEIGHT)).to_device_pixels(scale);
    let width = u32::try_from(device.width.0).unwrap_or_default();
    let height = u32::try_from(device.height.0).unwrap_or_default();
    let image = OWL_CACHE.with_borrow_mut(|cache| {
        if let Some((cached, image)) = cache.as_ref()
            && *cached == height
        {
            return Some(image.clone());
        }
        let image = branding::resized(OWL, width, height)
            .inspect_err(|error| tracing::warn!(%error, "Could not load the Interchouette owl"))
            .ok()?;
        *cache = Some((height, image.clone()));
        Some(image)
    });
    // Whole device pixels keep the resampled bitmap sharp.
    let logical = device.to_pixels(scale);
    components::owl_frame::render(
        f32::from(logical.width),
        f32::from(logical.height),
        image.map(|image| img(image).w(logical.width).h(logical.height)),
    )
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
            Err(error) => tracing::warn!(%error, "Could not run xdg-open"),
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

/// Copies a link so it can be opened in a browser of the user's choice.
fn copy_link_button(id: &'static str, url: &'static str) -> Button {
    Button::new(SharedString::from(format!("copy-{id}")))
        .ghost()
        .small()
        .icon(IconName::Copy)
        .label("Copy link")
        .tooltip(url)
        .on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(url.to_owned())))
}

/// Shows the project's funding options in the current window.
pub fn open_support(window: &mut Window, cx: &mut App) {
    window.open_dialog(cx, |dialog, window, cx| {
        let narrow = window.viewport_size().width < px(575.);
        let [coffee, paypal, revolut] = SUPPORT_LINKS.map(|(label, url, icon)| {
            let card = components::support_card::render(
                cx.theme().is_dark(),
                label,
                url,
                svg()
                    .data(icon)
                    .size(px(16.))
                    .text_color(cx.theme().primary),
                Icon::new(IconName::ExternalLink).size(px(12.)),
                move |cx| open_link(url, cx),
            );
            components::support_option::render(narrow, card, copy_link_button(label, url))
        });
        let title = components::dialog_title::render(
            Icon::new(IconName::Heart).text_color(cx.theme().primary),
            "Support",
        );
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
    components::muted_text::render(
        cx.theme().is_dark(),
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
