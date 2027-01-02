//! Tests of the sections that talk to the PC through the backend: instant search, tools and File Explorer's
//! switches.

use super::backend::{IndexState, Volume};
use super::everything::{EverythingCard, hint};
use super::instant::{describe_volume, state_hint};
use super::tests::*;
use super::*;
use crate::components::status_bar::index::{self, Index, IndexError, IndexModel};
use crate::core_bridge::CallError;
use crate::testing;
use glint_core::everything::{Failure, Info, State};
use glint_core::index::VolumeState;
use glint_model::store::StartupSettings;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{TestAppContext, VisualTestContext};
use std::sync::Arc;

#[gpui_kit::test]
fn instant_search_turns_on_says_so_and_turns_off(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    go_to(&mut visual, "instant-search");
    // Off: it offers to turn on, and says what it is.
    assert!(has(&mut visual, "Index file names and folder sizes"));
    assert!(!has(&mut visual, "On"));
    click(&mut visual, "settings-button-instant-on");
    settle(&mut visual, |_| fake.calls().contains(&"index_enable".to_string()));
    let instant = visual.update(|_, cx| view.read(cx).instant.clone());
    settle(&mut visual, |cx| {
        cx.update(|_, cx| instant.read(cx).info().is_some_and(|i| i.state == IndexState::On))
    });
    // On: the title says so, with a line for the drive, and the button offering to turn it on has gone.
    assert!(has(&mut visual, "On"));
    let described = visual.update(|window, cx| {
        window.render_frame(cx);
        window
            .find("settings-instant-search-state")
            .description()
            .map(str::to_string)
    });
    assert_eq!(described.as_deref(), Some("C: 1,000 items"));
    assert!(label_of(&mut visual, "settings-button-instant-on").is_none());
    // Turning it off asks the service again and goes back to offering.
    click(&mut visual, "settings-button-instant-off");
    settle(&mut visual, |_| fake.calls().contains(&"index_disable".to_string()));
    settle(&mut visual, |cx| label_of(cx, "settings-button-instant-on").is_some());
    assert!(has(&mut visual, "Index file names and folder sizes"));
}

#[gpui_kit::test]
fn instant_search_failing_to_start_keeps_offering_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    go_to(&mut visual, "instant-search");
    *lock(&fake.fail_next) = Some(IndexError::Failed("access denied".into()));
    click(&mut visual, "settings-button-instant-on");
    settle(&mut visual, |_| fake.calls().contains(&"index_enable".to_string()));
    // The reason is said in a notice, and the service stays off, with the spinner gone.
    let instant = visual.update(|_, cx| view.read(cx).instant.clone());
    settle(&mut visual, |cx| !cx.update(|_, cx| instant.read(cx).working(cx)));
    assert_eq!(
        visual.update(|_, cx| instant.read(cx).info().map(|i| i.state)),
        Some(IndexState::Off)
    );
    // A declined approval prompt says nothing at all.
    *lock(&fake.fail_next) = Some(IndexError::Cancelled);
    click(&mut visual, "settings-button-instant-on");
    settle(&mut visual, |_| {
        fake.calls().iter().filter(|c| *c == "index_enable").count() == 2
    });
    settle(&mut visual, |cx| !cx.update(|_, cx| instant.read(cx).working(cx)));
}

#[gpui_kit::test]
fn instant_search_that_stays_on_says_why_unless_the_prompt_was_declined(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    lock(&fake.index).state = IndexState::On;
    let (mut visual, view) = open_settings(cx, &fake, None);
    go_to(&mut visual, "instant-search");
    let instant = visual.update(|_, cx| view.read(cx).instant.clone());
    for (error, notices) in [
        (CallError::Cancelled, 0),
        (CallError::Failed("access denied".into()), 1),
    ] {
        *lock(&fake.fail_disable) = Some(error);
        click(&mut visual, "settings-button-instant-off");
        settle(&mut visual, |cx| {
            lock(&fake.fail_disable).is_none() && !cx.update(|_, cx| instant.read(cx).working(cx))
        });
        assert_eq!(visual.update(|window, cx| window.notifications(cx).len()), notices);
        assert_eq!(
            visual.update(|_, cx| instant.read(cx).info().map(|i| i.state)),
            Some(IndexState::On)
        );
    }
}

