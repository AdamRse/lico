//! Labels section glue: labels of the library (rename / delete everywhere through core's
//! `rename_label` / `delete_label`) and the smart filters (list, reorder, editor fields <->
//! `FilterForm`, saved through `FilterRepository`). Rules live in `filter_form.rs` and core.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use lico_core::model::{LabelUse, SmartFilter, SortOrder, Tag, label_uses};
use lico_core::services::{FilterRepository, GameRepository, delete_label, rename_label};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::filter_form::{FilterForm, FormError, TagState};
use crate::generated::{DesktopWindow, FilterRow, LabelPage, LabelRow, TagEdit, TagText};
use crate::library::Library;

/// Section state kept on the UI thread.
pub struct LabelSection {
    games: Arc<dyn GameRepository>,
    filters: Arc<dyn FilterRepository>,
    library: Rc<RefCell<Library>>,
    labels: Vec<LabelUse>,
    smart: Vec<SmartFilter>,
    /// Open editor: `Some(None)` = new filter, `Some(Some(i))` = filter `i`.
    editing: Option<Option<usize>>,
    form: FilterForm,
}

impl LabelSection {
    pub fn new(
        games: Arc<dyn GameRepository>,
        filters: Arc<dyn FilterRepository>,
        library: Rc<RefCell<Library>>,
    ) -> Self {
        Self {
            games,
            filters,
            library,
            labels: Vec::new(),
            smart: Vec::new(),
            editing: None,
            form: FilterForm::default(),
        }
    }

    /// Connects the section's callbacks; the section is refreshed each time it is shown.
    pub fn connect(this: &Rc<RefCell<Self>>, ui: &DesktopWindow) {
        let page = ui.global::<LabelPage>();
        let weak = ui.as_weak();
        let on = |f: fn(&mut LabelSection, &DesktopWindow)| {
            let (state, weak) = (Rc::clone(this), weak.clone());
            move || {
                if let Some(ui) = weak.upgrade() {
                    f(&mut state.borrow_mut(), &ui);
                }
            }
        };
        page.on_rename(on(LabelSection::rename));
        page.on_add_filter(on(LabelSection::add_filter));
        page.on_save(on(LabelSection::save));
        page.on_cancel(on(LabelSection::cancel));
        page.on_delete(on(LabelSection::delete_filter));
        let on_index = |f: fn(&mut LabelSection, &DesktopWindow, usize)| {
            let (state, weak) = (Rc::clone(this), weak.clone());
            move |i: i32| {
                if let (Some(ui), Ok(i)) = (weak.upgrade(), usize::try_from(i)) {
                    f(&mut state.borrow_mut(), &ui, i);
                }
            }
        };
        page.on_start_rename(on_index(LabelSection::start_rename));
        page.on_delete_label(on_index(LabelSection::delete_label));
        page.on_edit_filter(on_index(LabelSection::edit_filter));
        let (state, w) = (Rc::clone(this), weak.clone());
        page.on_move_filter(move |i, delta| {
            if let (Some(ui), Ok(i)) = (w.upgrade(), usize::try_from(i)) {
                state.borrow_mut().move_filter(&ui, i, delta);
            }
        });
        let state = Rc::clone(this);
        page.on_tag_state(move |i, s| {
            let mut this = state.borrow_mut();
            if let (Ok(i), Ok(s)) = (usize::try_from(i), usize::try_from(s))
                && let Some(choice) = this.form.tags.get_mut(i)
            {
                choice.state = TagState::from_index(s);
            }
        });
        let (state, w) = (Rc::clone(this), weak);
        ui.on_section_changed(move |section| {
            let Some(ui) = w.upgrade() else { return };
            match section {
                0 => state.borrow().library.borrow_mut().reload(&ui),
                1 => state.borrow_mut().reload(&ui),
                _ => {}
            }
        });
    }

    /// Reads labels and smart filters again and shows them.
    pub fn reload(&mut self, ui: &DesktopWindow) {
        let page = ui.global::<LabelPage>();
        let games = self.games.games().unwrap_or_else(|err| {
            tracing::error!(%err, "cannot read the library");
            Vec::new()
        });
        self.labels = label_uses(&games);
        self.smart = self.filters.smart_filters().unwrap_or_else(|err| {
            tracing::error!(%err, "cannot read smart filters");
            Vec::new()
        });
        let rows: Vec<LabelRow> = self
            .labels
            .iter()
            .map(|l| LabelRow {
                name: l.name.as_str().into(),
                games: i32::try_from(l.games).unwrap_or(i32::MAX),
            })
            .collect();
        page.set_labels(model(rows));
        page.set_renaming(-1);
        page.set_deleting(-1);
        let rows: Vec<FilterRow> = self
            .smart
            .iter()
            .map(|f| FilterRow {
                name: f.name.as_str().into(),
                with: model(f.include.iter().map(|t| self.tag_text(t)).collect()),
                without: model(f.exclude.iter().map(|t| self.tag_text(t)).collect()),
                sort: f.sort.map_or(-1, sort_code),
            })
            .collect();
        page.set_filters(model(rows));
        page.set_editing(self.editing.is_some());
    }

    /// Display form of a tag (labels by their display name when still used).
    fn tag_text(&self, tag: &Tag) -> TagText {
        let (code, text) = match tag {
            Tag::Label(key) => (
                0,
                self.labels
                    .iter()
                    .find(|l| l.tag() == *tag)
                    .map_or(key.as_str(), |l| l.name.as_str()),
            ),
            Tag::NeverPlayed => (1, ""),
            Tag::RecentlyPlayed => (2, ""),
            Tag::Source(id) => (3, id.as_str()),
        };
        TagText {
            code,
            text: text.into(),
        }
    }

