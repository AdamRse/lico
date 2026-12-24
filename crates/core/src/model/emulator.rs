//! Emulator profiles (`EmulatorProfile`): one emulator for one platform, as written in its TOML
//! file. A profile = templated command (`{rom}`...) run directly or through Flatpak, ROM
//! extensions, ROM folder, save paths. Pure: validation and command building, no file access.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::programs::letters;
use super::{CommandTemplate, LaunchSpec, TemplateVars, text};
use crate::error::TemplateError;

/// Placeholders always available in a profile command, filled per ROM by the launcher.
pub const ROM_PLACEHOLDERS: [&str; 3] = ["rom", "rom_dir", "rom_name"];

/// Program running Flatpak apps.
const FLATPAK: &str = "flatpak";

/// One emulator profile as written in its file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EmulatorProfile {
    /// File name without `.toml`; set at load time, not written in the file.
    #[serde(skip)]
    pub id: String,
    /// Name shown in the UI.
    pub name: String,
    /// Platform (console) of the ROMs, used as automatic label; empty = `name`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub platform: String,
    #[serde(default = "enabled_default")]
    pub enabled: bool,
    /// ROM file extensions handled, without dot (`sfc`, `smc`).
    pub extensions: Vec<String>,
    /// Folder scanned for ROMs (sub-folders included).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roms_dir: Option<String>,
    pub command: ProfileCommand,
    /// Extra placeholders usable in the command (`core = "..."` gives `{core}`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub vars: BTreeMap<String, String>,
    /// Where the emulator writes saves (used by save management).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub save_paths: Vec<String>,
    /// Folder of BIOS/firmware files the emulator needs (copied to the NAS on demand).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bios_dir: Option<String>,
}

fn enabled_default() -> bool {
    true
}

/// `[command]` of a profile.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileCommand {
    /// Program to run; ignored when `flatpak` is set.
    #[serde(default)]
    pub program: String,
    /// Flatpak app id (`org.libretro.RetroArch`): run with `flatpak run <id> <args>`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flatpak: Option<String>,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub working_dir: Option<String>,
}

/// Whether an emulator is found on this PC, and how.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Installed {
    /// Its program is in `PATH` (system package, AppImage link...).
    System,
    /// Its Flatpak app is installed.
    Flatpak,
    /// Neither.
    Missing,
}

impl EmulatorProfile {
    /// A template (with both `program` and `flatpak`) set up for the way the emulator is
    /// installed: the system program wins, else Flatpak (also suggested when missing).
    pub fn for_install(mut self, installed: Installed) -> Self {
        if installed == Installed::System {
            self.command.flatpak = None;
        }
        self
    }

    /// The platform shown and used as label.
    pub fn platform_name(&self) -> &str {
        let platform = self.platform.trim();
        if platform.is_empty() {
            self.name.trim()
        } else {
            platform
        }
    }

    /// Stable key of the platform (`super-nintendo`), part of the game ids.
    pub fn platform_key(&self) -> String {
        let key = text::slug(self.platform_name());
        if key.is_empty() { self.id.clone() } else { key }
    }

    /// Whether `file_name` has one of the profile's extensions (case ignored).
    pub fn handles(&self, file_name: &str) -> bool {
        file_name.rsplit_once('.').is_some_and(|(stem, ext)| {
            !stem.is_empty() && self.extensions.iter().any(|e| e.eq_ignore_ascii_case(ext))
        })
    }

    /// Whether a file or folder of this name is this emulator (`pcsx2-v2.4-x64.AppImage`):
    /// it contains the profile's program, its Flatpak name, or the name in parentheses.
    pub fn is_app(&self, file_name: &str) -> bool {
        let file = letters(file_name);
        let program = Path::new(&self.command.program)
            .file_stem()
            .map(|s| s.to_string_lossy());
        let flatpak = self.flatpak().and_then(|id| id.rsplit('.').next());
        let named = self
            .name
            .rsplit_once('(')
            .map(|(_, name)| name.trim_end_matches(')'));
        [program.as_deref(), flatpak, named]
            .into_iter()
            .flatten()
            .map(letters)
            // A short name could be part of any other.
            .any(|name| name.len() >= 5 && file.contains(&name))
    }

