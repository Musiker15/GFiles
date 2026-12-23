use super::Dir;
use crate::{Library, LibraryFile, Page, about, libraries_in, library, pages, subject, write_library};
use std::path::{Path, PathBuf};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
use windows::Win32::UI::Shell::{
    IShellItem, IShellLibrary, LOF_DEFAULT, LOF_MASK_ALL, LOF_PINNEDTONAVPANE, LSF_FAILIFTHERE,
    SHCreateItemFromParsingName, ShellLibrary,
};
use windows::core::HSTRING;

const ICON: &str = "imageres.dll,-1005";

/// A library in `dir` that shows `folders` and has an icon of its own.
fn made(dir: &Dir, folders: &[&Path]) -> PathBuf {
    named(dir, "Work", folders, true)
}

/// The same under this `name`. File Explorer shows it `at_the_side`, or not.
fn named(dir: &Path, name: &str, folders: &[&Path], at_the_side: bool) -> PathBuf {
    let _apartment = glint_win::com::Sta::enter().unwrap();
    // SAFETY: a new object, and texts that end in a zero.
    unsafe {
        let library: IShellLibrary = CoCreateInstance(&ShellLibrary, None, CLSCTX_INPROC_SERVER).unwrap();
        let item = |path: &Path| -> IShellItem { SHCreateItemFromParsingName(&HSTRING::from(path), None).unwrap() };
        for folder in folders {
            library.AddFolder(&item(folder)).unwrap();
        }
        library.SetIcon(&HSTRING::from(ICON)).unwrap();
        let options = if at_the_side { LOF_PINNEDTONAVPANE } else { LOF_DEFAULT };
        library.SetOptions(LOF_MASK_ALL, options).unwrap();
        library.Save(&item(dir), &HSTRING::from(name), LSF_FAILIFTHERE).unwrap();
    }
    dir.join(format!("{name}.library-ms"))
}

fn icon_of(path: &Path) -> String {
    let _apartment = glint_win::com::Sta::enter().unwrap();
    // SAFETY: a new object that reads a file, and a text that is freed once.
    unsafe {
        let library: IShellLibrary = CoCreateInstance(&ShellLibrary, None, CLSCTX_INPROC_SERVER).unwrap();
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None).unwrap();
        library.LoadLibraryFromItem(&item, 0).unwrap();
        let icon = library.GetIcon().unwrap();
        let text = icon.to_string().unwrap();
        CoTaskMemFree(Some(icon.as_ptr().cast()));
        text
    }
}

#[test]
fn a_library_has_two_pages() {
    let dir = Dir::new("library-pages");
    let path = made(&dir, &[&dir.folder("one")]);
    let item = about(&path).unwrap();
    assert_eq!(item.name, "Work");
    let subject = subject(vec![path]).unwrap();
    assert_eq!(pages(&subject, &[item]), [Page::General, Page::Library]);
}

#[test]
fn a_file_that_is_no_library_is_a_file() {
    let dir = Dir::new("library-broken");
    let path = dir.file("Work.library-ms", "no library");
    assert!(library(&path).is_err());
    let item = about(&path).unwrap();
    assert_eq!((item.library, item.name.as_str()), (None, "Work.library-ms"));
}

#[test]
fn a_library_tells_its_folders_and_the_default() {
    let dir = Dir::new("library-read");
    let (one, two) = (dir.folder("one"), dir.folder("two"));
    let path = made(&dir, &[&one, &two]);
    let read = Library {
        folders: vec![one.clone(), two],
        default: Some(one),
    };
    assert_eq!(library(&path).unwrap(), read);
}

#[test]
fn a_folder_added_is_read_back_and_the_icon_stays() {
    let dir = Dir::new("library-add");
    let (one, two) = (dir.folder("one"), dir.folder("two"));
    let path = made(&dir, &[&one]);
    let before = library(&path).unwrap();
    let mut after = before.clone();
    after.folders.push(two);
    write_library(&path, &before, &after).unwrap();
    assert_eq!(library(&path).unwrap(), after);
    assert_eq!(icon_of(&path), ICON);
}

