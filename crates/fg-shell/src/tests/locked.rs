//! Folders with a password: what is asked before one is made, opened, locked or deleted. An open one is an ordinary
//! folder here; `fg-locked`'s own tests show one for real.

use super::pairs::act;
use super::*;
use crate::locked::{self, LACKS_WINFSP, new, password};
use fg_locked::{HEADER, Tree};
use fg_views::locked::{Ask, open as open_ones};
use glint_core::host::previews::{self, Freed};
use glint_explorer::core_bridge::entry_at;
use glint_model::groups::GroupBy;
use glint_model::paths::into_text;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

const PASSWORD: &str = "correct horse";

/// A window at a folder of the real disk, which the made up one lists too.
struct Rig {
    root: PathBuf,
    disk: FakeDisk,
    visual: VisualTestContext,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

impl Rig {
    fn new(cx: &mut TestAppContext, name: &str) -> Self {
        cx.executor().allow_parking();
        LACKS_WINFSP.store(false, Ordering::SeqCst);
        let root = std::env::temp_dir().join(format!("fg-shell-locked-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("Letters")).expect("a folder");
        fs::write(root.join("Letters").join("one.txt"), "one").expect("a file");
        let disk = FakeDisk::new();
        let at = root.to_str().expect("text").to_string();
        disk.folder(&at, vec![folder(&at, "Letters"), folder(&at, "Safe")]);
        let home = format!(r"{at}\open");
        let safe = format!(r"{home}\Safe");
        disk.folder(&home, vec![folder(&home, "Safe")]);
        disk.folder(&safe, vec![file(&safe, "inside.txt", 1, 0)]);
        let mut visual = open(cx, &disk, &at);
        visual.update(|_, cx| locked::begin(root.join("open"), cx));
        Self { root, disk, visual }
    }

    /// Makes the locked folder `Safe`, which nobody has opened.
    fn with_safe(self) -> Self {
        let safe = self.root.join("Safe");
        Tree::make(&safe, PASSWORD, locked::cost()).expect("it is made");
        let at = safe.to_str().expect("text");
        self.disk.folder(at, vec![folder(at, "files"), file(at, HEADER, 1, 0)]);
        self
    }

    fn go(&mut self, name: &str) {
        let place = Location::from_path(self.root.join(name));
        act(&mut self.visual, |e, cx| {
            e.navigate(place, NavOptions::default(), cx);
        });
        frame(&mut self.visual);
    }

    /// Waits until `what` is so: the encryption runs on threads of its own.
    fn until(&mut self, what: &str, mut is_so: impl FnMut(&mut VisualTestContext) -> bool) {
        let begin = Instant::now();
        loop {
            frame(&mut self.visual);
            if is_so(&mut self.visual) {
                return;
            }
            assert!(begin.elapsed() < Duration::from_secs(30), "{what}");
            std::thread::sleep(Duration::from_millis(10));
            self.visual.executor().advance_clock(Duration::from_millis(200));
        }
    }

    fn until_there(&mut self, id: &'static str) {
        self.until(id, |visual| testing::has_id(visual, id));
    }

    fn is_open(&mut self) -> bool {
        self.visual.update(|_, cx| !open_ones(cx).is_empty())
    }

    /// Opens `Safe` through its dialog.
    fn unlock(&mut self) {
        self.go("Safe");
        self.until_there("fg-unlock");
        self.type_focused(PASSWORD);
        testing::click(&mut self.visual, "fg-unlock-go");
        self.until("it opens", |visual| visual.update(|_, cx| !open_ones(cx).is_empty()));
        self.until("the dialog goes", |visual| !testing::has_id(visual, "fg-unlock"));
    }

    fn type_focused(&mut self, text: &str) {
        self.visual.simulate_input(text);
        frame(&mut self.visual);
    }
}

fn type_all(visual: &mut VisualTestContext, boxes: &[(&Entity<InputState>, &str)]) {
    for (input, text) in boxes {
        testing::type_into(visual, input, text);
    }
}

#[gpui_kit::test]
fn a_new_one_is_made_once_the_password_is_sure_and_opens_once_the_key_is_kept(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, "new");
    let at = rig.root.clone();
    LACKS_WINFSP.store(true, Ordering::SeqCst);
    let new = rig
        .visual
        .update(|window, cx| new::show(new::What::New(at.clone()), window, cx));
    rig.until_there("fg-needs-winfsp");
    LACKS_WINFSP.store(false, Ordering::SeqCst);
    rig.visual.update(WindowExt::close_dialog);
    drop(new);

    let new = rig
        .visual
        .update(|window, cx| new::show(new::What::New(at), window, cx));
    frame(&mut rig.visual);
    let (name, first, again) = rig.visual.update(|_, cx| {
        let new = new.read(cx);
        (new.name.clone(), new.password.clone(), new.again.clone())
    });
    let can = |rig: &mut Rig| rig.visual.update(|_, cx| new.read(cx).can(cx));
    type_all(
        &mut rig.visual,
        &[(&name, "Safe"), (&first, "short"), (&again, "short")],
    );
    assert!(!can(&mut rig) && testing::has_id(&mut rig.visual, "fg-new-locked-wrong"));
    type_all(&mut rig.visual, &[(&first, PASSWORD), (&again, "correct house")]);
    assert!(!can(&mut rig), "one of them has a typing error");
    type_all(&mut rig.visual, &[(&again, PASSWORD), (&name, r"..\Safe")]);
    assert!(!can(&mut rig), "that is no name");
    type_all(&mut rig.visual, &[(&name, "Letters")]);
    testing::click(&mut rig.visual, "fg-new-locked-go");
    rig.until_there("fg-new-locked-wrong");
    assert!(
        !rig.root.join("Letters").join(HEADER).exists(),
        "there is a folder already"
    );

    type_all(&mut rig.visual, &[(&name, "Safe")]);
    testing::click(&mut rig.visual, "fg-new-locked-go");
    rig.until_there("fg-new-locked-key");
    assert!(!can(&mut rig), "nobody has kept the key");
    press(&mut rig.visual, "escape");
    assert!(
        testing::has_id(&mut rig.visual, "fg-new-locked-key"),
        "it is shown this once"
    );
    let recovery = rig.visual.update(|_, cx| {
        new.update(cx, |new, cx| {
            cx.notify();
            new.keep_key()
        })
    });
    frame(&mut rig.visual);
    testing::click(&mut rig.visual, "fg-new-locked-go");
    rig.until("it opens", |visual| visual.update(|_, cx| !open_ones(cx).is_empty()));
    let place = rig.root.join("open").join("Safe");
    rig.until("it is shown", |visual| Path::new(&shown(visual)) == place);
    let recovery = recovery.expect("a key");
    assert!(Tree::open(&rig.root.join("Safe"), &recovery).is_ok());
}

#[gpui_kit::test]
fn a_locked_folder_asks_for_its_password_and_without_it_the_tab_goes_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, "unlock").with_safe();
    let root = rig.root.clone();
    rig.go("Safe");
    rig.until_there("fg-unlock");
    rig.type_focused("wrong horse");
    testing::click(&mut rig.visual, "fg-unlock-go");
    rig.until_there("fg-unlock-failed");
    assert!(!rig.is_open());
    testing::click(&mut rig.visual, "fg-unlock-cancel");
    rig.until("it goes back", |visual| Path::new(&shown(visual)) == root);

