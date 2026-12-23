//! `SSH_ASKPASS` program: ssh runs lico itself to get the NAS password (`env` tells ssh to),
//! and lico answers with the decrypted password on its output (`answer`). The password is thus
//! never in arguments nor in the environment. Must not start anything else of lico.

use std::ffi::OsStr;
use std::path::Path;

use anyhow::{Context, Result, bail};
use storage::Secrets;
use storage::secrets::NAS_PASSWORD;

/// Set for lico started by ssh: the folder of the encrypted passwords.
pub const SECRETS_DIR: &str = "LICO_ASKPASS_SECRETS";

/// Environment making ssh ask the program `exe` (lico) for the password kept in `secrets`.
pub fn env(exe: &Path, secrets: &Secrets) -> Vec<(String, String)> {
    let text = |p: &Path| p.to_string_lossy().into_owned();
    vec![
        ("SSH_ASKPASS".into(), text(exe)),
        // Even without a graphical session, or started from a terminal (OpenSSH 8.4+).
        ("SSH_ASKPASS_REQUIRE".into(), "force".into()),
        (SECRETS_DIR.into(), text(secrets.dir())),
    ]
}

/// Answers the question ssh gave as first argument.
pub fn answer(secrets_dir: &OsStr) -> Result<()> {
    let question = std::env::args().nth(1).unwrap_or_default();
    if !asks_password(&question) {
        bail!("lico does not answer: {question}");
    }
    let password = Secrets::new(secrets_dir)
        .get(NAS_PASSWORD)?
        .context("no NAS password stored")?;
    println!("{password}");
    Ok(())
}

/// Whether ssh wants the account's password, not a key's passphrase, a PIN or a yes/no.
fn asks_password(question: &str) -> bool {
    let q = question.to_lowercase();
    ![
        "passphrase",
        "pin for",
        "yes/no",
        "one-time",
        "verification code",
    ]
    .iter()
    .any(|other| q.contains(other))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_answers_password_questions() {
        assert!(asks_password("lico@nas's password: "));
        assert!(asks_password("(lico@nas) Mot de passe : "));
        assert!(!asks_password("Enter passphrase for key '/k': "));
        assert!(!asks_password("Enter PIN for ED25519-SK key /k: "));
        assert!(!asks_password("(lico@nas) Verification code: "));
    }
}
