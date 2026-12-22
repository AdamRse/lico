//! Steam's windows while one of its games starts: those that only show progress are hidden, by
//! KWin (`HideSteam`) or in gamescope (`HideSteamX11`). Here: how to recognise them. Must not hide
//! a window it does not know: a hidden question (cloud conflict, licence) would block the game.

mod kwin;
mod x11;

pub use kwin::HideSteam;
pub use x11::HideSteamX11;

/// The small window that starts or updates Steam: instance name and title. Steam's main window
/// has the same title but another name (`steamwebhelper`).
const SPLASH_NAME: &str = "steam";
const SPLASH_TITLE: &str = "Steam";

/// Titles of Steam's notifications (KWin gives no title to such windows).
const NOTIFICATION_PREFIX: &str = "notificationtoasts";

/// Title of Steam's launch window in each of its languages: `GameAction_LaunchingDialog_Title` in
/// `steamui/*.js`. Questions (cloud conflict, licence, errors) always have a window of their own.
/// If Steam changes a title, its window is only visible again.
const LAUNCHING: [&str; 27] = [
    "Launching...",
    "Lancement…",
    "A iniciar...",
    "Avvio in corso...",
    "Başlatılıyor...",
    "Indítás...",
    "Iniciando...",
    "Käynnistetään...",
    "Meluncurkan...",
    "Se lansează...",
    "Spouštění...",
    "Startar ...",
    "Starter …",
    "Starter...",
    "Uruchamianie…",
    "Wird gestartet …",
    "Wordt gestart ...",
    "Đang khởi động...",
    "Γίνεται εκκίνηση…",
    "Запуск...",
    "Пускане…",
    "جارٍ التشغيل...",
    "กำลังเปิด...",
    "启动中...",
    "正在啟動…",
    "起動中...",
    "실행 중...",
];
