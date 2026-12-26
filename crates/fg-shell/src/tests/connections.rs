//! Connections to servers and clouds: what the dialog asks for before it connects, and what removing one takes away.
//! `fg-remote`'s own tests connect for real.

use super::*;
use crate::connections;
use crate::connections::dialog::{Dialog, Field, Kind, MISSING, show};
use fg_remote::{Connection, Error, List, Need, Place, Service, SshSignIn};
use fg_views::sidebar::Ask;
use std::path::PathBuf;

/// A folder for the connections of one test.
struct Own(PathBuf);

impl Own {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("fg-connections-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&path).expect("a folder");
        Self(path)
    }
}

impl Drop for Own {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn nas(id: &str) -> Connection {
    Connection {
        id: id.into(),
        name: "NAS".into(),
        service: Service::Sftp {
            host: "nas.example.com".into(),
            port: 22,
            user: "ann".into(),
            by: SshSignIn::Agent,
        },
        folder: String::new(),
        place: Place::AnyDrive,
        at_start: false,
    }
}

/// A list with a connection for each of `ids`.
fn these(ids: &[&str]) -> List {
    let mut list = List::default();
    list.all.extend(ids.iter().map(|id| nas(id)));
    list
}

/// The dialog, on a PC that lacks `missing`.
fn dialog(
    visual: &mut VisualTestContext,
    missing: &[Need],
    editing: Option<Connection>,
    error: Option<Error>,
) -> Entity<Dialog> {
    *MISSING.lock().unwrap_or_else(PoisonError::into_inner) = missing.to_vec();
    let dialog = visual.update(|window, cx| show(editing, error, window, cx));
    visual.run_until_parked();
    frame(visual);
    dialog
}

fn fill(visual: &mut VisualTestContext, dialog: &Entity<Dialog>, field: Field, text: &str) {
    let input = visual.update(|_, cx| dialog.read(cx).boxes[field as usize].clone());
    testing::type_into(visual, &input, text);
}

fn can(visual: &mut VisualTestContext, dialog: &Entity<Dialog>) -> bool {
    visual.update(|_, cx| dialog.read(cx).can(cx))
}

#[gpui_kit::test]
fn it_connects_once_everything_is_there_and_nothing_is_left_out(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let own = Own::new("dialog");
    let mut visual = open(cx, &disk(), "C:\\x");
    visual.update(|_, cx| connections::begin(own.0.clone(), List::default(), cx));
    let new = dialog(&mut visual, &[Need::WinFsp], None, None);
    assert!(testing::has_id(&mut visual, "fg-needs-winfsp"));
    fill(&mut visual, &new, Field::Host, "nas.example.com");
    fill(&mut visual, &new, Field::User, "ann");
    assert!(!can(&mut visual, &new), "WinFsp is missing");
    visual.update(WindowExt::close_dialog);

    let new = dialog(&mut visual, &[], None, None);
    assert!(!testing::has_id(&mut visual, "fg-needs-winfsp"));
    fill(&mut visual, &new, Field::Host, "nas.example.com");
    assert!(!can(&mut visual, &new), "nobody is said to sign in");
    fill(&mut visual, &new, Field::User, "ann");
    assert!(can(&mut visual, &new));
    fill(&mut visual, &new, Field::Port, "70000");
    assert!(!can(&mut visual, &new), "there is no such port");
    fill(&mut visual, &new, Field::Port, "2222");
    assert!(can(&mut visual, &new));
    visual.update(|_, cx| new.update(cx, |new, _| new.kind = Kind::GoogleDrive));
    fill(&mut visual, &new, Field::Client, "1234.apps.googleusercontent.com");
    assert!(!can(&mut visual, &new), "Google wants the secret too");
    fill(&mut visual, &new, Field::ClientSecret, "secret");
    assert!(can(&mut visual, &new));
}

#[gpui_kit::test]
fn one_key_of_the_agent_can_be_chosen_and_comes_back_when_edited(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let own = Own::new("agent");
    let mut visual = open(cx, &disk(), "C:\\x");
    visual.update(|_, cx| connections::begin(own.0.clone(), these(&["nas"]), cx));
    let by = |visual: &mut VisualTestContext, dialog: &Entity<Dialog>| {
        let service = visual.update(|_, cx| dialog.read(cx).service(cx));
        let Service::Sftp { by, .. } = service else {
            panic!("an SFTP server")
        };
        by
    };
    let chosen = SshSignIn::AgentKey(r"C:\keys\nas.pub".into());
    let edited = dialog(&mut visual, &[], Some(nas("nas")), Some(Error::TooManyTries));
    assert!(testing::has_id(&mut visual, "fg-connect-failed"));
    assert_eq!(by(&mut visual, &edited), SshSignIn::Agent);
    fill(&mut visual, &edited, Field::AgentKey, r" C:\keys\nas.pub ");
    assert_eq!(by(&mut visual, &edited), chosen);
    visual.update(WindowExt::close_dialog);
    let mut saved = nas("nas");
    if let Service::Sftp { by, .. } = &mut saved.service {
        *by = chosen.clone();
    }
    let again = dialog(&mut visual, &[], Some(saved), None);
    assert_eq!(by(&mut visual, &again), chosen);
}

#[gpui_kit::test]
fn a_changed_server_key_is_accepted_by_a_button_of_its_own(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let own = Own::new("key");
    let mut visual = open(cx, &disk(), "C:\\x");
    visual.update(|_, cx| connections::begin(own.0.clone(), these(&["nas"]), cx));
    let refused = Some(Error::SignIn);
    dialog(&mut visual, &[], Some(nas("nas")), refused);
    assert!(testing::has_id(&mut visual, "fg-connect-failed"));
    assert!(!testing::has_id(&mut visual, "fg-connect-accept"));
    assert!(
        !testing::has_id(&mut visual, ("fg-connect-kind", 0usize)),
        "it stays an SFTP server"
    );
    visual.update(WindowExt::close_dialog);
    let other = Some(Error::AnotherServerKey("SHA256:abc".into()));
    dialog(&mut visual, &[], Some(nas("nas")), other);
    assert!(testing::has_id(&mut visual, "fg-connect-accept"));
}

#[gpui_kit::test]
fn removing_one_asks_first_and_takes_away_what_was_kept_of_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.executor().allow_parking();
    let own = Own::new("remove");
    let mut visual = open(cx, &disk(), "C:\\x");
    // The ids are in Windows' Credential Manager, where a real one could be called like these.
    let ids = ["fg-test-remove-a", "fg-test-remove-b"];
    let folders = ids.map(|id| own.0.join(id));
    for folder in &folders {
        std::fs::create_dir_all(folder).expect("a folder");
        std::fs::write(folder.join("rclone.conf"), "x").expect("a file");
    }
    these(&ids).save(&own.0).expect("saved");
    visual.update(|_, cx| connections::begin(own.0.clone(), these(&ids), cx));
    let ask = |visual: &mut VisualTestContext| {
        visual.update(|window, cx| connections::asked(&Ask::Remove(ids[0].into()), window, cx));
        testing::settle(visual, "the question", |visual| testing::has_id(visual, "confirm-ok"));
    };
    let left = || -> Vec<String> {
        let list = List::load(&own.0).expect("the list");
        list.all.into_iter().map(|one| one.id).collect()
    };
    ask(&mut visual);
    testing::click(&mut visual, "confirm-cancel");
    visual.run_until_parked();
    assert_eq!(left(), ids);
    assert!(folders[0].exists());
    ask(&mut visual);
    testing::click(&mut visual, "confirm-ok");
    testing::settle(&mut visual, "the list without it", |_| left() == [ids[1]]);
    assert!(!folders[0].exists() && folders[1].exists());
}

#[gpui_kit::test]
fn closing_asks_while_files_are_on_their_way_to_a_server(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let closes = |visual: &mut VisualTestContext| visual.update(fg_views::closing::may_close);
    visual.update(|_, cx| fg_views::closing::count_sending(cx, |_| true));
    assert!(!closes(&mut visual));
    frame(&mut visual);
    assert!(testing::has_id(&mut visual, "confirm-ok"));
    visual.update(|_, cx| fg_views::closing::count_sending(cx, |_| false));
    assert!(closes(&mut visual));
}
