//! Logging setup with `tracing`: builds the log filter and installs the global subscriber.
//! Filter priority: `--log-level` > `$RUST_LOG` > `info`. Must be called once, at startup.

use anyhow::{Context, Result};
use tracing_subscriber::EnvFilter;

/// Filter used when neither `--log-level` nor `$RUST_LOG` is given.
const DEFAULT_FILTER: &str = "info";

/// Builds the log filter from the CLI value, then the environment, then the default.
pub fn build_filter(cli_level: Option<&str>, env_level: Option<&str>) -> Result<EnvFilter> {
    let directives = cli_level
        .or(env_level.filter(|value| !value.trim().is_empty()))
        .unwrap_or(DEFAULT_FILTER);
    EnvFilter::try_new(directives).with_context(|| format!("invalid log filter `{directives}`"))
}

/// Installs the global `tracing` subscriber writing to stderr.
pub fn init(cli_level: Option<&str>) -> Result<()> {
    let env_level = std::env::var(EnvFilter::DEFAULT_ENV).ok();
    let filter = build_filter(cli_level, env_level.as_deref())?;
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .try_init()
        .map_err(|err| anyhow::anyhow!("cannot install logger: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_level_wins_over_env() {
        let filter = build_filter(Some("debug"), Some("warn")).unwrap();
        assert_eq!(filter.to_string(), "debug");
    }

    #[test]
    fn env_used_when_no_cli_level() {
        let filter = build_filter(None, Some("warn")).unwrap();
        assert_eq!(filter.to_string(), "warn");
    }

    #[test]
    fn default_when_nothing_given() {
        let filter = build_filter(None, Some("  ")).unwrap();
        assert_eq!(filter.to_string(), DEFAULT_FILTER);
    }

    #[test]
    fn invalid_filter_is_an_error() {
        assert!(build_filter(Some("lico=notalevel"), None).is_err());
    }
}
