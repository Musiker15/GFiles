use super::Dir;
use crate::compatibility::{SET_COMPATIBILITY, worker_args, worker_under};
use crate::{
    Colors, DpiBy, DpiFrom, Flag, Layers, Mode, about, compatibility_worker, copy_layers, is_outdated, layers, parse,
    set_layers,
};
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use windows_registry::{CURRENT_USER, Key};

/// A key of the test's own in place of that of the user, gone when it is dropped.
struct Own(String, Key);

impl Own {
    fn new(name: &str) -> Self {
        let path = format!(r"Software\GFilesTest-{name}-{}", std::process::id());
        let key = CURRENT_USER.create(&path).unwrap();
        Self(path, key)
    }
}

impl Drop for Own {
    fn drop(&mut self) {
        CURRENT_USER.remove_tree(&self.0).unwrap();
    }
}

#[test]
fn the_words_of_windows_are_understood() {
    let read = parse("~ RUNASADMIN WIN7RTM GDIDPISCALING DPIUNAWARE");
    assert_eq!(read.mode, Mode::Seven);
    assert_eq!(read.dpi_by, DpiBy::SystemEnhanced);
    assert_eq!((read.colors, read.dpi_from), (Colors::All, DpiFrom::None));
    let on: Vec<Flag> = Flag::ALL.into_iter().filter(|flag| read.has(*flag)).collect();
    assert_eq!(on, [Flag::Admin]);
    // Each is written as it is read.
    for (text, by) in [
        ("~ GDIDPISCALING", DpiBy::Advanced),
        ("~ HIGHDPIAWARE", DpiBy::Application),
        ("~ DPIUNAWARE", DpiBy::System),
    ] {
        assert_eq!(parse(text).dpi_by, by);
        assert_eq!(parse(text).to_string(), text);
    }
    let mut all = parse("");
    all.mode = Mode::VistaSp2;
    all.colors = Colors::Sixteen;
    all.dpi_from = DpiFrom::Start;
    all.dpi_by = DpiBy::SystemEnhanced;
    for flag in Flag::ALL {
        all.set(flag, true);
    }
    let text = "~ VISTASP2 16BITCOLOR PERPROCESSSYSTEMDPIFORCEON GDIDPISCALING DPIUNAWARE 640X480 \
                DISABLEDXMAXIMIZEDWINDOWEDMODE RUNASADMIN REGISTERAPPRESTART";
    assert_eq!(all.to_string(), text);
    assert_eq!(parse(text).to_string(), text);
}

#[test]
fn unknown_words_stay() {
    let mut read = parse("~ WINXPSP3 RUNASADMIN IGNOREFREELIBRARY");
    assert_eq!((read.mode, read.other_mode()), (Mode::Other, Some("WINXPSP3")));
    read.set(Flag::Admin, false);
    assert_eq!(read.to_string(), "~ WINXPSP3 IGNOREFREELIBRARY");
    // Another Windows takes the place of the one that isn't offered, and of nothing else.
    read.mode = Mode::Eight;
    assert_eq!(read.to_string(), "~ IGNOREFREELIBRARY WIN8RTM");
    read.mode = Mode::None;
    assert_eq!(read.to_string(), "~ IGNOREFREELIBRARY");
}

