//! Settings of the login screens as they read them: their main file comes after the files of its
//! `.d` folder, so an autologin set there wins over lico's one-shot one (D054). Only looks for
//! what would break the switch; never writes.

/// Keys of lico's drop-in (`lico-session-helper`): any of them set again later breaks the switch.
const SDDM_KEYS: [&str; 3] = ["User", "Session", "Relogin"];

/// `key=value` lines of the sections accepted by `section`, comments left out.
fn keys(conf: &str, section: impl Fn(&str) -> bool) -> impl Iterator<Item = &str> {
    let mut inside = false;
    conf.lines().filter_map(move |line| {
        let line = line.split('#').next().unwrap_or_default().trim();
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            inside = section(name.trim());
            return None;
        }
        let (key, _) = line.split_once('=')?;
        inside.then(|| key.trim())
    })
}

/// First `[Autologin]` key of SDDM's or Plasma Login Manager's main file that overrides lico's.
/// An empty value counts: it means "no autologin".
pub fn sddm_autologin(conf: &str) -> Option<String> {
    keys(conf, |s| s == "Autologin")
        .find(|k| SDDM_KEYS.contains(k))
        .map(|k| format!("{k} in [Autologin]"))
}

/// First autologin key of `/etc/lightdm/lightdm.conf`, even empty.
pub fn lightdm_autologin(conf: &str) -> Option<String> {
    keys(conf, |s| s.starts_with("Seat"))
        .find(|k| k.starts_with("autologin-"))
        .map(str::to_owned)
}

/// Group a PAM file asks for (`pam_succeed_if.so user ingroup autologin`).
pub fn required_group(pam: &str) -> Option<&str> {
    pam.lines()
        .map(|l| l.split('#').next().unwrap_or_default())
        .filter(|l| l.contains("pam_succeed_if"))
        .find_map(|l| l.split_once(" ingroup ")?.1.split_whitespace().next())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn autologin_keys_are_found_even_when_empty() {
        let found = |conf: &str| sddm_autologin(conf).map(|k| k.replace(" in [Autologin]", ""));
        let conf = "[Theme]\nCurrent=breeze\n\n[Autologin]\nUser=me\nSession=plasma\n";
        assert_eq!(found(conf).as_deref(), Some("User"));
        assert_eq!(found("[Autologin]\nSession=").as_deref(), Some("Session"));
        assert_eq!(
            found(" [Autologin] # x\n Relogin = false").as_deref(),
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
            assert_eq!(sddm_autologin(conf), None, "{conf:?}");
        }
    }

    #[test]
    fn lightdm_keys_count_only_when_set() {
        let set = "[LightDM]\nrun-directory=/run/lightdm\n[Seat:*]\nautologin-user=me\n";
        assert_eq!(lightdm_autologin(set).as_deref(), Some("autologin-user"));
        let unset = "[Seat:*]\n#autologin-user=\nsession-wrapper=/etc/lightdm/Xsession\n";
        assert_eq!(lightdm_autologin(unset), None);
    }

    #[test]
    fn group_of_the_pam_file() {
        let arch = "auth [success=1 default=ignore]  pam_succeed_if.so user ingroup autologin\n";
        assert_eq!(required_group(arch), Some("autologin"));
        let debian = "auth required pam_succeed_if.so user != root quiet_success\n";
        assert_eq!(required_group(debian), None);
    }
}
