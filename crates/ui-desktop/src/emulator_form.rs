//! Emulator profile editor logic: form fields <-> `EmulatorProfile`, validation, new profile
//! ids. Pure: the shell feeds it the existing ids. Fields the form does not show (working
//! folder) are kept from the edited profile.

use lico_core::model::{EmulatorProfile, ProfileCommand, join_args, parse_env, split_args, text};

/// Editor fields, as typed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EmulatorForm {
    pub name: String,
    pub platform: String,
    pub enabled: bool,
    /// Run through Flatpak (`flatpak_id`) instead of `program`.
    pub use_flatpak: bool,
    pub program: String,
    pub flatpak_id: String,
    pub args: String,
    /// `sfc, smc` (dots and commas allowed).
    pub extensions: String,
    pub roms_dir: String,
    /// `core=snes9x_libretro other="a b"`.
    pub vars: String,
    pub env: String,
    /// Save folders, shell-like list.
    pub save_paths: String,
    /// BIOS/firmware folder (optional).
    pub bios_dir: String,
}

/// Why the form cannot be saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormError {
    NoName,
    NoProgram,
    NoFlatpak,
    NoExtensions,
    NoRomsDir,
    /// The arguments never mention the ROM.
    NoRom,
    BadArgs(String),
    BadVars(String),
    BadEnv(String),
    BadSavePaths(String),
    /// Rejected by the profile rules (detail in English).
    Invalid(String),
}

impl EmulatorForm {
    /// Fields showing `profile`.
    pub fn from_profile(profile: &EmulatorProfile) -> Self {
        let c = &profile.command;
        let pairs = |map: &std::collections::BTreeMap<String, String>| {
            let items: Vec<String> = map.iter().map(|(k, v)| format!("{k}={v}")).collect();
            join_args(&items)
        };
        Self {
            name: profile.name.clone(),
            platform: profile.platform.clone(),
            enabled: profile.enabled,
            use_flatpak: profile.flatpak().is_some(),
            program: c.program.clone(),
            flatpak_id: c.flatpak.clone().unwrap_or_default(),
            args: join_args(&c.args),
            extensions: profile.extensions.join(", "),
            roms_dir: profile.roms_dir.clone().unwrap_or_default(),
            vars: pairs(&profile.vars),
            env: pairs(&c.env),
            save_paths: join_args(&profile.save_paths),
            bios_dir: profile.bios_dir.clone().unwrap_or_default(),
        }
    }

