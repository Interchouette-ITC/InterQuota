use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let output = Command::new("git").args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?;
    Some(text.trim().to_owned())
}

fn main() {
    // The GPUI backend embeds styles in Rust and ignores the CSS output path.
    rangular_build::build(
        rangular_build::Config::new("src/components", "components.css")
            .backend(rangular_build::Backend::Gpui),
    );

    // Resolve Git paths so worktrees and ordinary checkouts both work.
    for path in ["HEAD", "packed-refs"] {
        watch_git_path(path);
    }
    if let Some(head) = git(&["symbolic-ref", "-q", "HEAD"]) {
        watch_git_path(&head);
    }
    if let Some(revision) = git(&["rev-parse", "--short", "HEAD"]) {
        println!("cargo:rustc-env=INTERQUOTA_REVISION={revision}");
    }
}

fn watch_git_path(path: &str) {
    if let Some(path) = git(&["rev-parse", "--git-path", path])
        && std::path::Path::new(&path).exists()
    {
        println!("cargo:rerun-if-changed={path}");
    }
}