#[test]
fn a_new_default_is_kept() {
    let dir = Dir::new("library-default");
    let (one, two) = (dir.folder("one"), dir.folder("two"));
    let path = made(&dir, &[&one, &two]);
    let before = library(&path).unwrap();
    // The old one goes in the same step.
    let after = Library {
        folders: vec![two.clone()],
        default: Some(two),
    };
    write_library(&path, &before, &after).unwrap();
    assert_eq!(library(&path).unwrap(), after);
}

#[test]
fn a_folder_that_is_gone_stays_in_the_library() {
    let dir = Dir::new("library-gone");
    let (one, gone, new) = (dir.folder("one"), dir.folder("gone"), dir.folder("new"));
    let path = made(&dir, &[&one, &gone]);
    std::fs::remove_dir(&gone).unwrap();
    let before = library(&path).unwrap();
    assert_eq!(before.folders, [one.clone(), gone.clone()]);
    let mut after = before.clone();
    after.folders.push(new.clone());
    write_library(&path, &before, &after).unwrap();
    assert_eq!(library(&path).unwrap().folders, [one.clone(), gone, new.clone()]);
    // It can be taken out as well.
    let last = Library {
        folders: vec![one, new],
        ..after.clone()
    };
    write_library(&path, &after, &last).unwrap();
    assert_eq!(library(&path).unwrap(), last);
}

#[test]
fn what_another_app_added_meanwhile_stays() {
    let dir = Dir::new("library-meanwhile");
    let (one, two, three) = (dir.folder("one"), dir.folder("two"), dir.folder("three"));
    let path = made(&dir, &[&one]);
    let before = library(&path).unwrap();
    let with = |new: &PathBuf| Library {
        folders: vec![one.clone(), new.clone()],
        default: Some(one.clone()),
    };
    write_library(&path, &before, &with(&two)).unwrap();
    write_library(&path, &before, &with(&three)).unwrap();
    assert_eq!(library(&path).unwrap().folders, [one.clone(), two, three]);
}

fn names(folder: &Path) -> Vec<String> {
    let found = libraries_in(folder).unwrap();
    found.into_iter().map(|library| library.name).collect()
}

#[test]
fn libraries_are_read_by_name_without_hidden_ones() {
    let dir = Dir::new("libraries-names");
    let one = dir.folder("one");
    for name in ["Work 10", "work 9", "Attic"] {
        named(&dir, name, &[&one], true);
    }
    named(&dir, "Aside", &[&one], false);
    let hidden = named(&dir, "Hidden", &[&one], true);
    glint_win::files::set_attributes(&hidden, glint_model::entries::attr::HIDDEN).unwrap();
    dir.file("Notes.txt", "no library");
    assert_eq!(names(&dir), ["Attic", "work 9", "Work 10"]);
    let first = libraries_in(&dir).unwrap().swap_remove(0);
    let shows = Library {
        folders: vec![one.clone()],
        default: Some(one),
    };
    assert_eq!(
        first,
        LibraryFile {
            path: dir.join("Attic.library-ms"),
            name: "Attic".into(),
            shows
        }
    );
}

#[test]
fn a_library_without_folders_is_left_out() {
    let dir = Dir::new("libraries-empty");
    named(&dir, "Empty", &[], true);
    named(&dir, "Full", &[&dir.folder("one")], true);
    assert_eq!(names(&dir), ["Full"]);
}

#[test]
fn a_broken_library_file_doesnt_hide_the_others() {
    let dir = Dir::new("libraries-broken");
    dir.file("Broken.library-ms", "no library");
    named(&dir, "Whole", &[&dir.folder("one")], true);
    assert_eq!(names(&dir), ["Whole"]);
}