    /// The profile to save. `existing` = the edited profile (keeps its id); a new profile gets
    /// `base_id` (template id) or the name's slug, made unique among `taken`.
    pub fn to_profile(
        &self,
        existing: Option<&EmulatorProfile>,
        base_id: Option<&str>,
        taken: &[String],
    ) -> Result<EmulatorProfile, FormError> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err(FormError::NoName);
        }
        let program = self.program.trim();
        let flatpak = self.flatpak_id.trim();
        if self.use_flatpak && flatpak.is_empty() {
            return Err(FormError::NoFlatpak);
        }
        if !self.use_flatpak && program.is_empty() {
            return Err(FormError::NoProgram);
        }
        let extensions: Vec<String> = self
            .extensions
            .split([',', ' ', ';'])
            .map(|e| e.trim().trim_start_matches('.').to_owned())
            .filter(|e| !e.is_empty())
            .collect();
        if extensions.is_empty() {
            return Err(FormError::NoExtensions);
        }
        if self.roms_dir.trim().is_empty() {
            return Err(FormError::NoRomsDir);
        }
        let args = split_args(&self.args).map_err(FormError::BadArgs)?;
        if !args.iter().any(|a| a.contains("{rom")) {
            return Err(FormError::NoRom);
        }
        let id = match existing {
            Some(p) => p.id.clone(),
            None => {
                let slug = text::slug(base_id.unwrap_or(name));
                let base = if slug.is_empty() { "emulator" } else { &slug };
                text::unique_id(base, |id| !taken.iter().any(|t| t == id))
            }
        };
        let profile = EmulatorProfile {
            id,
            name: name.to_owned(),
            platform: self.platform.trim().to_owned(),
            enabled: self.enabled,
            extensions,
            roms_dir: Some(self.roms_dir.trim().to_owned()),
            command: ProfileCommand {
                program: program.to_owned(),
                // Only one way to run it is stored: Flatpak wins when set (see the profile).
                flatpak: self.use_flatpak.then(|| flatpak.to_owned()),
                args,
                env: parse_env(&self.env).map_err(FormError::BadEnv)?,
                working_dir: existing.and_then(|p| p.command.working_dir.clone()),
            },
            vars: parse_env(&self.vars).map_err(FormError::BadVars)?,
            save_paths: split_args(&self.save_paths).map_err(FormError::BadSavePaths)?,
            bios_dir: Some(self.bios_dir.trim().to_owned()).filter(|d| !d.is_empty()),
        };
        profile.validate().map_err(FormError::Invalid)?;
        Ok(profile)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn template() -> EmulatorProfile {
        EmulatorProfile {
            id: "retroarch-snes".into(),
            name: "Super Nintendo (RetroArch)".into(),
            platform: "Super Nintendo".into(),
            enabled: true,
            extensions: vec!["sfc".into(), "smc".into()],
            roms_dir: Some("~/Roms/snes".into()),
            command: ProfileCommand {
                program: "retroarch".into(),
                flatpak: Some("org.libretro.RetroArch".into()),
                args: ["--fullscreen", "-L", "{core}", "{rom}"]
                    .map(String::from)
                    .to_vec(),
                env: Default::default(),
                working_dir: Some("/w".into()),
            },
            vars: [("core".to_owned(), "snes9x_libretro".to_owned())].into(),
            save_paths: vec!["~/My Saves".into()],
            bios_dir: Some("~/Bios/snes".into()),
        }
    }

    #[test]
    fn round_trips_a_profile() {
        let p = template();
        let form = EmulatorForm::from_profile(&p);
        assert!(form.use_flatpak);
        assert_eq!(form.args, "--fullscreen -L {core} {rom}");
        assert_eq!(form.extensions, "sfc, smc");
        assert_eq!(form.vars, "core=snes9x_libretro");
        assert_eq!(form.save_paths, "'~/My Saves'");
        assert_eq!(form.bios_dir, "~/Bios/snes");
        assert_eq!(form.to_profile(Some(&p), None, &[]), Ok(p));
        let mut no_bios = form.clone();
        no_bios.bios_dir = " ".into();
        assert_eq!(no_bios.to_profile(None, None, &[]).unwrap().bios_dir, None);
    }

    #[test]
    fn new_profiles_get_unique_ids() {
        let mut form = EmulatorForm::from_profile(&template());
        form.use_flatpak = false;
        let taken = ["retroarch-snes".to_owned()];
        let p = form
            .to_profile(None, Some("retroarch-snes"), &taken)
            .unwrap();
        assert_eq!(p.id, "retroarch-snes-2");
        assert_eq!(p.command.flatpak, None, "system program chosen");
        assert_eq!(p.command.working_dir, None);
        form.name = "Ma Console".into();
        assert_eq!(form.to_profile(None, None, &[]).unwrap().id, "ma-console");
    }

    #[test]
    fn reports_what_is_missing() {
        let check = |edit: fn(&mut EmulatorForm), expected: FormError| {
            let mut f = EmulatorForm::from_profile(&template());
            edit(&mut f);
            assert_eq!(f.to_profile(None, None, &[]), Err(expected));
        };
        check(|f| f.name = " ".into(), FormError::NoName);
        check(|f| f.flatpak_id.clear(), FormError::NoFlatpak);
        check(
            |f| {
                f.use_flatpak = false;
                f.program.clear();
            },
            FormError::NoProgram,
        );
        check(|f| f.extensions = " , .".into(), FormError::NoExtensions);
        check(|f| f.roms_dir.clear(), FormError::NoRomsDir);
        check(|f| f.args = "--fullscreen".into(), FormError::NoRom);
        check(
            |f| f.args = "'{rom}".into(),
            FormError::BadArgs("missing closing '".into()),
        );
        check(
            |f| f.vars = "core".into(),
            FormError::BadVars("`core` is not KEY=VALUE".into()),
        );
        check(
            |f| f.env = "=x".into(),
            FormError::BadEnv("`=x` is not KEY=VALUE".into()),
        );
        let mut f = EmulatorForm::from_profile(&template());
        f.vars.clear();
        assert!(
            matches!(f.to_profile(None, None, &[]), Err(FormError::Invalid(d)) if d.contains("core"))
        );
        f.extensions = ".SFC, smc".into();
        f.vars = "core=x".into();
        assert_eq!(
            f.to_profile(None, None, &[]).unwrap().extensions,
            ["SFC", "smc"]
        );
    }
}
