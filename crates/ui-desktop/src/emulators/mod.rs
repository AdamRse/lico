//! Emulators section: profile list (install state, ROM count), template picker, editor
//! fields <-> `EmulatorForm`, save/delete through `EmulatorProfiles`, then a library rescan so
//! the ROMs show up at once. Rules live in `form`.

mod form;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use lico_core::model::{EmulatorProfile, Installed, SourceId, rom};
use lico_core::services::{EmulatorProfiles, GameRepository};
use slint::{ComponentHandle, SharedString};

use crate::bind::{action, count, model, with_arg};
use crate::generated::{DesktopWindow, EmulatorPage, ProfileRow, TemplateRow};
use crate::library::Library;
use crate::picker::{FilePicker, pick_path, start_dir};
use form::{EmulatorForm, FormError};

/// Tells how a profile's emulator is installed on this PC.
pub type InstallCheck = Arc<dyn Fn(&EmulatorProfile) -> Installed + Send + Sync>;

/// Finds the program of a profile's emulator among those lico fetched from the NAS.
pub type OwnProgram = Arc<dyn Fn(&EmulatorProfile) -> Option<PathBuf> + Send + Sync>;

/// What the editor is working on.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Editing {
    Nothing,
    /// A new profile; `base_id` = the template's id.
    New {
        base_id: Option<String>,
    },
    Existing(String),
}

/// Services of the emulators section.
pub struct EmulatorServices {
    pub profiles: Arc<dyn EmulatorProfiles>,
    pub games: Arc<dyn GameRepository>,
    pub picker: Arc<dyn FilePicker>,
    pub installed: InstallCheck,
    /// Ready-made profiles (with both a program and a Flatpak id).
    pub templates: Vec<EmulatorProfile>,
    pub own_program: OwnProgram,
}

/// Section state kept on the UI thread.
pub struct Emulators {
    services: EmulatorServices,
    library: Rc<RefCell<Library>>,
    templates: Vec<(EmulatorProfile, Installed)>,
    list: Vec<EmulatorProfile>,
    editing: Editing,
}

impl Emulators {
    pub fn new(services: EmulatorServices, library: Rc<RefCell<Library>>) -> Self {
        let templates = services
            .templates
            .iter()
            .map(|t| (t.clone(), (services.installed)(t)))
            .collect();
        Self {
            services,
            library,
            templates,
            list: Vec::new(),
            editing: Editing::Nothing,
        }
    }

    /// Connects the section's callbacks and shows the profiles.
    pub fn connect(this: &Rc<RefCell<Self>>, ui: &DesktopWindow) {
        this.borrow().show_templates(ui);
        this.borrow_mut().reload(ui);
        let page = ui.global::<EmulatorPage>();
        page.on_add(action(this, ui, Self::add));
        // The NAS section may have added profiles or emulators.
        page.on_shown(action(this, ui, Self::reload));
        page.on_refresh(action(this, ui, Self::rescan));
        page.on_save(action(this, ui, Self::save));
        page.on_cancel(action(this, ui, Self::cancel));
        page.on_delete(action(this, ui, Self::delete));
        page.on_pick_template(with_arg(this, ui, Self::pick_template));
        page.on_edit(with_arg(this, ui, Self::edit));
        page.on_browse(with_arg(this, ui, |s, ui, field| s.browse(ui, field)));
    }

    fn show_templates(&self, ui: &DesktopWindow) {
        let rows: Vec<TemplateRow> = self
            .templates
            .iter()
            .map(|(t, installed)| TemplateRow {
                name: t.name.as_str().into(),
                platform: t.platform_name().into(),
                installed: install_code(*installed),
            })
            .collect();
        ui.global::<EmulatorPage>().set_templates(model(rows));
    }