    fn start_rename(&mut self, ui: &DesktopWindow, index: usize) {
        if let Some(label) = self.labels.get(index) {
            let page = ui.global::<LabelPage>();
            page.set_rename_text(label.name.as_str().into());
            page.set_deleting(-1);
            page.set_renaming(i32::try_from(index).unwrap_or(-1));
        }
    }

    fn rename(&mut self, ui: &DesktopWindow) {
        let page = ui.global::<LabelPage>();
        let index = usize::try_from(page.get_renaming()).ok();
        let new = page.get_rename_text().to_string();
        if let Some(old) = index
            .and_then(|i| self.labels.get(i))
            .map(|l| l.name.clone())
        {
            match rename_label(self.games.as_ref(), self.filters.as_ref(), &old, &new) {
                Ok(n) => tracing::info!(old, new, games = n, "label renamed"),
                Err(err) => tracing::error!(%err, "cannot rename the label"),
            }
        }
        self.reload(ui);
    }

    fn delete_label(&mut self, ui: &DesktopWindow, index: usize) {
        if let Some(name) = self.labels.get(index).map(|l| l.name.clone()) {
            match delete_label(self.games.as_ref(), self.filters.as_ref(), &name) {
                Ok(n) => tracing::info!(name, games = n, "label deleted"),
                Err(err) => tracing::error!(%err, "cannot delete the label"),
            }
        }
        self.reload(ui);
    }

    fn add_filter(&mut self, ui: &DesktopWindow) {
        self.open_editor(ui, None);
    }

    fn edit_filter(&mut self, ui: &DesktopWindow, index: usize) {
        if index < self.smart.len() {
            self.open_editor(ui, Some(index));
        }
    }

    fn open_editor(&mut self, ui: &DesktopWindow, index: Option<usize>) {
        let games = self.games.games().unwrap_or_default();
        self.form = FilterForm::new(&games, index.and_then(|i| self.smart.get(i)));
        self.editing = Some(index);
        let page = ui.global::<LabelPage>();
        page.set_is_new(index.is_none());
        page.set_name(self.form.name.as_str().into());
        page.set_sort(i32::try_from(self.form.sort).unwrap_or(0));
        let tags: Vec<TagEdit> = self
            .form
            .tags
            .iter()
            .map(|c| {
                let mut tag = self.tag_text(&c.tag);
                if !c.name.is_empty() {
                    tag.text = c.name.as_str().into();
                }
                TagEdit {
                    tag,
                    state: i32::try_from(c.state.index()).unwrap_or(0),
                }
            })
            .collect();
        page.set_tags(model(tags));
        page.set_status(0);
        page.set_confirm_delete(false);
        page.set_editing(true);
    }

    fn save(&mut self, ui: &DesktopWindow) {
        let Some(editing) = self.editing else {
            return;
        };
        let page = ui.global::<LabelPage>();
        self.form.name = page.get_name().to_string();
        self.form.sort = usize::try_from(page.get_sort()).unwrap_or(0);
        let others: Vec<&str> = self
            .smart
            .iter()
            .enumerate()
            .filter(|(i, _)| Some(*i) != editing)
            .map(|(_, f)| f.name.as_str())
            .collect();
        let filter = match self.form.to_filter(&others) {
            Ok(filter) => filter,
            Err(err) => {
                page.set_status(match err {
                    FormError::NoName => 1,
                    FormError::DuplicateName => 2,
                    FormError::NoTag => 3,
                });
                return;
            }
        };
        let mut list = self.smart.clone();
        match editing.and_then(|i| list.get_mut(i)) {
            Some(slot) => *slot = filter,
            None => list.push(filter),
        }
        if self.store(ui, &list) {
            self.editing = None;
            self.reload(ui);
        }
    }

    fn move_filter(&mut self, ui: &DesktopWindow, index: usize, delta: i32) {
        let target = if delta < 0 {
            index.checked_sub(1)
        } else {
            Some(index + 1)
        };
        let mut list = self.smart.clone();
        if let Some(target) = target.filter(|t| *t < list.len() && index < list.len()) {
            list.swap(index, target);
            self.store(ui, &list);
            self.reload(ui);
        }
    }

    fn delete_filter(&mut self, ui: &DesktopWindow) {
        if let Some(Some(index)) = self.editing {
            let mut list = self.smart.clone();
            if index < list.len() {
                list.remove(index);
            }
            if !self.store(ui, &list) {
                return;
            }
        }
        self.editing = None;
        self.reload(ui);
    }

    fn cancel(&mut self, ui: &DesktopWindow) {
        self.editing = None;
        ui.global::<LabelPage>().set_editing(false);
    }

    /// Saves the whole list; shows the error in the editor and returns `false` on failure.
    fn store(&self, ui: &DesktopWindow, list: &[SmartFilter]) -> bool {
        match self.filters.set_smart_filters(list) {
            Ok(()) => {
                tracing::info!(count = list.len(), "smart filters saved");
                true
            }
            Err(err) => {
                let page = ui.global::<LabelPage>();
                page.set_status_detail(SharedString::from(err.to_string()));
                page.set_status(4);
                false
            }
        }
    }
}

/// Code of a sort order in `TagNames.sort`.
fn sort_code(order: SortOrder) -> i32 {
    SortOrder::ALL
        .iter()
        .position(|o| *o == order)
        .and_then(|i| i32::try_from(i).ok())
        .unwrap_or(0)
}

fn model<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::from(Rc::new(VecModel::from(items)))
}
