//! Component gallery: `cargo run -p ui-kit --example gallery [-- <lang> [--focus N] [--dialog] [--desktop]]`.
//! Default language `fr`. The flags show a given state directly (handy for screenshots).

// Generated code: not subject to the workspace lints.
#[allow(clippy::all, clippy::unwrap_used, clippy::expect_used)]
mod generated {
    slint::include_modules!();
}
use generated::Gallery;
use slint::ComponentHandle;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let gallery = Gallery::new()?;
    let mut lang = "fr".to_owned();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--focus" => gallery.set_current(args.next().and_then(|n| n.parse().ok()).unwrap_or(0)),
            "--dialog" => gallery.set_dialog_open(true),
            "--desktop" => gallery.invoke_set_console(false),
            other => lang = other.to_owned(),
        }
    }
    if let Err(err) = ui_kit::select_language(&lang) {
        eprintln!("{err}");
    }
    gallery.run()?;
    Ok(())
}
