//! Manual test of the input layer: prints every event (actions, hot-plug, battery) until the
//! emergency exit (hold Select+Start 3 s) or Ctrl+C. Uses the real `config.toml` [input] section.
//! Run: `cargo run -p input --example pad_monitor`

use input::{InputEvent, InputService, NavAction};

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::new("info"))
        .init();
    let config = storage::Paths::from_env()
        .map(|paths| storage::config::load_or_init(&paths.config_file()).config)
        .unwrap_or_default();
    let (sender, events) = std::sync::mpsc::channel();
    let _service = InputService::start(&config.input, sender);
    println!("Press gamepad buttons (Guide too). Hold Select+Start 3 s to quit.");
    for event in events {
        println!("{event:?}");
        if let InputEvent::Action {
            action: NavAction::EmergencyExit,
            ..
        } = event
        {
            println!("Emergency exit received: bye.");
            return;
        }
    }
}
