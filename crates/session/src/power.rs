//! `SystemdPower`: power actions through `systemctl` (logind decides if the user may do them;
//! on desktops the active local user can without a password).
//! Must not use KDE APIs.

use std::process::Command;

use lico_core::CoreError;
use lico_core::CoreResult;
use lico_core::services::{PowerAction, PowerControl};

/// Program used for power actions (standard on every systemd distro).
const SYSTEMCTL: &str = "systemctl";

/// Power control through `systemctl suspend|reboot|poweroff`.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemdPower;

/// `systemctl` verb of an action.
pub fn verb(action: PowerAction) -> &'static str {
    match action {
        PowerAction::Suspend => "suspend",
        PowerAction::Reboot => "reboot",
        PowerAction::PowerOff => "poweroff",
    }
}

impl PowerControl for SystemdPower {
    fn request(&self, action: PowerAction) -> CoreResult<()> {
        let verb = verb(action);
        tracing::info!(verb, "power action requested");
        let status = Command::new(SYSTEMCTL)
            .arg(verb)
            .status()
            .map_err(|e| CoreError::backend(format!("cannot run `{SYSTEMCTL} {verb}`"), e))?;
        if status.success() {
            Ok(())
        } else {
            Err(CoreError::backend(
                format!("`{SYSTEMCTL} {verb}` failed"),
                format!("exit status {status}"),
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verbs_match_systemctl() {
        assert_eq!(verb(PowerAction::Suspend), "suspend");
        assert_eq!(verb(PowerAction::Reboot), "reboot");
        assert_eq!(verb(PowerAction::PowerOff), "poweroff");
    }
}
