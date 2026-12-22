//! `/etc/sddm.conf` as SDDM reads it: after every file of `/etc/sddm.conf.d/`, so an autologin
//! set there wins over lico's one-shot one. Only looks for that conflict; never writes.

/// Keys of lico's drop-in (`lico-session-helper`): any of them set again later breaks the switch.
const KEYS: [&str; 3] = ["User", "Session", "Relogin"];

/// First `[Autologin]` key of `conf` (content of `/etc/sddm.conf`) that overrides lico's
/// autologin. An empty value counts: SDDM takes it as "no autologin".
pub fn autologin_override(conf: &str) -> Option<&'static str> {
    let mut in_autologin = false;
    for line in conf.lines() {
        let line = line.split('#').next().unwrap_or_default().trim();
        if let Some(section) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            in_autologin = section.trim() == "Autologin";
        } else if in_autologin && let Some((key, _)) = line.split_once('=') {
            let found = KEYS.into_iter().find(|k| *k == key.trim());
            if found.is_some() {
                return found;
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn autologin_keys_are_found_even_when_empty() {
        let conf = "[Theme]\nCurrent=breeze\n\n[Autologin]\nUser=me\nSession=plasma\n";
        assert_eq!(autologin_override(conf), Some("User"));
        assert_eq!(autologin_override("[Autologin]\nSession="), Some("Session"));
        assert_eq!(
            autologin_override(" [Autologin] # x\n Relogin = false"),
            Some("Relogin")
        );
    }

    #[test]
    fn other_settings_do_not_conflict() {
        for conf in [
            "",
            "[Autologin]\n",
            "[Autologin]\n#User=me\n",
            "[Autologin]\n[Users]\nUser=me\n",
            "[General]\nSession=x\n",
        ] {
            assert_eq!(autologin_override(conf), None, "{conf:?}");
        }
    }
}
