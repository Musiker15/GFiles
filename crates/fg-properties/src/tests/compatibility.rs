use super::Dir;
use crate::{Colors, DpiBy, DpiFrom, Flag, Layers, Mode, about, copy_layers, layers, parse, set_layers};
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
