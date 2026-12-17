//! Small standalone reproductions for Rangular's GPUI backend.
//! Print diagnostics and emitted builders so a new dev revision can be compared
//! without making today's compiler limitations requirements of the test suite.

// Run manually with cargo test -p interquota-ui --example rangular_probe.
#[cfg(test)]
#[path = "rangular_probe/checks.rs"]
mod checks;

use rangular::{aot::compile_named_gpui_with_styles, css::compile_scss_to_gpui};

fn main() {
    for rule in [
        "flex: 1",
        "flex: none",
        "gap: 0 12px",
        "overflow-y: scroll",
        "white-space: nowrap; text-overflow: ellipsis",
        "border-bottom: 1px solid #123456",
        "background: linear-gradient(105deg, #160430, #54267a)",
    ] {
        probe("<div></div>", &format!(":host {{ {rule}; }}"));
    }
    probe(
        "<div class=\"link\"></div>",
        ".link:hover { color: #ff0000; }",
    );
    for template in [
        "<div>@if (show) { Hello } @else { Bye }</div>",
        "<div>@if (show) { <span>Hello</span> }</div>",
        "<input type=\"password\" />",
        "<div [title]=\"hint\" (click)=\"open()\">Open</div>",
        "<div>@for (item of items; track item) { <rg-content></rg-content> }</div>",
        "<ng-template #card><span>{{ title }}</span></ng-template><div [ngTemplateOutlet]=\"card\"></div>",
    ] {
        probe(template, "");
    }
}

fn probe(template: &str, scss: &str) {
    println!("\n{template} {scss}");
    let sheet = compile_scss_to_gpui(scss);
    if !sheet.ok() {
        println!("{:?}", sheet.issues);
        return;
    }
    let view = compile_named_gpui_with_styles(template, "probe.html", "probe", Some(&sheet));
    if view.ok() {
        println!("{}", view.code);
    } else {
        println!("{:?}", view.issues);
    }
}