#[test]
fn nothing_chosen_removes_the_value() {
    let own = Own::new("nothing");
    let program = Path::new(r"C:\Games\ä b.exe");
    assert_eq!(layers(&own.1, program).unwrap(), Layers::default());
    // There is nothing to remove yet.
    set_layers(&own.1, program, &Layers::default()).unwrap();
    set_layers(&own.1, program, &parse("~ RUNASADMIN")).unwrap();
    let mut read = layers(&own.1, program).unwrap();
    assert!(read.has(Flag::Admin));
    read.set(Flag::Admin, false);
    set_layers(&own.1, program, &read).unwrap();
    let key = own
        .1
        .open(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers")
        .unwrap();
    assert_eq!(key.values().unwrap().count(), 0);
}

#[test]
fn another_program_keeps_its_value() {
    let own = Own::new("another");
    let (one, other) = (Path::new(r"C:\one.exe"), Path::new(r"C:\other.exe"));
    set_layers(&own.1, one, &parse("~ 256COLOR")).unwrap();
    set_layers(&own.1, other, &parse("~ WIN7RTM")).unwrap();
    set_layers(&own.1, one, &Layers::default()).unwrap();
    assert_eq!(layers(&own.1, one).unwrap(), Layers::default());
    assert_eq!(layers(&own.1, other).unwrap().mode, Mode::Seven);
}

fn program_of(path: &Path) -> Option<PathBuf> {
    about(path).unwrap().program
}

#[test]
fn a_shortcut_to_a_program_has_the_page_of_its_target() {
    use glint_win::shell::Shortcut;
    let dir = Dir::new("program");
    let program = dir.file("Old Game.EXE", "");
    assert_eq!(program_of(&program), Some(program.clone()));
    glint_win::com::mta();
    let link = dir.join("game.lnk");
    let led = |target: &Path| {
        let shortcut = Shortcut::new().unwrap();
        shortcut.set_target(target).unwrap();
        shortcut.save(&link).unwrap();
        program_of(&link)
    };
    assert_eq!(led(&program), Some(program.clone()));
    assert_eq!(led(&dir.file("words.txt", "")), None);
    // What it leads to isn't looked for.
    std::fs::remove_file(&program).unwrap();
    assert_eq!(led(&program), Some(program));
}

#[test]
fn a_batch_file_has_no_compatibility_page() {
    let dir = Dir::new("batch");
    assert_eq!(program_of(&dir.file("run.bat", "")), None);
    assert_eq!(program_of(&dir.folder("folder.exe")), None);
}

#[test]
fn a_renamed_program_runs_as_it_did_and_so_it_does_under_its_old_name() {
    let own = Own::new("moved");
    let (from, to) = (Path::new(r"C:\Apps\old.exe"), Path::new(r"C:\Apps\new.exe"));
    copy_layers(&own.1, from, to).unwrap();
    assert_eq!(
        layers(&own.1, to).unwrap(),
        Layers::default(),
        "there is nothing to take along"
    );
    let kept = parse("~ WIN7RTM RUNASADMIN IGNOREFREELIBRARY");
    set_layers(&own.1, from, &kept).unwrap();
    copy_layers(&own.1, from, to).unwrap();
    assert_eq!(layers(&own.1, to).unwrap(), kept, "the words nobody here knows too");
    // Undo gives the old name back.
    assert_eq!(layers(&own.1, from).unwrap(), kept);
    // Windows doesn't tell these two names apart.
    copy_layers(&own.1, from, Path::new(r"C:\Apps\OLD.exe")).unwrap();
    assert_eq!(layers(&own.1, from).unwrap(), kept);
}

/// `ERROR_INVALID_PARAMETER`.
const WRONG: Option<i32> = Some(87);

/// What the start for all users comes to with `args`, where those are kept under a key of the test's own.
fn started(own: &Own, args: &[&str]) -> Option<i32> {
    worker_under(&own.1, args.iter().map(OsString::from))
}

#[test]
fn the_worker_for_all_users_sets_and_removes() {
    let own = Own::new("worker");
    let program = Path::new(r"C:\Old games\ä b.exe");
    // As it is started, and with what was there.
    let set = |before: &str, after: &str| {
        let args = worker_args(program, &parse(before), &parse(after));
        worker_under(&own.1, args)
    };
    assert_eq!(set("", "~ WIN7RTM RUNASADMIN"), Some(0));
    let kept = layers(&own.1, program).unwrap();
    assert_eq!((kept.mode, kept.has(Flag::Admin)), (Mode::Seven, true));
    assert_eq!(set("~ WIN7RTM RUNASADMIN", ""), Some(0));
    assert_eq!(layers(&own.1, program).unwrap(), Layers::default());
}

/// Windows' own dialog may be open beside ours, and the prompt may wait for long.
#[test]
fn the_worker_for_all_users_leaves_what_has_changed_meanwhile() {
    let own = Own::new("worker-changed");
    let (path, program) = (r"C:\a.exe", Path::new(r"C:\a.exe"));
    set_layers(&own.1, program, &parse("~ WIN8RTM")).unwrap();
    let set = |before: &str| started(&own, &[SET_COMPATIBILITY, before, "~ RUNASADMIN", path]).unwrap();
    for before in ["", "~ WIN7RTM", "~ WIN8RTM 256COLOR"] {
        assert!(is_outdated(&io::Error::from_raw_os_error(set(before))), "{before}");
    }
    assert_eq!(layers(&own.1, program).unwrap().to_string(), "~ WIN8RTM");
    assert_eq!(set("~ WIN8RTM"), 0);
    assert!(!is_outdated(&io::Error::from_raw_os_error(5)));
}

#[test]
fn the_worker_for_all_users_takes_only_its_own_arguments() {
    let own = Own::new("worker-args");
    let (set, text, path) = (SET_COMPATIBILITY, "~ WIN7RTM", r"C:\a.exe");
    for other in [
        &[][..],
        &[path],
        &[path, set, "", text],
        &["--set-owner", "", text, path],
    ] {
        assert_eq!(started(&own, other), None, "{other:?}");
    }
    for broken in [
        &[set][..],
        &[set, text],
        &[set, text, path],
        &[set, "", text, path, path],
        // Which folder is the current one is nothing an administrator's start goes by.
        &[set, "", text, "a.exe"],
        &[set, "", text, r"\a.exe"],
        &[set, "", text, r"C:\a.txt"],
        &[set, "", text, ""],
        // Not as this app writes it.
        &[set, "", "WIN7RTM", path],
        &[set, "", "~  WIN7RTM", path],
        &[set, "", "~", path],
    ] {
        assert_eq!(started(&own, broken), WRONG, "{broken:?}");
    }
    assert_eq!(layers(&own.1, Path::new(path)).unwrap(), Layers::default());
    // The real one leaves what isn't its own alone as well.
    assert_eq!(compatibility_worker([OsString::from(path)]), None);
}

#[test]
fn a_word_nobody_knows_stays_for_all_users_and_never_comes_in() {
    let own = Own::new("worker-words");
    let (path, program) = (r"C:\a.exe", Path::new(r"C:\a.exe"));
    let set = |before: &str, text: &str| started(&own, &[SET_COMPATIBILITY, before, text, path]);
    for new in ["~ IGNOREFREELIBRARY WIN7RTM", "~ WINXPSP3", "# WIN7RTM", "~ !! WIN7RTM"] {
        assert_eq!(set("", new), WRONG, "{new}");
    }
    // Nor does it by saying that it is there.
    let said = set("~ WINXPSP3", "~ WINXPSP3").unwrap();
    assert!(is_outdated(&io::Error::from_raw_os_error(said)));
    assert_eq!(layers(&own.1, program).unwrap(), Layers::default());

    let old = "# WINXPSP3 IgnoreFreeLibrary";
    set_layers(&own.1, program, &parse(old)).unwrap();
    assert_eq!(set(old, "# WINXPSP3 IgnoreFreeLibrary RUNASADMIN"), Some(0));
    assert_eq!(
        set("# WINXPSP3 IgnoreFreeLibrary RUNASADMIN", "# IgnoreFreeLibrary WIN8RTM"),
        Some(0)
    );
    assert_eq!(
        layers(&own.1, program).unwrap().to_string(),
        "# IgnoreFreeLibrary WIN8RTM"
    );
}

#[test]
fn another_program_gets_only_the_words_that_are_known() {
    let known = |text: &str| parse(text).known_only().to_string();
    assert_eq!(known("# WIN7RTM IGNOREFREELIBRARY RUNASADMIN"), "~ WIN7RTM RUNASADMIN");
    assert_eq!(known("~ WINXPSP3 256COLOR"), "~ 256COLOR");
    assert_eq!(known("~ IGNOREFREELIBRARY"), "");
}

/// The worker takes only what this app writes, so that has to be read back as the same.
#[test]
fn what_is_written_is_read_back_word_for_word() {
    for text in [
        "",
        "~",
        "WIN7RTM",
        "$ ~ RUNASADMIN RUNASADMIN",
        "~ VISTARTM WIN7RTM WINXPSP3",
        "~  FOO\tfoo FOO",
        "~ GDIDPISCALING HIGHDPIAWARE DPIUNAWARE",
        "# win8rtm 256color 16BITCOLOR",
    ] {
        let written = parse(text).to_string();
        assert_eq!(parse(&written).to_string(), written, "{text}");
        let mut changed = parse(text);
        changed.set(Flag::Restart, true);
        changed.mode = Mode::Eight;
        let written = changed.to_string();
        assert_eq!(parse(&written).to_string(), written, "{text}");
    }
}
