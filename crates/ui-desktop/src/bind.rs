//! Binding helpers shared by the sections: turn a section method into a Slint callback
//! (`action`, `indexed`, `with_arg`) and Rust lists or sizes into Slint values (`model`,
//! `count`). Must not know any section.

use std::cell::RefCell;
use std::rc::Rc;

use slint::{ComponentHandle, ModelRc, VecModel};

use crate::generated::DesktopWindow;

/// Section state shared by its callbacks (UI thread only).
pub type Shared<S> = Rc<RefCell<S>>;

/// Callback without argument calling `f` on the section.
pub fn action<S: 'static>(
    state: &Shared<S>,
    ui: &DesktopWindow,
    f: fn(&mut S, &DesktopWindow),
) -> impl Fn() + use<S> {
    let (state, weak) = (Rc::clone(state), ui.as_weak());
    move || {
        if let Some(ui) = weak.upgrade() {
            f(&mut state.borrow_mut(), &ui);
        }
    }
}

/// Callback with one argument (field code, text...) calling `f` on the section.
pub fn with_arg<S: 'static, A>(
    state: &Shared<S>,
    ui: &DesktopWindow,
    f: fn(&mut S, &DesktopWindow, A),
) -> impl Fn(A) + use<S, A> {
    let (state, weak) = (Rc::clone(state), ui.as_weak());
    move |arg| {
        if let Some(ui) = weak.upgrade() {
            f(&mut state.borrow_mut(), &ui, arg);
        }
    }
}

/// Callback with a list index calling `f` on the section (negative indexes are ignored).
pub fn indexed<S: 'static>(
    state: &Shared<S>,
    ui: &DesktopWindow,
    f: fn(&mut S, &DesktopWindow, usize),
) -> impl Fn(i32) + use<S> {
    let (state, weak) = (Rc::clone(state), ui.as_weak());
    move |i| {
        if let (Some(ui), Ok(i)) = (weak.upgrade(), usize::try_from(i)) {
            f(&mut state.borrow_mut(), &ui, i);
        }
    }
}

/// Slint list from a vector.
pub fn model<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items))
}

/// Slint integer from a size or a count (capped).
pub fn count(n: impl TryInto<i32>) -> i32 {
    n.try_into().unwrap_or(i32::MAX)
}
