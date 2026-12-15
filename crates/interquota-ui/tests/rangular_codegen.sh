#!/usr/bin/env bash
# Run from the workspace root. Compile synthetic views through the real build
# script and lint the emitted Rust without adding fixtures to the shipped UI.
set -euo pipefail

export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
mkdir -p "$CARGO_TARGET_DIR"
export CARGO_TARGET_DIR="$(realpath "$CARGO_TARGET_DIR")"
work=$(mktemp -d "$CARGO_TARGET_DIR/rangular-codegen.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
cp -R Cargo.toml Cargo.lock crates "$work/"
ln -s "$PWD/assets" "$work/assets"
ui="$work/crates/interquota-ui"
test_file="$ui/tests/generated_views.rs"

fixture() {
    local name=$1
    local dir="$ui/src/components/$name"
    mkdir "$dir"
    cat > "$dir/$name.html"
    cat >> "$test_file" <<EOF
#[allow(dead_code)]
mod $name {
    use gpui::prelude::*;
    include!(concat!(env!("OUT_DIR"), "/rangular/${name}_view.rs"));
}
EOF
}

slots() {
    local name=$1
    shift
    {
        echo '<div>'
        printf '<rg-content select="%s"></rg-content>\n' "$@"
        echo '</div>'
    } | fixture "$name"
}

slots numeric 123 234 345
slots six_slots a b c d e f
slots seven_slots a b c d e f g
fixture reserved <<'HTML'
<div>
  <rg-content select="type"></rg-content>
  <rg-content select="children"></rg-content>
  <rg-content></rg-content>
</div>
HTML
fixture repeated <<'HTML'
<div>@for (item of items; track item) {
  <rg-content select="foo-bar"></rg-content>
  <rg-content select="foo_bar"></rg-content>
}</div>
HTML
fixture measurements <<'HTML'
<div [style.width]="width" [style.min-width]="min" [style.max-height]="max"
     [style.color]="color" [title]="hint" (click)="open()">
  <div [style.width.%]="remaining" [style.height.rem]="height"></div>
</div>
HTML
fixture placeholder <<'HTML'
<input [value]="text" [placeholder]="hint" (input)="onInput($event)" />
HTML

cargo clippy --locked --manifest-path "$work/Cargo.toml" -p interquota-ui \
    --test generated_views -- -D warnings -D clippy::all -D clippy::pedantic -D clippy::nursery
