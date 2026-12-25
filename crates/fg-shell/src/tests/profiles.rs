//! Profiles: the dialog that makes, names and deletes them, the button beside the tabs, and what a new one begins with.
//! Nothing starts here: what would is noted.

use super::*;
use crate::profiles::dialog::Dialog;
use crate::profiles::{self, Profiles, Refused, Whose};
use glint_explorer::state;
use std::fs;
use std::path::PathBuf;

/// What was started, line by line.
static STARTED: Mutex<Vec<Vec<String>>> = Mutex::new(Vec::new());

fn started() -> Vec<Vec<String>> {
    std::mem::take(&mut STARTED.lock().unwrap_or_else(PoisonError::into_inner))
}

struct Rig {
    data: PathBuf,
    visual: VisualTestContext,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.data);
    }
}

impl Rig {
    fn new(cx: &mut TestAppContext, name: &str) -> Self {
        let data = std::env::temp_dir().join(format!("fg-shell-profiles-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&data);
        fs::create_dir_all(data.join("local")).expect("a folder");
        started();
        let disk = FakeDisk::new();
        disk.folder("C:\\x", Vec::new());
        let mut visual = open(cx, &disk, "C:\\x");
        let start = |line: &[String]| {
            STARTED
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(line.to_vec());
            Ok(())
        };
        let (shared, local) = (data.clone(), data.join("local"));
        visual.update(|_, cx| {
            profiles::init_in(
                Profiles {
                    data: shared,
                    local,
                    start,
                },
                cx,
            );
        });
        Self { data, visual }
    }

    fn show(&mut self, new: bool) -> Entity<Dialog> {
        let dialog = self.visual.update(|window, cx| profiles::dialog::show(new, window, cx));
        frame(&mut self.visual);
        dialog
    }

    /// Makes one called `name` through the dialog, and gives its id.
    fn make(&mut self, name: &str) -> String {
        self.show(true);
        self.visual.simulate_input(name);
        frame(&mut self.visual);
        testing::click(&mut self.visual, "fg-profile-create");
        frame(&mut self.visual);
        let list = self.visual.update(|_, cx| profiles::read(cx)).expect("the list");
        let made = list.profiles.iter().find(|one| one.name == name).expect("it is made");
        made.id.clone()
    }

    fn folder(&self, id: &str) -> PathBuf {
        self.data.join("profiles").join(id)
    }
}

#[gpui_kit::test]
fn a_new_one_has_the_settings_but_nothing_of_where_someone_was(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, "new");
    rig.visual.update(|_, cx| {
        state::update(cx, |settings| {
            settings.startup.start_with_windows = true;
            settings.startup.keep_in_tray = true;
        });
        persistence::update_app(cx, |app| app.pinned = vec![Location::parse("C:\\x\\secret")]);
    });
    assert!(!testing::has_id(&mut rig.visual, "fg-profile"), "there is only one");
    let id = rig.make("Work");
    assert_eq!(started(), [[format!("--profile={id}")]]);
    let kept = fs::read_to_string(rig.folder(&id).join("state.json")).expect("its state");
    assert!(!kept.contains("secret"), "{kept}");
    for once in ["files-choices", "files-choices-2"] {
        assert!(
            kept.contains(&format!(r#""{once}":"1""#)),
            "{once} isn't done to it again"
        );
    }
    let kept = glint_model::store::load_persisted(&kept);
    assert!(kept.settings.startup.keep_in_tray, "a setting is taken along");
    assert!(
        !kept.settings.startup.start_with_windows,
        "Windows starts the first one only"
    );
    assert!(
        testing::has_id(&mut rig.visual, "fg-profile"),
        "the bar says which this is"
    );

    // Without the settings it begins like a new GFiles.
    let dialog = rig.show(true);
    rig.visual
        .update(|_, cx| dialog.update(cx, |dialog, _| dialog.takes_settings = false));
    rig.visual.simulate_input("Empty");
    frame(&mut rig.visual);
    testing::click(&mut rig.visual, "fg-profile-create");
    frame(&mut rig.visual);
    let list = rig.visual.update(|_, cx| profiles::read(cx)).expect("the list");
    assert_eq!(list.profiles.len(), 2);
    assert!(!rig.folder(&list.profiles[1].id).join("state.json").exists());
}

#[gpui_kit::test]
fn a_name_is_changed_and_one_that_another_has_is_refused(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, "names");
    let id = rig.make("Work");
    let dialog = rig.show(false);
    let rename = |rig: &mut Rig, name: &'static str| {
        rig.visual.update(|window, cx| {
            dialog.update(cx, |dialog, cx| {
                dialog.rename(Some(id.clone()), window, cx);
                let input = dialog.renaming.as_ref().expect("a box").input.clone();
                input.update(cx, |input, cx| input.set_value(name, window, cx));
                dialog.renamed(cx);
            });
        });
        frame(&mut rig.visual);
        let list = rig.visual.update(|_, cx| profiles::read(cx)).expect("the list");
        list.profiles[0].name.clone()
    };
    assert_eq!(rename(&mut rig, "standard"), "Work");
    assert!(testing::has_id(&mut rig.visual, "fg-profiles-wrong"));
    assert_eq!(rename(&mut rig, "Office"), "Office");
    assert!(!testing::has_id(&mut rig.visual, "fg-profiles-wrong"));
    let list = rig.visual.update(|_, cx| profiles::read(cx)).expect("the list");
    assert_eq!(list.checked("office", Whose::New, "Standard"), Err(Refused::Taken));
}

#[gpui_kit::test]
fn deleting_one_takes_its_folders_and_no_other_ones(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, "delete");
    let (work, home) = (rig.make("Work"), rig.make("Home"));
    let local = rig.data.join("local").join("profiles").join(&work);
    fs::create_dir_all(&local).expect("a folder");
    fs::create_dir_all(rig.folder(&home)).expect("a folder");
    let delete = |rig: &mut Rig, id: &str| rig.visual.update(|_, cx| profiles::delete(id, cx));
    for wrong in ["", "..", "..\\x"] {
        assert!(delete(&mut rig, wrong).is_err(), "{wrong}");
    }
    // One whose window is open keeps everything.
    let open = glint_explorer::platform::launch::pretend_running(&work);
    assert!(delete(&mut rig, &work).is_err());
    assert!(rig.folder(&work).exists() && local.exists());
    drop(open);
    delete(&mut rig, &work).expect("it goes");
    assert!(!rig.folder(&work).exists() && !local.exists());
    assert!(rig.folder(&home).exists() && rig.data.exists());
    let list = rig.visual.update(|_, cx| profiles::read(cx)).expect("the list");
    assert_eq!(list.profiles.len(), 1);
    assert_eq!(list.profiles[0].id, home);
}