    rig.unlock();
    let place = root.join("open").join("Safe");
    rig.until("it is shown", |visual| Path::new(&shown(visual)) == place);
    act(&mut rig.visual, |e, cx| e.go_back(cx).detach());
    rig.until("Back leads to where someone came from", |visual| {
        Path::new(&shown(visual)) == root
    });
    // It is open: nobody is asked again.
    rig.go("Safe");
    rig.until("it is shown", |visual| Path::new(&shown(visual)) == place);
    assert!(!testing::has_id(&mut rig.visual, "fg-unlock"));
}

/// The file that tells such a folder from others is out of sight then.
#[gpui_kit::test]
fn a_locked_folder_with_its_groups_closed_asks_for_its_password_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, "closed").with_safe();
    rig.go("Safe");
    rig.until_there("fg-unlock");
    act(&mut rig.visual, |e, cx| {
        e.set_group(GroupBy::Kind, cx);
        e.close_groups(true, cx);
    });
    let root = rig.root.clone();
    testing::click(&mut rig.visual, "fg-unlock-cancel");
    rig.until("it goes back", |visual| Path::new(&shown(visual)) == root);
    rig.go("Safe");
    let rows = read(&mut rig.visual, |e| e.active_tab().expect("a tab").rows.len());
    assert_eq!(rows, 0, "the groups are closed still");
    rig.until_there("fg-unlock");
}

