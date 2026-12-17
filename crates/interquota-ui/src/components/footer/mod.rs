use gpui::prelude::*;
use rangular::host::Value;

include!(concat!(env!("OUT_DIR"), "/rangular/footer_view.rs"));

/// The status strip; `usage` is the system and app RAM/CPU, `None` when compact.
/// `action` receives `openSupport`, `openRepository` and `openAbout`.
pub fn render(
    dark: bool,
    heart: impl IntoElement,
    version: &str,
    repository: &str,
    usage: Option<(&str, &str)>,
    action: impl Fn(&str, &[Value], &mut gpui::Window, &mut gpui::App) + 'static,
) -> gpui::AnyElement {
    let host = super::host([
        ("dark", dark.into()),
        ("product", "InterQuota · ".into()),
        ("version", version.into()),
        ("repository", repository.into()),
        ("separator", " · ".into()),
        ("hasUsage", usage.is_some().into()),
        ("system", usage.map_or("", |(system, _)| system).into()),
        ("app", usage.map_or("", |(_, app)| app).into()),
    ]);
    rangular::gpui::on_action(&host, action);
    footer_view(&host, super::slot(heart)).into_any_element()
}