#[gpui_kit::test]
fn what_a_profile_has_not_sent_yet_is_counted_before_it_is_deleted(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, "unsent");
    let id = rig.make("Work");
    let local = rig.data.join("local");
    assert_eq!(profiles::unsent(&local, &id).expect("no connections"), 0);
    let folder = fg_remote::folder_in(&local.join("profiles").join(&id));
    let meta = folder.join("c1").join("cache").join("vfsMeta").join("server");
    fs::create_dir_all(&meta).expect("a folder");
    fs::write(meta.join("a.txt"), r#"{"Dirty":true}"#).expect("a file");
    fs::write(folder.join("connections.json"), "no list").expect("a file");
    assert!(
        profiles::unsent(&local, &id).is_err(),
        "a list that can't be read is said"
    );
    fs::write(
        folder.join("connections.json"),
        r#"[{"id":"c1","name":"Server","service":{"kind":"sftp","host":"example.com","port":22,"user":"me"}}]"#,
    )
    .expect("a file");
    assert_eq!(profiles::unsent(&local, &id).expect("its connections"), 1);
}

#[gpui_kit::test]
fn a_pin_of_a_profile_is_its_own(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, "pins");
    let _work = glint_core::profile::testing::as_profile("a1");
    let place = Location::parse("C:\\x\\docs");
    let pinned = |rig: &mut Rig| {
        rig.visual
            .update(|_, cx| persistence::app(cx).map(|app| app.pinned.clone()))
            .expect("the state")
    };
    let set = |rig: &mut Rig, on: bool| {
        let places = vec![place.clone()];
        rig.visual
            .update(|window, cx| fg_views::pins::set(places, on, window, cx));
        frame(&mut rig.visual);
    };
    // Windows is not asked: its answer here would be that nothing is pinned.
    set(&mut rig, true);
    set(&mut rig, true);
    assert_eq!(pinned(&mut rig), std::slice::from_ref(&place));
    set(&mut rig, false);
    assert_eq!(pinned(&mut rig), []);
}
