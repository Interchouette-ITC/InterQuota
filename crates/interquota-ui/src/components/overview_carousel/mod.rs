use gpui::prelude::*;

include!(concat!(
    env!("OUT_DIR"),
    "/rangular/overview_carousel_view.rs"
));

/// One page of gauges between the page arrows, shown when `paged`; `padding`
/// empty places keep a partial last page aligned.
pub fn render(
    paged: bool,
    previous: impl IntoElement,
    gauges: impl IntoIterator<Item = impl IntoElement>,
    padding: usize,
    next: impl IntoElement,
) -> gpui::AnyElement {
    let (gauges, gauge) = super::each(gauges);
    let padding =
        rangular::host::Value::List((0..padding).map(|index| index.to_string().into()).collect());
    overview_carousel_view(
        &super::host([
            ("paged", paged.into()),
            ("gauges", gauges),
            ("padding", padding),
        ]),
        super::slot(previous),
        gauge,
        super::slot(next),
    )
    .into_any_element()
}
