use super::Dir;
use crate::{Combined, about, combine};
use glint_model::entries::attr;
use glint_win::files::set_attributes;

#[test]
fn different_attributes_are_neither_on_nor_off() {
    let dir = Dir::new("combined");
    let (one, two) = (dir.file("a.txt", "a"), dir.file("b.txt", "b"));
    dir.file("b.txt:Zone.Identifier", "[ZoneTransfer]");
    set_attributes(&one, attr::HIDDEN).unwrap();
    let both = combine(&[about(&one).unwrap(), about(&two).unwrap()]);
    assert_eq!(both.hidden, None);
    assert_eq!(both.read_only, Some(false));
    assert_eq!(both.folder.as_deref(), Some(&*dir));
    assert_eq!(both.kind, Some(about(&one).unwrap().kind));
    assert_eq!(both.downloaded, 1);
    set_attributes(&two, attr::HIDDEN).unwrap();
    let both = combine(&[about(&one).unwrap(), about(&two).unwrap()]);
    assert_eq!(both.hidden, Some(true));
}

#[test]
fn different_types_and_places_are_none() {
    let dir = Dir::new("combined-places");
    let apart = [dir.file("a.txt", "a"), dir.file(r"one\b.zip", "b"), dir.folder("two")];
    let all = combine(&apart.map(|path| about(&path).unwrap()));
    assert_eq!((all.kind, all.folder), (None, None));
    assert_eq!(combine(&[]), Combined::default());
}