    /// Whether a folder of this name holds the ROMs of this console: its name (`Super
    /// Nintendo`), or the name of the profile's own ROM folder (`snes`).
    pub fn is_roms_folder(&self, folder: &str) -> bool {
        let own = self
            .roms_dir
            .as_deref()
            .and_then(|dir| Path::new(dir).file_name())
            .map(|name| name.to_string_lossy());
        let folder = letters(folder);
        !folder.is_empty()
            && (folder == letters(self.platform_name())
                || own.is_some_and(|name| folder == letters(&name)))
    }

    /// The Flatpak app id, if the emulator runs through Flatpak.
    pub fn flatpak(&self) -> Option<&str> {
        self.command
            .flatpak
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty())
    }

    /// The command as a core template (placeholders: `ROM_PLACEHOLDERS` + `vars`).
    pub fn command_template(&self) -> CommandTemplate {
        let c = &self.command;
        CommandTemplate {
            program: match self.flatpak() {
                Some(_) => FLATPAK.to_owned(),
                None => c.program.clone(),
            },
            args: c.args.clone(),
            env: c.env.clone(),
            working_dir: c.working_dir.clone(),
        }
    }

    /// Checks name, extensions, vars, the Flatpak id and the command placeholders.
    pub fn validate(&self) -> Result<(), String> {
        if self.name.trim().is_empty() {
            return Err("`name` must not be empty".into());
        }
        if self.extensions.is_empty() {
            return Err("`extensions` needs at least one extension".into());
        }
        if let Some(bad) = self
            .extensions
            .iter()
            .find(|e| e.is_empty() || e.starts_with('.') || e.contains(['/', ' ']))
        {
            return Err(format!("extension `{bad}` must look like `sfc` (no dot)"));
        }
        if let Some(clash) = self
            .vars
            .keys()
            .find(|k| ROM_PLACEHOLDERS.contains(&k.as_str()))
        {
            return Err(format!(
                "`vars.{clash}` is reserved, filled by lico for each ROM"
            ));
        }
        if let Some(id) = self.flatpak()
            && (!id.contains('.') || id.contains([' ', '/']))
        {
            return Err(format!(
                "`command.flatpak` `{id}` must be an app id like `org.libretro.RetroArch`"
            ));
        }
        let mut known: Vec<&str> = ROM_PLACEHOLDERS.to_vec();
        known.extend(self.vars.keys().map(String::as_str));
        self.command_template()
            .validate(&known)
            .map_err(|e| format!("`command`: {e}"))
    }

    /// The command starting `rom`. `roms_root` (the expanded ROM folder) is opened to a
    /// Flatpak emulator so it can read the ROM and the files next to it.
    pub fn launch_spec(
        &self,
        rom: &Path,
        roms_root: Option<&Path>,
    ) -> Result<LaunchSpec, TemplateError> {
        let rom_dir = rom.parent().unwrap_or(Path::new("/"));
        let mut vars: TemplateVars = self.vars.clone();
        vars.insert("rom".into(), rom.to_string_lossy().into_owned());
        vars.insert("rom_dir".into(), rom_dir.to_string_lossy().into_owned());
        vars.insert(
            "rom_name".into(),
            rom.file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default(),
        );
        let mut spec = self.command_template().render(&vars)?;
        let Some(app) = self.flatpak() else {
            return Ok(spec);
        };
        let shared = roms_root.filter(|r| rom.starts_with(r)).unwrap_or(rom_dir);
        let mut args = vec![
            "run".to_owned(),
            format!("--filesystem={}", shared.to_string_lossy()),
        ];
        // The sandbox does not get the host's extra variables: pass them explicitly.
        args.extend(spec.env.iter().map(|(k, v)| format!("--env={k}={v}")));
        args.push(app.to_owned());
        args.append(&mut spec.args);
        spec.args = args;
        spec.env.clear();
        Ok(spec)
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn profile() -> EmulatorProfile {
        EmulatorProfile {
            id: "retroarch-snes".into(),
            name: "Super Nintendo (RetroArch)".into(),
            platform: "Super Nintendo".into(),
            enabled: true,
            extensions: vec!["sfc".into(), "SMC".into()],
            roms_dir: Some("~/Roms/snes".into()),
            command: ProfileCommand {
                program: "retroarch".into(),
                args: vec!["-L".into(), "{core}".into(), "{rom}".into()],
                ..ProfileCommand::default()
            },
            vars: [("core".to_owned(), "snes9x".to_owned())].into(),
            save_paths: Vec::new(),
            bios_dir: None,
        }
    }

    #[test]
    fn recognises_its_app_and_its_roms_folder() {
        let mut p = profile();
        assert!(p.is_app("RetroArch-Linux-x86_64"));
        assert!(!p.is_app("pcsx2-v2.4.AppImage"));
        p.name = "GameCube (Dolphin)".into();
        p.command.program = "dolphin-emu".into();
        assert!(p.is_app("Dolphin_Emulator-2412-x86_64.AppImage"));
        assert!(p.is_roms_folder("Super Nintendo") && p.is_roms_folder("SNES"));
        assert!(!p.is_roms_folder("nes") && !p.is_roms_folder("--"));
    }

    #[test]
    fn platform_name_key_and_extensions() {
        let mut p = profile();
        assert_eq!(p.platform_key(), "super-nintendo");
        assert!(p.handles("Mario (USA).SFC") && p.handles("a.smc"));
        assert!(!p.handles("a.zip") && !p.handles(".sfc") && !p.handles("sfc"));
        p.platform = " ".into();
        assert_eq!(p.platform_name(), "Super Nintendo (RetroArch)");
        p.name = "???".into();
        assert_eq!(p.platform_key(), "retroarch-snes");
    }

    #[test]
    fn renders_the_command_for_a_rom() {
        let mut p = profile();
        p.command.args.push("--name={rom_name}".into());
        p.command.working_dir = Some("{rom_dir}".into());
        let spec = p
            .launch_spec(Path::new("/r/snes/My Game.sfc"), None)
            .unwrap();
        assert_eq!(spec.program, "retroarch");
        assert_eq!(
            spec.args,
            ["-L", "snes9x", "/r/snes/My Game.sfc", "--name=My Game"]
        );
        assert_eq!(spec.working_dir, Some(PathBuf::from("/r/snes")));
    }

    #[test]
    fn flatpak_profiles_run_the_app_with_access_to_the_rom_folder() {
        let mut p = profile();
        p.command.flatpak = Some("org.libretro.RetroArch".into());
        p.command.env.insert("K".into(), "{rom_name}".into());
        let rom = Path::new("/r/snes/sub/Game.sfc");
        let spec = p.launch_spec(rom, Some(Path::new("/r/snes"))).unwrap();
        assert_eq!(spec.program, "flatpak");
        assert_eq!(
            spec.args,
            [
                "run",
                "--filesystem=/r/snes",
                "--env=K=Game",
                "org.libretro.RetroArch",
                "-L",
                "snes9x",
                "/r/snes/sub/Game.sfc"
            ]
        );
        assert!(spec.env.is_empty());
        // A ROM outside the folder: only its own folder is shared.
        let spec = p.launch_spec(rom, Some(Path::new("/elsewhere"))).unwrap();
        assert_eq!(spec.args[1], "--filesystem=/r/snes/sub");
    }

    #[test]
    fn templates_follow_the_installed_kind() {
        let mut p = profile();
        p.command.flatpak = Some("org.libretro.RetroArch".into());
        assert_eq!(p.clone().for_install(Installed::System).flatpak(), None);
        assert!(
            p.clone()
                .for_install(Installed::Flatpak)
                .flatpak()
                .is_some()
        );
        assert!(p.for_install(Installed::Missing).flatpak().is_some());
    }

    #[test]
    fn validation_errors() {
        let check = |edit: fn(&mut EmulatorProfile), needle: &str| {
            let mut p = profile();
            edit(&mut p);
            let err = p.validate().unwrap_err();
            assert!(err.contains(needle), "{err}");
        };
        check(|p| p.name = " ".into(), "name");
        check(|p| p.extensions.clear(), "extensions");
        check(|p| p.extensions = vec![".sfc".into()], "no dot");
        check(
            |p| {
                p.vars.insert("rom".into(), "x".into());
            },
            "reserved",
        );
        check(|p| p.command.args.push("{bios}".into()), "bios");
        check(|p| p.command.program.clear(), "program");
        check(|p| p.command.flatpak = Some("retroarch".into()), "app id");
        let mut p = profile();
        p.command.program.clear();
        p.command.flatpak = Some("org.libretro.RetroArch".into());
        assert!(p.validate().is_ok(), "no program needed with Flatpak");
    }
}
