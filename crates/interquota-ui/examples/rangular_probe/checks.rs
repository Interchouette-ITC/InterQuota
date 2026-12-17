//! Consumer checks for the Rangular GPUI API used by `InterQuota`.
use gpui::{IntoElement, ParentElement, div};
use rangular::{
    aot::{StyleLength, compile_named_gpui_with_styles, parse_style_length},
    css::compile_scss_to_gpui,
    gpui::once_slot,
    parser::{Attr, Node, parse},
};

#[test]
fn native_controls_project_into_the_apps_gpui_runtime() {
    let project = once_slot(div().child("Import local"));
    let child: gpui::AnyElement = project("", 0, "");
    let _row = div().child(child).into_any_element();
}

#[test]
fn unsupported_lengths_are_distinct_from_an_empty_meter() {
    assert_eq!(parse_style_length("35invalid"), None);
    assert_eq!(parse_style_length("0"), Some(StyleLength::Px(0.)));
    assert_eq!(parse_style_length("50%"), Some(StyleLength::Relative(0.5)));
    assert_eq!(parse_style_length("1.5em"), Some(StyleLength::Px(24.)));
    assert_eq!(parse_style_length("2rem"), Some(StyleLength::Px(32.)));
}

#[test]
fn dotted_bindings_preserve_subsequent_attributes() {
    for binding in ["style.width", "style.width.%", "style.height.px", "foo.bar"] {
        let html = format!(r#"<div [{binding}]="percent" id="meter" [class.dark]="on"></div>"#);
        let parsed = parse(&html, "meter.html");
        assert_eq!(parsed.ok(), binding != "foo.bar", "{binding}");
        let Some(Node::Element(el)) = parsed.template.nodes.first() else {
            panic!("lost meter after {binding}");
        };
        assert!(el.attrs.iter().any(|a| matches!(a,
            Attr::Static {name, value: Some(value), ..} if name == "id" && value == "meter"
        )));
        assert!(
            el.attrs
                .iter()
                .any(|a| matches!(a, Attr::Class {name, ..} if name == "dark"))
        );
    }
}

#[test]
fn supported_bindings_and_edge_color_reach_gpui() {
    let sheet = compile_scss_to_gpui(":host { border-bottom: 1px solid #123456; }");
    let view = compile_named_gpui_with_styles(
        r#"<div [title]="hint" [style.width]="width" [style.color]="color"></div>"#,
        "bindings.html",
        "bindings_view",
        Some(&sheet),
    );
    assert!(view.ok(), "{:?}", view.issues);
    let code = view.code.replace(' ', "");
    for builder in [
        ".tooltip",
        ".w(",
        ".text_color",
        ".border_b_1",
        ".border_color",
    ] {
        assert!(code.contains(builder), "missing {builder} in {}", view.code);
    }
}
