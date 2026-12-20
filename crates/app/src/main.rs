//! Binary `lico`: entry point. Parses the CLI, initialises logging and wires services together.
//! Must not contain business logic: it only assembles crates.

mod cli;
mod logging;
mod startup;

use anyhow::Result;
use clap::Parser;

fn main() -> Result<()> {
    let cli = cli::Cli::parse();
    logging::init(cli.log_level.as_deref())?;
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        mode = ?cli.mode,
        windowed = cli.windowed,
        "lico starting"
    );
    let _startup = startup::load(cli.mode)?;
    // UI and services are wired in later roadmap steps.
    Ok(())
}
