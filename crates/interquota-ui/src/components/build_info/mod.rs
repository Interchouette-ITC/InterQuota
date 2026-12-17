use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/build_info_view.rs"));

/// Renders this component.
pub fn render(dark: bool, version: &str) -> gpui::AnyElement {
    let build = if cfg!(debug_assertions) {
        "Development"
    } else {
        "Release"
    };
    let platform = format!("{} {}", std::env::consts::OS, std::env::consts::ARCH);
    let row = |key, value| super::slot(super::information_row::render(dark, key, value));
    build_info_view(
        &super::host([]),
        row("Version", version),
        row("Build mode", build),
        row("Platform", &platform),
        row("License", env!("CARGO_PKG_LICENSE")),
    )
    .into_any_element()
}