/// A portable copy uses the service of an installed Glint: the page and the overview say how that does, and have no
/// button that changes it.
#[gpui_kit::test]
fn a_portable_copy_shows_instant_search_without_a_button(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let _pretended = glint_core::portable::testing::as_portable(r"E:\Glint");
    let buttons = ["overview-index", "instant-on", "instant-off"].map(|slot| format!("settings-button-{slot}"));
    for (state, title) in [
        (IndexState::Off, "Index file names and folder sizes"),
        (IndexState::Stopped, "Index file names and folder sizes"),
        (IndexState::NoAccess, "Index file names and folder sizes"),
        (IndexState::On, "On"),
    ] {
        let fake = Arc::new(Fake::new());
        {
            let mut index = lock(&fake.index);
            index.state = state;
            index.version = Some("0.1.0".into());
        }
        let (mut visual, view) = open_settings(cx, &fake, None);
        let instant = visual.update(|_, cx| view.read(cx).instant.clone());
        settle(&mut visual, |cx| {
            cx.update(|_, cx| instant.read(cx).info().is_some_and(|i| i.state == state))
        });
        for button in &buttons {
            assert_eq!(label_of(&mut visual, button), None, "{state:?} in the overview");
        }
        go_to(&mut visual, "instant-search");
        // An older service has an update ready, which the installed Glint sees to.
        assert!(has(&mut visual, title), "{state:?}");
        for button in &buttons {
            assert_eq!(label_of(&mut visual, button), None, "{state:?}");
        }
    }
}

/// The page of a copy that reads the drives itself says so, and what only the service has.
#[gpui_kit::test]
fn a_portable_copys_own_index_is_named_as_such(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let _pretended = glint_core::portable::testing::as_portable(r"E:\Glint");
    let said = |own: bool, cx: &mut TestAppContext| {
        let fake = Arc::new(Fake::new());
        {
            let mut index = lock(&fake.index);
            index.state = IndexState::On;
            index.own = own;
        }
        let (mut visual, view) = open_settings(cx, &fake, None);
        let instant = visual.update(|_, cx| view.read(cx).instant.clone());
        settle(&mut visual, |cx| {
            cx.update(|_, cx| instant.read(cx).info().is_some_and(|i| i.own == own))
        });
        instant.read_with(&visual, |instant, _| instant.explanation())
    };
    assert!(said(true, cx).contains("reads your NTFS drives itself"));
    assert_eq!(said(false, cx), glint_core::index::ONLY_ASKS);
}

/// The page tells a portable copy's person who can turn the service on, as nothing there can.
#[test]
fn a_portable_copy_names_the_installed_glint_for_what_it_cannot_do() {
    let said = |state| state_hint(state, &[], None).to_string();
    let theirs = [IndexState::Stopped, IndexState::NoAccess];
    for state in theirs {
        assert!(!said(state).contains("An installed Glint"), "{state:?}");
    }
    let _pretended = glint_core::portable::testing::as_portable(r"E:\Glint");
    for state in theirs {
        assert!(said(state).contains("An installed Glint can"), "{state:?}");
    }
}

/// While a turn from another view (the status bar, This PC, the offer) is under way the card starts none, and it
/// shows how the turn went once it ends.
#[gpui_kit::test]
fn a_turn_from_another_view_is_waited_for_and_heard(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    go_to(&mut visual, "instant-search");
    // The other view's turn waits for Windows' approval until the test lets it end. Both views ask the same service.
    let (release, held) = async_channel::bounded::<()>(1);
    let service = fake.clone();
    let now = move || Index {
        state: lock(&service.index).state,
        version: None,
        volumes: Vec::new(),
        error: None,
        own: false,
    };
    let answer = now.clone();
    let source = index::Source {
        status: Arc::new(move || {
            let now = now();
            Box::pin(async move { Ok(now) })
        }),
        enable: Arc::new(move || {
            let (held, answer) = (held.clone(), answer.clone());
            Box::pin(async move {
                held.recv().await.map_err(|_| IndexError::Cancelled)?;
                Ok(answer())
            })
        }),
    };
    let turned = visual.update(|_, cx| {
        index::init_with(cx, source);
        index::shared_model(cx).update(cx, IndexModel::enable)
    });
    assert!(turned.is_some());
    let instant = visual.update(|_, cx| view.read(cx).instant.clone());
    assert!(visual.update(|_, cx| instant.read(cx).working(cx)));
    click(&mut visual, "settings-button-instant-on");
    visual.run_until_parked();
    assert!(!fake.calls().contains(&"index_enable".to_string()));
    // The other view's turn put the service on.
    lock(&fake.index).state = IndexState::On;
    release.try_send(()).unwrap();
    settle(&mut visual, |cx| {
        cx.update(|_, cx| instant.read(cx).info().is_some_and(|i| i.state == IndexState::On))
    });
    assert!(!visual.update(|_, cx| instant.read(cx).working(cx)));
}