#[gpui_kit::test]
fn locking_asks_while_a_program_has_a_file_open(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, "lock").with_safe();
    rig.unlock();
    let (safe, place) = (rig.root.join("Safe"), rig.root.join("open").join("Safe"));
    fs::write(place.join("open.txt"), "x").expect("a file");
    // What GFiles itself has open isn't asked about.
    let entry = entry_at(&place.join("open.txt")).expect("the file");
    rig.visual
        .update(|window, cx| crate::previews::open(&entry, window, cx));
    let ask = Ask::Lock(safe);
    rig.visual.update(|window, cx| locked::asked(&ask, window, cx));
    rig.until_there("confirm-ok");
    assert!(rig.is_open() && place.exists());
    let previews = rig.visual.update(|_, cx| crate::previews::shown(cx));
    assert!(previews.is_empty(), "{previews:?}");
    testing::click(&mut rig.visual, "confirm-cancel");
    assert!(rig.is_open());

    fs::remove_file(place.join("open.txt")).expect("it goes");
    rig.visual.update(|window, cx| locked::asked(&ask, window, cx));
    rig.until("it is locked", |visual| visual.update(|_, cx| open_ones(cx).is_empty()));
    rig.until("nothing is left of it", |_| !place.exists());
}

/// Protects `Letters` up to the question whether the original may go.
fn protect(rig: &mut Rig) {
    let letters = rig.root.join("Letters");
    let new = rig
        .visual
        .update(|window, cx| new::show(new::What::Copy(letters), window, cx));
    frame(&mut rig.visual);
    let (first, again) = rig.visual.update(|_, cx| {
        let new = new.read(cx);
        (new.password.clone(), new.again.clone())
    });
    type_all(&mut rig.visual, &[(&first, PASSWORD), (&again, PASSWORD)]);
    let go = |rig: &mut Rig| {
        rig.visual
            .update(|window, cx| new.update(cx, |new, cx| new.go(window, cx)));
    };
    go(rig);
    rig.until_there("fg-new-locked-key");
    rig.visual.update(|_, cx| {
        new.update(cx, |new, cx| {
            cx.notify();
            new.keep_key()
        })
    });
    go(rig);
    rig.until_there("fg-protect-delete");
}

/// A preview that is asked for its files says whether they were still there, and when it may have them back.
struct Lent(PathBuf, async_channel::Sender<(bool, bool)>, bool);
impl Drop for Lent {
    fn drop(&mut self) {
        self.1.try_send((self.2, fg_locked::is_locked(&self.0))).ok();
    }
}

#[gpui_kit::test]
fn the_original_goes_only_when_someone_says_so_and_nothing_in_it_is_new(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, "protect");
    let letters = rig.root.join("Letters");
    let is_locked = fg_locked::is_locked;
    protect(&mut rig);
    let new = rig.root.join("Letters (protected)");
    let open = Tree::open(&new, PASSWORD).expect("it opens");
    let in_use = || matches!(open.only_here(), Err(fg_locked::Error::InUse));
    assert!(in_use(), "nobody uses the new one while the question is asked");
    testing::click(&mut rig.visual, "fg-protect-keep");
    rig.until("others may use it", |_| !in_use());
    assert!(letters.join("one.txt").exists() && !is_locked(&letters));

    protect(&mut rig);
    fs::write(letters.join("two.txt"), "two").expect("a file");
    let before = testing::notices(&mut rig.visual);
    testing::click(&mut rig.visual, "fg-protect-delete");
    rig.until("it is said", |visual| testing::notices(visual) > before);
    assert!(letters.join("one.txt").exists() && letters.join("two.txt").exists());

    protect(&mut rig);
    // What a tab there is called may say what is in the folder.
    rig.disk.folder(letters.to_str().expect("text"), vec![]);
    let named = rig.visual.update(|_, cx| {
        explorer::explorer(cx).update(cx, |e, cx| {
            e.new_tab(Some(Location::from_path(letters.clone())), cx);
            e.name_tab(e.active_tab_id(), "Secret", cx);
            e.active_tab_id()
        })
    });
    // The notice from before lies over the button in this small window.
    rig.visual.update(WindowExt::clear_notifications);
    testing::settle_notifications(&mut rig.visual);
    let (tell, told) = async_channel::unbounded();
    previews::add_release_hook({
        let letters = letters.clone();
        move |paths| {
            if paths.iter().any(|path| *path == into_text(&letters)) {
                Freed::until(Lent(letters.clone(), tell.clone(), letters.join("one.txt").exists()))
            } else {
                Freed::default()
            }
        }
    });
    testing::click(&mut rig.visual, "fg-protect-delete");
    rig.until("the locked one has its name", |_| is_locked(&letters));
    rig.until("the previews may go on", |_| !told.is_empty());
    assert_eq!(told.try_recv(), Ok((true, true)), "asked before, and free until after");
    rig.visual.update(|_, cx| {
        assert_eq!(explorer::explorer(cx).read(cx).given_name(named), None);
    });
    assert!(!letters.join("one.txt").exists());
    let tree = Tree::open(&letters, PASSWORD).expect("it opens");
    let out = rig.root.join("out");
    fs::create_dir(&out).expect("a folder");
    tree.take_out(&out, &|_| {}, &false.into()).expect("it comes out");
    assert_eq!(fs::read_to_string(out.join("two.txt")).expect("a file"), "two");
}

