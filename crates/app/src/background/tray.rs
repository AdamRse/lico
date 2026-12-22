//! Icon next to the clock (`Tray`, StatusNotifierItem over D-Bus through `ksni`): a click opens
//! lico, the menu also starts console mode or hides the icon. Desktops without a tray (GNOME
//! without its extension) show nothing. Its few texts live here: the helper does not load
//! Slint, which holds the other translations. Must not act: it sends messages.

use std::sync::mpsc::Sender;

use ksni::blocking::{Handle, TrayMethods};
use ksni::menu::StandardItem;
use ksni::{MenuItem, ToolTip};

use super::Msg;

/// Texts of the menu in one language.
#[derive(Debug, PartialEq, Eq)]
struct Texts {
    open: &'static str,
    console: &'static str,
    quit: &'static str,
}

const ENGLISH: Texts = Texts {
    open: "Open lico",
    console: "Switch to console mode",
    quit: "Quit",
};
const FRENCH: Texts = Texts {
    open: "Ouvrir lico",
    console: "Passer en mode console",
    quit: "Quitter",
};

/// Texts for a language code of `config.toml` (`fr`, `fr_CA`...), English by default.
fn texts(language: &str) -> &'static Texts {
    match language.split('_').next() {
        Some("fr") => &FRENCH,
        _ => &ENGLISH,
    }
}

/// The shown icon.
pub struct Tray(Handle<Item>);

impl Tray {
    /// Shows the icon, now or as soon as the desktop's panel is there (login).
    pub fn show(language: &str, messages: Sender<Msg>) -> Option<Self> {
        let item = Item {
            texts: texts(language),
            messages,
        };
        item.assume_sni_available(true)
            .spawn()
            .inspect_err(|err| tracing::error!(%err, "cannot show the icon next to the clock"))
            .ok()
            .map(Self)
    }

    /// Removes the icon.
    pub fn hide(self) {
        self.0.shutdown().wait();
    }
}

struct Item {
    texts: &'static Texts,
    messages: Sender<Msg>,
}

impl Item {
    fn send(&self, msg: Msg) {
        // Fails only while the helper is ending.
        let _ = self.messages.send(msg);
    }

    fn entry(label: &str, icon: &str, msg: fn() -> Msg) -> MenuItem<Self> {
        StandardItem {
            label: label.to_owned(),
            icon_name: icon.to_owned(),
            activate: Box::new(move |item: &mut Self| item.send(msg())),
            ..StandardItem::default()
        }
        .into()
    }
}

impl ksni::Tray for Item {
    fn id(&self) -> String {
        "lico".into()
    }

    fn title(&self) -> String {
        "lico".into()
    }

    fn icon_name(&self) -> String {
        "lico".into()
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            title: "lico".into(),
            ..ToolTip::default()
        }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        self.send(Msg::Open(ksni::current_xdg_activation_token()));
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        vec![
            Self::entry(self.texts.open, "lico", || {
                Msg::Open(ksni::current_xdg_activation_token())
            }),
            Self::entry(self.texts.console, "input-gamepad", || {
                Msg::Console(ksni::current_xdg_activation_token())
            }),
            MenuItem::Separator,
            Self::entry(self.texts.quit, "application-exit", || Msg::Quit),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_codes_pick_the_texts() {
        assert_eq!(texts("fr"), &FRENCH);
        assert_eq!(texts("fr_CA"), &FRENCH);
        assert_eq!(texts("en"), &ENGLISH);
        assert_eq!(texts("de"), &ENGLISH);
    }
}