#[gpui_kit::test]
fn a_tool_installs_from_its_row_and_is_ready_after(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, _view) = open_settings(cx, &fake, None);
    go_to(&mut visual, "tools");
    click(&mut visual, "settings-button-tool-jaq-install");
    settle(&mut visual, |_| fake.calls().contains(&"tool_install jaq".to_string()));
    settle(&mut visual, |cx| {
        label_of(cx, "settings-button-tool-jaq-install").is_none()
    });
}

#[gpui_kit::test]
fn file_explorer_switches_change_together(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    go_to(&mut visual, "files");
    reveal(&mut visual, &view, "settings-switch-file-explorer-menu");
    click(&mut visual, "settings-switch-file-explorer-menu");
    settle(&mut visual, |_| {
        fake.calls()
            .contains(&"set_explorer_integration true false Some(false)".to_string())
    });
    // "By default" turns the menu on with it.
    reveal(&mut visual, &view, "settings-switch-file-explorer-default");
    click(&mut visual, "settings-switch-file-explorer-default");
    settle(&mut visual, |_| {
        fake.calls()
            .contains(&"set_explorer_integration true true Some(false)".to_string())
    });
}

/// One switch has Glint wherever File Explorer would be, and there from sign-in on. Turned off, File Explorer is back, and
/// Glint stays in the tray and on File Explorer's menu.
#[gpui_kit::test]
fn one_switch_makes_glint_the_main_explorer_and_gives_the_place_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    go_to(&mut visual, "file-explorer");
    let is_main = |visual: &mut VisualTestContext| {
        view.read_with(visual, |view, cx| view.is_main_explorer(state::settings(cx), cx))
    };
    assert!(!is_main(&mut visual));
    reveal(&mut visual, &view, "settings-switch-main-explorer");
    click(&mut visual, "settings-switch-main-explorer");
    settle(&mut visual, |_| {
        fake.calls()
            .contains(&"set_explorer_integration true true Some(true)".to_string())
    });
    settle(&mut visual, is_main);
    let now = settings(&mut visual);
    assert!(now.file_dialogs.on && now.startup.keep_in_tray && now.startup.start_with_windows);
    click(&mut visual, "settings-switch-main-explorer");
    settle(&mut visual, |_| {
        fake.calls()
            .contains(&"set_explorer_integration true false Some(false)".to_string())
    });
    settle(&mut visual, |visual| !is_main(visual));
    let now = settings(&mut visual);
    assert!(!now.file_dialogs.on);
    assert!(now.startup.keep_in_tray, "it stays in the tray");
}

#[gpui_kit::test]
fn the_icons_settings_draws_are_in_the_embedded_assets(_cx: &mut TestAppContext) {
    use gpui_kit::AssetSource as _;
    use gpui_kit::assets::AllAssets;
    for name in [
        IconName::Archive,
        IconName::Binary,
        IconName::ClipboardCopy,
        IconName::Cloud,
        IconName::Copy,
        IconName::Download,
        IconName::ExternalLink,
        IconName::FileDown,
        IconName::FileUp,
        IconName::Folder,
        IconName::Heart,
        IconName::Image,
        IconName::Keyboard,
        IconName::Lock,
        IconName::LockOpen,
        IconName::LogOut,
        IconName::Plus,
        IconName::RefreshCw,
        IconName::RotateCcw,
        IconName::ShieldCheck,
        IconName::Sparkles,
        IconName::Type,
        IconName::WandSparkles,
        IconName::X,
        IconName::Zap,
    ] {
        let path = name.path();
        assert!(matches!(AllAssets.load(&path), Ok(Some(_))), "{path} is not embedded");
    }
}