    /// Reads the profiles again and shows them with their ROM counts.
    fn reload(&mut self, ui: &DesktopWindow) {
        let page = ui.global::<EmulatorPage>();
        let loaded = self.services.profiles.load().unwrap_or_else(|err| {
            tracing::error!(%err, "cannot read the emulator profiles");
            Default::default()
        });
        let broken: Vec<String> = loaded
            .broken
            .iter()
            .map(|b| format!("{}: {}", b.file, b.message))
            .collect();
        page.set_broken(broken.join("\n").into());
        self.list = loaded.profiles;
        let games = self.services.games.games().unwrap_or_default();
        let roms = |id: &str| {
            games
                .iter()
                .filter(|g| g.installed && g.source == SourceId::EMULATOR)
                .filter(|g| rom::emulators_of(g).contains(&id))
                .count()
        };
        let rows: Vec<ProfileRow> = self
            .list
            .iter()
            .map(|p| ProfileRow {
                name: p.name.as_str().into(),
                platform: p.platform_name().into(),
                enabled: p.enabled,
                installed: install_code((self.services.installed)(p)),
                roms: count(roms(&p.id)),
            })
            .collect();
        page.set_profiles(model(rows));
        page.set_mode(if self.editing == Editing::Nothing {
            0
        } else {
            2
        });
    }

    /// Rescans every source (ROM folders included) and refreshes both sections.
    fn rescan(&mut self, ui: &DesktopWindow) {
        let failed = self.library.borrow_mut().rescan(ui);
        ui.global::<EmulatorPage>().set_refresh_failed(failed);
        self.reload(ui);
    }

    fn add(&mut self, ui: &DesktopWindow) {
        self.editing = Editing::Nothing;
        ui.global::<EmulatorPage>().set_mode(1);
    }

    fn pick_template(&mut self, ui: &DesktopWindow, index: i32) {
        let chosen = usize::try_from(index)
            .ok()
            .and_then(|i| self.templates.get(i));
        let (form, base_id) = match chosen {
            Some((t, installed)) => {
                let mut profile = t.clone().for_install(*installed);
                if *installed == Installed::Missing
                    && let Some(program) = (self.services.own_program)(t)
                {
                    profile.command.program = program.to_string_lossy().into_owned();
                    profile.command.flatpak = None;
                }
                (EmulatorForm::from_profile(&profile), Some(t.id.clone()))
            }
            None => (
                EmulatorForm {
                    enabled: true,
                    args: "{rom}".into(),
                    ..EmulatorForm::default()
                },
                None,
            ),
        };
        self.editing = Editing::New { base_id };
        self.show_form(ui, &form);
    }

    fn edit(&mut self, ui: &DesktopWindow, index: i32) {
        let Some(profile) = usize::try_from(index).ok().and_then(|i| self.list.get(i)) else {
            return;
        };
        self.editing = Editing::Existing(profile.id.clone());
        let form = EmulatorForm::from_profile(profile);
        self.show_form(ui, &form);
    }

    fn show_form(&self, ui: &DesktopWindow, form: &EmulatorForm) {
        let page = ui.global::<EmulatorPage>();
        page.set_is_new(matches!(self.editing, Editing::New { .. }));
        page.set_name(form.name.as_str().into());
        page.set_platform(form.platform.as_str().into());
        page.set_enabled(form.enabled);
        page.set_install(i32::from(form.use_flatpak));
        page.set_program(form.program.as_str().into());
        page.set_flatpak_id(form.flatpak_id.as_str().into());
        page.set_args(form.args.as_str().into());
        page.set_vars(form.vars.as_str().into());
        page.set_extensions(form.extensions.as_str().into());
        page.set_roms_dir(form.roms_dir.as_str().into());
        page.set_save_paths(form.save_paths.as_str().into());
        page.set_bios_dir(form.bios_dir.as_str().into());
        page.set_env(form.env.as_str().into());
        page.set_status(0);
        page.set_confirm_delete(false);
        page.set_mode(2);
    }

