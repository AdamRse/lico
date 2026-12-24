//! Wiring test of the "Install a GOG game" panel, in the window built by `shell_tests`.

use lico_core::services::InstallState;

use super::*;
use crate::generated::InstallPage;

#[test]
fn installs_a_gog_game_and_shows_it() {
    let d = desktop();
    let page = d.ui.global::<InstallPage>();
    page.set_folder("/elsewhere".into());
    page.invoke_look();
    assert_eq!(
        (page.get_problem(), page.get_game_options().row_count()),
        (10, 0)
    );
    page.set_folder("/downloads".into());
    page.invoke_look();
    assert_eq!(page.get_problem(), 0);
    assert_eq!(page.get_title_text(), "Quest");
    assert_eq!(page.get_dir(), "/games/Quest");
    page.invoke_tick(0, false, page.get_addons());
    page.set_title_text(" My quest ".into());
    page.invoke_install();
    assert_eq!(page.get_stage(), 1);
    {
        let requests = d.installer.requests.lock().unwrap();
        assert_eq!(requests[0].title, "My quest");
        assert!(requests[0].addons.is_empty(), "unticked");
        assert_eq!(requests[0].runner.name, "Proton");
    }
    page.invoke_cancel();
    assert!(*d.installer.cancelled.lock().unwrap());

    d.repos
        .upsert_game(&Game::new(SourceId::NATIVE, "quest", "My quest"))
        .unwrap();
    *d.installer.state.lock().unwrap() = InstallState::Done {
        title: "My quest".into(),
        failed: vec!["Quest: One".into()],
    };
    page.invoke_refresh();
    page.invoke_refresh();
    assert_eq!(
        (page.get_stage(), page.get_failed_addons()),
        (2, "Quest: One".into())
    );
    assert_eq!(d.ui.global::<LibraryPage>().get_games().row_count(), 3);
    assert_eq!(d.lookups.load(Ordering::SeqCst), 1, "looked up once");
}