/// An app that can't stand in for other programs' dialogs offers no switch for it, and the one switch neither promises it
/// nor sets it.
#[gpui_kit::test]
fn without_the_dialogs_the_one_switch_leaves_them_alone(cx: &mut TestAppContext) {
    struct Back;
    impl Drop for Back {
        fn drop(&mut self) {
            crate::actions::leave_out(&[]);
        }
    }
    let _guard = testing::lock();
    let _back = Back;
    crate::actions::leave_out(&["file-dialogs"]);
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    go_to(&mut visual, "file-explorer");
    assert!(label_of(&mut visual, "settings-switch-file-dialogs").is_none());
    reveal(&mut visual, &view, "settings-switch-main-explorer");
    click(&mut visual, "settings-switch-main-explorer");
    settle(&mut visual, |visual| {
        view.read_with(visual, |view, cx| view.is_main_explorer(state::settings(cx), cx))
    });
    let now = settings(&mut visual);
    assert!(!now.file_dialogs.on && now.startup.keep_in_tray && now.startup.start_with_windows);
}

/// An Everything as it is once it has read its index.
fn everything() -> Info {
    Info {
        state: State::Ready,
        version: Some("1.5.0.1423".into()),
        program: Some(r"C:\Everything\Everything.exe".into()),
        drives: vec!["C:".into(), "D:".into()],
        knows_sizes: true,
    }
}

#[gpui_kit::test]
fn everything_is_offered_while_one_runs_and_stays_once_it_was_chosen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    go_to(&mut visual, "instant-search");
    assert!(!has(&mut visual, "Search with Everything"), "there is none");
    *lock(&fake.everything) = everything;
    visual.update(|window, _| window.activate_window());
    let card = visual.update(|_, cx| view.read(cx).everything.clone());
    settle(&mut visual, |cx| cx.update(|_, cx| card.read(cx).is_offered(cx)));
    let line = |visual: &mut VisualTestContext| {
        frame(visual);
        testing::by_id(visual, "settings-switch-ask-everything")
            .label()
            .map(str::to_owned)
    };
    assert_eq!(line(&mut visual).as_deref(), Some("Search with Everything"));
    assert!(!settings(&mut visual).instant.everything, "off at first");
    click(&mut visual, "settings-switch-ask-everything");
    assert!(settings(&mut visual).instant.everything);
    // Who is asked first is said where there is another to ask.
    let order = |visual: &mut VisualTestContext| {
        visual.update(|window, cx| {
            window.render_frame(cx);
            window.try_find("settings-everything-order").is_some()
        })
    };
    assert!(!order(&mut visual));
    visual.update(|_, cx| {
        use crate::components::status_bar::index;
        let on = || -> index::Fut {
            Box::pin(async {
                Ok(Index {
                    state: IndexState::On,
                    version: None,
                    volumes: Vec::new(),
                    error: None,
                    own: false,
                })
            })
        };
        let source = index::Source {
            status: Arc::new(on),
            enable: Arc::new(on),
        };
        index::init_with(cx, source);
        index::shared_model(cx).update(cx, IndexModel::enable).map(Task::detach)
    });
    settle(&mut visual, order);
    // It is closed, and the switch is still there to turn it off.
    *lock(&fake.everything) = Info::default;
    visual.update(|_, cx| card.update(cx, EverythingCard::refresh));
    visual.run_until_parked();
    assert!(has(&mut visual, "Search with Everything"));
    click(&mut visual, "settings-switch-ask-everything");
    assert!(!has(&mut visual, "Search with Everything"));
}