/// Makes `Safe` with what is in `Letters`, opens it and asks to take its protection away.
fn undo(rig: &mut Rig) -> PathBuf {
    let safe = rig.root.join("Safe");
    let made = Tree::make(&safe, PASSWORD, locked::cost()).expect("it is made");
    made.tree
        .take_in(&rig.root.join("Letters"), &|_| {}, &false.into())
        .expect("it goes in");
    drop(made);
    let at = safe.to_str().expect("text");
    rig.disk.folder(at, vec![folder(at, "files"), file(at, HEADER, 1, 0)]);
    rig.unlock();
    rig.visual
        .update(|window, cx| locked::asked(&Ask::Unprotect(safe.clone()), window, cx));
    frame(&mut rig.visual);
    safe
}

#[gpui_kit::test]
fn a_protected_folder_with_something_unreadable_in_it_stays(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, "strange");
    let safe = undo(&mut rig);
    fs::write(safe.join("files").join("a second copy"), "?").expect("a file");
    let before = testing::notices(&mut rig.visual);
    testing::click(&mut rig.visual, "confirm-ok");
    let plain = rig.root.join("Safe (not protected)");
    rig.until("it is said", |visual| {
        plain.join("one.txt").exists() && testing::notices(visual) > before
    });
    assert!(
        !testing::has_id(&mut rig.visual, "fg-protect-delete"),
        "nobody is asked"
    );
    assert!(safe.join(HEADER).exists());
}

#[gpui_kit::test]
fn what_changes_before_the_folder_is_locked_keeps_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, "changed");
    let safe = undo(&mut rig);
    testing::click(&mut rig.visual, "confirm-ok");
    rig.until_there("fg-protect-delete");
    // A program saves once more while the question is asked.
    fs::remove_file(rig.root.join("Safe (not protected)").join("one.txt")).expect("it goes");
    let before = testing::notices(&mut rig.visual);
    testing::click(&mut rig.visual, "fg-protect-delete");
    rig.until("it is said", |visual| testing::notices(visual) > before);
    assert!(safe.join(HEADER).exists() && !rig.is_open());
}

#[gpui_kit::test]
fn without_its_protection_a_folder_is_an_ordinary_one_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, "undo");
    let safe = undo(&mut rig);
    testing::click(&mut rig.visual, "confirm-ok");
    rig.until_there("fg-protect-delete");
    assert!(safe.join(HEADER).exists());
    testing::click(&mut rig.visual, "fg-protect-delete");
    rig.until("it is an ordinary folder", |_| safe.join("one.txt").exists());
    assert!(!safe.join(HEADER).exists() && !rig.is_open());
}

#[gpui_kit::test]
fn another_password_takes_the_old_one_or_the_recovery_key(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, "password").with_safe();
    let safe = rig.root.join("Safe");
    let dialog = rig.visual.update(|window, cx| password::show(safe.clone(), window, cx));
    frame(&mut rig.visual);
    let [old, new, again] = rig.visual.update(|_, cx| dialog.read(cx).boxes.clone());
    type_all(
        &mut rig.visual,
        &[
            (&old, "wrong horse"),
            (&new, "battery staple"),
            (&again, "battery staple"),
        ],
    );
    testing::click(&mut rig.visual, "fg-locked-password-go");
    rig.until_there("fg-locked-password-wrong");
    assert!(Tree::open(&safe, PASSWORD).is_ok());
    type_all(&mut rig.visual, &[(&old, PASSWORD)]);
    testing::click(&mut rig.visual, "fg-locked-password-go");
    rig.until("the dialog goes", |visual| {
        !testing::has_id(visual, "fg-locked-password")
    });
    assert!(Tree::open(&safe, PASSWORD).is_err() && Tree::open(&safe, "battery staple").is_ok());
}