    fn read_form(ui: &DesktopWindow) -> EmulatorForm {
        let page = ui.global::<EmulatorPage>();
        EmulatorForm {
            name: page.get_name().into(),
            platform: page.get_platform().into(),
            enabled: page.get_enabled(),
            use_flatpak: page.get_install() == 1,
            program: page.get_program().into(),
            flatpak_id: page.get_flatpak_id().into(),
            args: page.get_args().into(),
            extensions: page.get_extensions().into(),
            roms_dir: page.get_roms_dir().into(),
            vars: page.get_vars().into(),
            env: page.get_env().into(),
            save_paths: page.get_save_paths().into(),
            bios_dir: page.get_bios_dir().into(),
        }
    }

    fn save(&mut self, ui: &DesktopWindow) {
        let page = ui.global::<EmulatorPage>();
        let (existing, base_id) = match &self.editing {
            Editing::Nothing => return,
            Editing::New { base_id } => (None, base_id.as_deref()),
            Editing::Existing(id) => (self.list.iter().find(|p| &p.id == id), None),
        };
        let taken: Vec<String> = self.list.iter().map(|p| p.id.clone()).collect();
        let profile = match Self::read_form(ui).to_profile(existing, base_id, &taken) {
            Ok(p) => p,
            Err(err) => {
                let (code, detail) = error_code(err);
                page.set_status_detail(detail.into());
                page.set_status(code);
                return;
            }
        };
        if let Err(err) = self.services.profiles.save(&profile) {
            page.set_status_detail(err.to_string().into());
            page.set_status(13);
            return;
        }
        tracing::info!(profile = profile.id, "emulator profile saved");
        self.editing = Editing::Nothing;
        self.rescan(ui);
    }

    fn cancel(&mut self, ui: &DesktopWindow) {
        self.editing = Editing::Nothing;
        ui.global::<EmulatorPage>().set_mode(0);
    }

    fn delete(&mut self, ui: &DesktopWindow) {
        if let Editing::Existing(id) = &self.editing {
            if let Err(err) = self.services.profiles.delete(id) {
                let page = ui.global::<EmulatorPage>();
                page.set_status_detail(err.to_string().into());
                page.set_status(13);
                return;
            }
            tracing::info!(profile = id, "emulator profile deleted");
        }
        self.editing = Editing::Nothing;
        self.rescan(ui);
    }

    /// Opens a file dialog: field 0 program, 1 ROM folder, 2 BIOS folder.
    fn browse(&self, ui: &DesktopWindow, field: i32) {
        let page = ui.global::<EmulatorPage>();
        let (title, directory, current) = match field {
            0 => (page.get_pick_program(), false, page.get_program()),
            2 => (page.get_pick_bios(), true, page.get_bios_dir()),
            _ => (page.get_pick_roms(), true, page.get_roms_dir()),
        };
        let start = start_dir(&current);
        let picker = &self.services.picker;
        pick_path(ui, picker, &title, directory, start, move |ui, answer| {
            let page = ui.global::<EmulatorPage>();
            let Ok(path) = answer else {
                page.set_status(12);
                return;
            };
            let text: SharedString = path.to_string_lossy().as_ref().into();
            match field {
                0 => page.set_program(text),
                2 => page.set_bios_dir(text),
                _ => page.set_roms_dir(text),
            }
        });
    }
}

/// UI code of an install state.
fn install_code(installed: Installed) -> i32 {
    match installed {
        Installed::System => 0,
        Installed::Flatpak => 1,
        Installed::Missing => 2,
    }
}

/// UI status code and detail of a form error.
fn error_code(err: FormError) -> (i32, String) {
    match err {
        FormError::NoName => (1, String::new()),
        FormError::NoProgram => (2, String::new()),
        FormError::NoFlatpak => (3, String::new()),
        FormError::NoExtensions => (4, String::new()),
        FormError::NoRomsDir => (5, String::new()),
        FormError::NoRom => (6, String::new()),
        FormError::BadArgs(d) => (7, d),
        FormError::BadVars(d) => (8, d),
        FormError::BadEnv(d) => (9, d),
        FormError::BadSavePaths(d) => (10, d),
        FormError::Invalid(d) => (11, d),
    }
}