#[test]
fn the_line_under_everything_says_where_names_and_sizes_come_from() {
    let said = |info: &Info, is_on| hint(info, is_on).to_string();
    let mut info = everything();
    assert!(said(&info, false).contains("1.5.0.1423 is running"));
    assert_eq!(
        said(&info, true),
        "Names and folder sizes on C:, D: come from Everything 1.5.0.1423"
    );
    info.knows_sizes = false;
    assert!(said(&info, true).starts_with("Names on C:, D: come from Everything 1.5.0.1423."));
    info.drives.clear();
    assert!(said(&info, true).contains("knows none"));
    for (state, words) in [
        (State::Away, "isn't running"),
        (State::TooOld, "is older"),
        (State::Reading, "still reads its index"),
        (State::Failed(Failure::Silent), "can't be asked: it doesn't answer."),
    ] {
        info.state = state;
        assert!(said(&info, true).contains(words), "{info:?}");
    }
}

/// A drive's line counts its items in the forms the interface's language has for a count, such as Arabic's for two,
/// and the drives' lines are set apart by the separator the language words, not by one written in the code.
#[test]
fn the_drives_lines_count_in_the_languages_forms_and_are_set_apart_by_its_separator() {
    use glint_model::format::plural;
    use glint_model::i18n::{Language, speaking};
    let ready = |drive: &str, files| Volume {
        drive: drive.into(),
        state: VolumeState::Ready,
        files,
        ..Volume::default()
    };
    let (said, two) = speaking(Language::Ar, || (describe_volume(&ready("C:", 2)), plural(2, "item")));
    assert!(said.contains(&two), "{said}");
    let (hint, lines) = speaking(Language::Pseudo, || {
        let volumes = [ready("C:", 1), ready("D:", 3)];
        let lines: Vec<String> = volumes.iter().map(|v| describe_volume(v).to_string()).collect();
        (state_hint(IndexState::On, &volumes, None), lines)
    });
    assert_eq!(hint.as_ref(), format!("[{} · {} ·]", lines[0], lines[1]));
}

/// Only where the app asks for it, and only while one of the two is off: then a click turns both on.
#[gpui_kit::test]
fn the_win_e_switch_can_offer_to_keep_running(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    go_to(&mut visual, "files");
    reveal(&mut visual, &view, "settings-switch-file-explorer-win-e");
    click(&mut visual, "settings-switch-file-explorer-win-e");
    settle(&mut visual, |_| {
        fake.calls()
            .contains(&"set_explorer_integration true false Some(true)".to_string())
    });
    let offer = "settings-button-win-e-keep-running";
    assert!(label_of(&mut visual, offer).is_none(), "Glint's hint says it");
    visual.update(|_, cx| {
        integration::offer_to_keep_running(cx);
        cx.refresh_windows();
    });
    visual.run_until_parked();
    // Nothing to offer on a Windows that reads the entry.
    if !glint_core::win_e::needs_glint_running() {
        assert!(label_of(&mut visual, offer).is_none());
        return;
    }
    reveal(&mut visual, &view, offer);
    click(&mut visual, offer);
    settle(&mut visual, |cx| label_of(cx, offer).is_none());
    visual.update(|_, cx| {
        let startup = &state::settings(cx).startup;
        assert!(startup.keep_in_tray && startup.start_with_windows);
    });
}

/// An app that takes the key in another way has a switch of its own.
#[gpui_kit::test]
fn the_win_e_switch_can_be_left_out(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    go_to(&mut visual, "files");
    reveal(&mut visual, &view, "settings-switch-file-explorer-menu");
    assert!(label_of(&mut visual, "settings-switch-file-explorer-win-e").is_some());
    visual.update(|_, cx| {
        integration::win_e_is_elsewhere(cx);
        cx.refresh_windows();
    });
    visual.run_until_parked();
    assert!(label_of(&mut visual, "settings-switch-file-explorer-win-e").is_none());
    assert!(label_of(&mut visual, "settings-switch-file-explorer-menu").is_some());
}

#[test]
fn the_hint_shows_only_where_windows_ignores_the_entry() {
    let startup = |keep_in_tray, start_with_windows| StartupSettings {
        keep_in_tray,
        start_with_windows,
        ..Settings::default().startup
    };
    assert!(integration::sometimes_misses(true, true, &startup(false, false)));
    assert!(integration::sometimes_misses(true, true, &startup(true, false)));
    assert!(!integration::sometimes_misses(true, true, &startup(true, true)));
    assert!(!integration::sometimes_misses(true, false, &startup(false, false)));
    assert!(!integration::sometimes_misses(false, true, &startup(false, false)));
}
