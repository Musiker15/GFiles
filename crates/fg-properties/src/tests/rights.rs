use super::Dir;
use crate::{
    Entry, Reach, Rights, RightsError, Sid, Verdict, about, drive, holds, is_special, mask, press, rights, set_owner,
    write_details, write_entries, write_rights,
};
use std::path::Path;
use std::process::Command;
use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1, SE_FILE_OBJECT, SetNamedSecurityInfoW,
};
use windows::Win32::Security::{
    ACL, DACL_SECURITY_INFORMATION, GetSecurityDescriptorDacl, PROTECTED_DACL_SECURITY_INFORMATION,
    PSECURITY_DESCRIPTOR, SetFileSecurityW,
};
use windows::core::{BOOL, HSTRING};

/// Built-in groups that no file in a temporary folder has an entry for.
const USERS: &str = "S-1-5-32-545";
const GUESTS: &str = "S-1-5-32-546";

const ALL_IN_IT: Reach = Reach {
    folders: true,
    files: true,
    only_below: false,
    one_level: false,
};

fn sid(text: &str) -> Sid {
    Sid::parse(text).unwrap()
}

fn me() -> Sid {
    sid(&glint_win::security::user_sid().unwrap())
}

fn entry(who: &str, verdict: Verdict, mask: u32) -> Entry {
    Entry {
        who: sid(who),
        verdict,
        mask,
        reach: Reach::default(),
        inherited: false,
        raw: None,
    }
}

/// Changes rights as another app would.
fn icacls(path: &Path, args: &[&str]) {
    let done = Command::new("icacls").arg(path).args(args).output().unwrap();
    assert!(done.status.success(), "{done:?}");
}

/// Gives `path` the list `sddl`, and nothing from above.
fn set_list(path: &Path, sddl: &str) {
    let mut whole = PSECURITY_DESCRIPTOR::default();
    let (mut present, mut defaulted) = (BOOL(0), BOOL(0));
    let mut list: *mut ACL = std::ptr::null_mut();
    // SAFETY: the texts end in a zero, the calls write to locals, and what the first gives is freed after its last use.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            &HSTRING::from(sddl),
            SDDL_REVISION_1,
            &raw mut whole,
            None,
        )
        .unwrap();
        GetSecurityDescriptorDacl(whole, &raw mut present, &raw mut list, &raw mut defaulted).unwrap();
        SetNamedSecurityInfoW(
            &HSTRING::from(path),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            None,
            None,
            Some(list),
            None,
        )
        .ok()
        .unwrap();
        LocalFree(Some(HLOCAL(whole.0)));
    }
}

fn entries(rights: &Rights) -> &[Entry] {
    rights.entries.as_deref().unwrap()
}

/// The entries `path` has for `who`.
fn of(path: &Path, who: &str) -> Vec<Entry> {
    let all = rights(path).unwrap().entries.unwrap();
    all.into_iter().filter(|entry| entry.who.as_str() == who).collect()
}

/// Adds `new` to what `path` has.
fn add(path: &Path, new: Entry) {
    let before = rights(path).unwrap();
    let mut all = entries(&before).to_vec();
    all.insert(0, new);
    write_entries(path, &before, &all).unwrap();
}

#[test]
fn a_file_tells_its_owner_and_entries() {
    let dir = Dir::new("rights-read");
    let path = dir.file("a.txt", "a");
    icacls(&path, &["/grant", "*S-1-5-32-545:(R)"]);
    let found = rights(&path).unwrap();
    // An administrator's files may be the group's.
    assert!(found.owner == Some(me()) || found.owner == Some(sid("S-1-5-32-544")));
    assert!(found.may_change);
    assert_eq!(of(&path, USERS), [entry(USERS, Verdict::Allow, mask::READ)]);
    assert!(entries(&found).iter().any(|entry| entry.inherited));
    assert!(rights(&dir.join("gone")).is_err());
    assert!(about(&path).unwrap().keeps_rights);
    assert!(drive(Path::new(r"C:\")).unwrap().keeps_rights);
}

#[test]
fn an_entry_added_to_a_file_is_read_back() {
    let dir = Dir::new("rights-add");
    let path = dir.file("a.txt", "a");
    let new = entry(GUESTS, Verdict::Allow, mask::READ_EXECUTE);
    add(&path, new.clone());
    assert_eq!(of(&path, GUESTS), [new]);
    assert_eq!(std::fs::read(&path).unwrap(), b"a");
}

#[test]
fn the_inherited_entries_stay_inherited() {
    let dir = Dir::new("rights-inherit");
    let path = dir.file("folder/a.txt", "a");
    let folder = path.parent().unwrap();
    let before = rights(&path).unwrap();
    add(&path, entry(GUESTS, Verdict::Allow, mask::READ));
    let after = rights(&path).unwrap();
    let inherited = |rights: &Rights| -> Vec<Entry> {
        let all = entries(rights).iter();
        all.filter(|entry| entry.inherited).cloned().collect()
    };
    assert_ne!(inherited(&before), []);
    assert_eq!(inherited(&after), inherited(&before));
    // What is given above still comes.
    icacls(folder, &["/grant", "*S-1-5-32-545:(OI)(CI)(R)"]);
    let came = of(&path, USERS);
    assert!(came.len() == 1 && came[0].inherited, "{came:?}");
    assert_eq!(of(&path, GUESTS).len(), 1);
}

#[test]
fn a_new_entry_on_a_folder_reaches_what_is_in_it() {
    let dir = Dir::new("rights-reach");
    let file = dir.file("folder/below/a.txt", "a");
    let folder = dir.join("folder");
    let new = Entry {
        reach: ALL_IN_IT,
        ..entry(GUESTS, Verdict::Allow, mask::READ_EXECUTE)
    };
    add(&folder, new.clone());
    assert_eq!(of(&folder, GUESTS), [new]);
    let came = of(&file, GUESTS);
    assert!(came.len() == 1 && came[0].inherited, "{came:?}");
    assert_eq!(came[0].mask, mask::READ_EXECUTE);
}

#[test]
fn denials_come_before_permissions() {
    let dir = Dir::new("rights-order");
    let path = dir.file("a.txt", "a");
    let before = rights(&path).unwrap();
    let mut all = vec![
        entry(USERS, Verdict::Allow, mask::READ),
        entry(GUESTS, Verdict::Deny, mask::WRITE),
        entry(GUESTS, Verdict::Allow, 0),
    ];
    all.extend(entries(&before).iter().cloned());
    write_entries(&path, &before, &all).unwrap();
    let after = rights(&path).unwrap();
    let own: Vec<_> = entries(&after).iter().filter(|entry| !entry.inherited).collect();
    assert_eq!(own.len(), 2, "{own:?}");
    assert_eq!((own[0].verdict, own[1].verdict), (Verdict::Deny, Verdict::Allow));
    assert!(holds(own[0].mask, mask::WRITE));
    assert!(entries(&after).iter().skip(2).all(|entry| entry.inherited));
}

/// Windows asks for that with every ordinary opening.
#[test]
fn who_may_not_write_can_still_read() {
    let dir = Dir::new("rights-deny");
    let path = dir.file("a.txt", "a");
    add(&path, entry(me().as_str(), Verdict::Deny, mask::WRITE));
    assert_eq!(std::fs::read(&path).unwrap(), b"a");
    assert!(std::fs::write(&path, "b").is_err());
}

#[test]
fn rights_changed_meanwhile_are_not_overwritten() {
    let dir = Dir::new("rights-changed");
    let path = dir.file("a.txt", "a");
    let before = rights(&path).unwrap();
    icacls(&path, &["/grant", "*S-1-5-32-545:(R)"]);
    let wrote = write_entries(&path, &before, &[entry(GUESTS, Verdict::Allow, mask::READ)]);
    assert!(matches!(wrote, Err(RightsError::Changed)), "{wrote:?}");
    assert_eq!((of(&path, USERS).len(), of(&path, GUESTS).len()), (1, 0));
}

#[test]
fn an_entry_of_another_kind_keeps_its_bytes() {
    let dir = Dir::new("rights-kinds");
    let path = dir.file("a.txt", "a");
    let mine = me();
    set_list(
        &path,
        &format!(
            "D:(XD;;FW;;;WD;(Member_of {{SID(BG)}}))(A;;FA;;;{mine})(XA;;FR;;;WD;(Member_of {{SID(BA)}}))(A;;GR;;;BU)"
        ),
    );
    let before = rights(&path).unwrap();
    let special: Vec<_> = entries(&before).iter().filter_map(|entry| entry.raw.clone()).collect();
    assert_eq!(special.len(), 2, "{before:?}");
    assert!(special.iter().all(|bytes| bytes.len() > 20));
    add(&path, entry(GUESTS, Verdict::Deny, mask::WRITE));
    let after = rights(&path).unwrap();
    let kept: Vec<_> = entries(&after).iter().filter_map(|entry| entry.raw.clone()).collect();
    assert_eq!(kept, special);
    // A right of every kind of object is shown as that of files.
    assert_eq!(of(&path, USERS), [entry(USERS, Verdict::Allow, mask::READ)]);
    let order: Vec<_> = entries(&after).iter().map(|entry| entry.verdict).collect();
    let (deny, allow) = (Verdict::Deny, Verdict::Allow);
    assert_eq!(order, [deny, deny, allow, allow, allow]);
}

#[test]
fn the_last_entry_can_go_and_no_one_gets_everything() {
    let dir = Dir::new("rights-last");
    let path = dir.file("a.txt", "a");
    set_list(&path, &format!("D:(A;;FA;;;{})", me()));
    let before = rights(&path).unwrap();
    assert_eq!(entries(&before).len(), 1);
    write_entries(&path, &before, &[]).unwrap();
    let after = rights(&path).unwrap();
    assert_eq!(after.entries, Some(Vec::new()));
    assert!(std::fs::read(&path).is_err());
    // Whose file it is may still give rights.
    assert!(after.may_change);
    assert!(about(&path).unwrap().keeps_rights);
    write_entries(&path, &after, &[entry(me().as_str(), Verdict::Allow, mask::FULL)]).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"a");
}

/// Windows opens the folder with less then, and what is in it is still to be told.
#[test]
fn an_owner_locked_out_of_a_folder_lets_themselves_in() {
    let dir = Dir::new("rights-locked");
    let file = dir.file("folder/a.txt", "a");
    let folder = dir.join("folder");
    set_list(&folder, "D:");
    assert!(std::fs::read_dir(&folder).is_err());
    let before = rights(&folder).unwrap();
    let new = Entry {
        reach: ALL_IN_IT,
        ..entry(me().as_str(), Verdict::Allow, mask::FULL)
    };
    write_entries(&folder, &before, &[new]).unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), b"a");
    let came = of(&file, me().as_str());
    assert!(came.len() == 1 && came[0].inherited, "{came:?}");
}

#[test]
fn turning_a_right_off_takes_those_that_need_it() {
    use mask::{FULL, MODIFY, READ, READ_EXECUTE, WRITE};
    assert_eq!(press(FULL, MODIFY, false), READ_EXECUTE | WRITE);
    assert_eq!(press(MODIFY, READ, false), WRITE);
    assert_eq!(press(READ_EXECUTE, READ_EXECUTE, false), READ);
    assert_eq!(press(READ, READ, false), 0);
    assert_eq!(press(READ, WRITE, true), READ | WRITE);
    assert_eq!(press(0, FULL, true), FULL);
    for whole in [FULL, MODIFY, READ_EXECUTE, READ, WRITE, READ | WRITE] {
        assert!(!is_special(whole), "{whole:x}");
    }
    // Deleting, which none of the lower ones has.
    assert!(is_special(READ | 0x0001_0000));
    assert!(is_special(0x2));
}

#[test]
fn a_file_with_a_long_path_has_rights() {
    let dir = Dir::new("rights-long");
    let deep = format!("{}/", "d".repeat(50)).repeat(6);
    let path = dir.file(&format!("{deep}a.txt"), "a");
    assert!(path.as_os_str().len() > 300);
    let new = entry(GUESTS, Verdict::Allow, mask::READ);
    add(&path, new.clone());
    assert_eq!(of(&path, GUESTS), [new]);
}

#[test]
fn changing_the_owner_to_oneself_needs_no_approval() {
    let dir = Dir::new("rights-owner");
    let path = dir.file("a.txt", "a");
    let before = rights(&path).unwrap();
    set_owner(&path, &me()).unwrap();
    let after = rights(&path).unwrap();
    assert_eq!(after.owner, Some(me()));
    assert_eq!(after.entries, before.entries);
    let system = set_owner(&path, &sid("S-1-5-18"));
    if !glint_win::process::is_admin() {
        assert!(system.is_err());
    }
}

/// What denies is kept without the right to wait for a file, which every opening asks for.
#[test]
fn a_denial_turned_around_lets_the_file_be_opened() {
    let dir = Dir::new("rights-turned");
    let path = dir.file("a.txt", "x");
    set_list(&path, &format!("D:(D;;0x0200a9;;;{0})(A;;0x1c0000;;;{0})", me()));
    assert!(std::fs::read(&path).is_err());
    let before = rights(&path).unwrap();
    let mut after = before.entries.clone().unwrap();
    after[0].verdict = Verdict::Allow;
    write_entries(&path, &before, &after[..1]).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"x");
}

#[test]
fn a_list_in_another_order_says_the_same() {
    let list = |entries: &[Entry]| {
        let mut rights = Rights::default();
        rights.entries = Some(entries.to_vec());
        rights
    };
    let (users, guests) = (
        entry(USERS, Verdict::Allow, mask::READ),
        entry(GUESTS, Verdict::Deny, mask::READ),
    );
    let both = list(&[users.clone(), guests.clone()]);
    assert!(both.say_the_same_as(&list(&[guests.clone(), users.clone()])));
    assert!(!both.say_the_same_as(&list(&[users.clone(), users.clone()])));
    assert!(!both.say_the_same_as(&list(std::slice::from_ref(&users))));
    assert!(
        !both.say_the_same_as(&Rights::default()),
        "without a list everyone may do everything"
    );
    assert!(!list(&[users]).say_the_same_as(&list(&[guests])));
}

/// Windows Server 2025 leaves such a list when it replaces a file: each inherited entry is there a second time, as the
/// file's own.
#[test]
fn a_list_that_windows_doubled_says_the_same() {
    let dir = Dir::new("rights-doubled");
    let path = dir.file("a.txt", "x");
    let before = rights(&path).unwrap();
    let above = entries(&before);
    let is_all = |entry: &Entry| entry.inherited && (entry.verdict, entry.mask) == (Verdict::Allow, mask::FULL);
    assert!(!above.is_empty() && above.iter().all(is_all), "{above:?}");
    for entry in above {
        icacls(&path, &["/grant", &format!("*{}:F", entry.who.as_str())]);
    }
    let now = rights(&path).unwrap();
    assert_eq!(entries(&now).len(), 2 * above.len(), "{now:?}");
    assert!(now.say_the_same_as(&before));

    let denied = entry(GUESTS, Verdict::Deny, mask::WRITE);
    let mut wanted = above.to_vec();
    wanted.insert(0, denied.clone());
    write_entries(&path, &now, &wanted).unwrap();
    let after = rights(&path).unwrap();
    let own: Vec<_> = entries(&after).iter().filter(|entry| !entry.inherited).collect();
    assert!(
        matches!(own[..], [one] if one.who == denied.who && one.verdict == Verdict::Deny),
        "{own:?}"
    );
    assert_eq!(entries(&after).len(), above.len() + 1);
}

/// Whatever Windows does to the list as it replaces the picture.
#[test]
fn a_new_title_leaves_what_the_rights_say() {
    let dir = Dir::new("rights-title");
    let path = dir.join("a.jpg");
    image::RgbImage::new(8, 8).save(&path).unwrap();
    let before = rights(&path).unwrap();
    let failed = write_details(&path, &[("System.Title", Some("New".into()))]);
    assert!(failed.is_empty(), "{failed:?}");
    let now = rights(&path).unwrap();
    assert!(now.say_the_same_as(&before), "{before:?}\n{now:?}");
}

#[test]
fn only_a_second_one_of_an_inherited_entry_says_nothing_new() {
    let list = |entries: &[&Entry]| {
        let mut rights = Rights::default();
        rights.entries = Some(entries.iter().copied().cloned().collect());
        rights
    };
    let own = entry(USERS, Verdict::Allow, mask::READ);
    let above = Entry {
        inherited: true,
        ..own.clone()
    };
    let more = entry(USERS, Verdict::Allow, mask::WRITE);
    let before = list(&[&above]);
    assert!(list(&[&own, &above]).say_the_same_as(&before));
    assert!(!list(&[&own]).say_the_same_as(&before), "it isn't inherited any more");
    assert!(!list(&[&own, &own, &above]).say_the_same_as(&before));
    assert!(!list(&[&above, &above]).say_the_same_as(&before));
    assert!(!list(&[&more, &above]).say_the_same_as(&before));
    assert!(!before.say_the_same_as(&list(&[&own, &above])), "the own one is gone");
    let both = list(&[&own, &above]);
    assert!(both.say_the_same_as(&both));
}

/// Turns what comes to `path` from above `on` or off, and leaves the entries to what that does.
fn inherit(path: &Path, on: bool) {
    let before = rights(path).unwrap();
    write_rights(path, &before, entries(&before), !on).unwrap();
}

fn own(all: &[Entry]) -> Vec<Entry> {
    all.iter().cloned().map(Entry::into_own).collect()
}

#[test]
fn without_inheritance_everyone_keeps_what_they_had() {
    let dir = Dir::new("rights-off");
    let path = dir.file("folder/a.txt", "a");
    add(&path, entry(GUESTS, Verdict::Allow, mask::READ));
    let before = rights(&path).unwrap();
    assert!(!before.protected && entries(&before).iter().any(|entry| entry.inherited));
    inherit(&path, false);
    let after = rights(&path).unwrap();
    assert!(after.protected);
    assert_eq!(entries(&after), own(entries(&before)));
    assert_eq!(std::fs::read(&path).unwrap(), b"a");
    // What is given above doesn't come any more.
    icacls(path.parent().unwrap(), &["/grant", "*S-1-5-32-545:(OI)(CI)(R)"]);
    assert_eq!(of(&path, USERS), []);
}

#[test]
fn with_inheritance_again_the_own_entries_stay_and_those_above_come() {
    let dir = Dir::new("rights-on");
    let path = dir.file("folder/a.txt", "a");
    let mine = entry(me().as_str(), Verdict::Allow, mask::FULL);
    set_list(&path, &format!("D:(A;;FA;;;{})", me()));
    let before = rights(&path).unwrap();
    assert!(before.protected);
    icacls(path.parent().unwrap(), &["/grant", "*S-1-5-32-545:(OI)(CI)(R)"]);
    assert_eq!(of(&path, USERS), []);
    inherit(&path, true);
    let after = rights(&path).unwrap();
    assert!(!after.protected);
    assert!(entries(&after).contains(&mine), "{after:?}");
    let came = of(&path, USERS);
    assert!(came.len() == 1 && came[0].inherited, "{came:?}");
}

/// A folder gives on what it had from above, and nobody in it notices.
#[test]
fn a_folder_without_inheritance_gives_on_what_it_had() {
    let dir = Dir::new("rights-off-folder");
    let file = dir.file("top/folder/below/a.txt", "a");
    let (top, folder) = (dir.join("top"), dir.join("top/folder"));
    icacls(&top, &["/grant", "*S-1-5-32-546:(OI)(CI)(R)"]);
    let before = rights(&file).unwrap();
    inherit(&folder, false);
    assert!(rights(&folder).unwrap().protected);
    let after = rights(&file).unwrap();
    assert!(!after.protected);
    assert_eq!(after.entries, before.entries);
    icacls(&top, &["/grant", "*S-1-5-32-545:(OI)(CI)(R)"]);
    assert_eq!(of(&file, USERS), []);
    inherit(&folder, true);
    assert_eq!(of(&file, USERS).len(), 1);
}

#[test]
fn what_denied_from_above_denies_as_the_items_own() {
    let dir = Dir::new("rights-off-deny");
    let path = dir.file("folder/a.txt", "a");
    icacls(path.parent().unwrap(), &["/deny", "*S-1-5-32-546:(OI)(CI)(W)"]);
    add(&path, entry(USERS, Verdict::Allow, mask::READ));
    let before = rights(&path).unwrap();
    assert_eq!(entries(&before)[0].verdict, Verdict::Allow);
    inherit(&path, false);
    let after = rights(&path).unwrap();
    assert_eq!(entries(&after)[0].verdict, Verdict::Deny);
    assert!(after.say_the_same_as(&{
        let mut wanted = before.clone();
        wanted.protected = true;
        wanted.entries = Some(own(entries(&before)));
        wanted
    }));
}

/// Such an entry is kept as its bytes, and they say where it is from too.
#[test]
fn an_entry_of_another_kind_from_above_becomes_the_items_own() {
    let dir = Dir::new("rights-off-kinds");
    let path = dir.file("folder/a.txt", "a");
    set_list(
        path.parent().unwrap(),
        &format!("D:(A;OICI;FA;;;{})(XA;OICI;FR;;;WD;(Member_of {{SID(BA)}}))", me()),
    );
    let before = rights(&path).unwrap();
    let special = |rights: &Rights| {
        let all = entries(rights).iter();
        let found: Vec<_> = all.filter(|entry| entry.raw.is_some()).cloned().collect();
        found
    };
    assert!(matches!(&special(&before)[..], [one] if one.inherited), "{before:?}");
    inherit(&path, false);
    let after = rights(&path).unwrap();
    assert_eq!(special(&after), own(&special(&before)));
    assert!(entries(&after).iter().all(|entry| !entry.inherited));
}

/// The list alone can be the same with it and without.
#[test]
fn inheritance_changed_meanwhile_is_noticed() {
    let dir = Dir::new("rights-off-changed");
    let path = dir.file("folder/a.txt", "a");
    // For the folder alone, so that nothing comes from it.
    set_list(path.parent().unwrap(), &format!("D:(A;;FA;;;{})", me()));
    add(&path, entry(me().as_str(), Verdict::Allow, mask::FULL));
    let before = rights(&path).unwrap();
    assert!(!before.protected);
    inherit(&path, false);
    let now = rights(&path).unwrap();
    assert_eq!(now.entries, before.entries);
    assert!(!now.has_the_list_of(&before) && !now.say_the_same_as(&before));
    let wrote = write_entries(&path, &before, &[]);
    assert!(matches!(wrote, Err(RightsError::Changed)), "{wrote:?}");
}

/// Windows opens it with less then, and still has to see that it is no folder: what is given to folders alone is none of
/// its business, and what is given to files is for the file itself.
#[test]
fn an_owner_locked_out_gets_what_is_given_above() {
    let dir = Dir::new("rights-on-locked");
    let (path, other) = (dir.file("folder/a.txt", "a"), dir.file("folder/b.txt", "b"));
    set_list(
        path.parent().unwrap(),
        &format!("D:(A;OICI;FA;;;{})(A;CI;FA;;;BG)(A;OI;FR;;;BU)", me()),
    );
    let wanted = rights(&other).unwrap().entries;
    set_list(&path, "D:");
    assert!(std::fs::read(&path).is_err());
    inherit(&path, true);
    assert_eq!(rights(&path).unwrap().entries, wanted);
    assert_eq!(of(&path, GUESTS), []);
    assert!(matches!(&of(&path, USERS)[..], [one] if one.reach == Reach::default()));
    assert_eq!(std::fs::read(&path).unwrap(), b"a");
}

/// Lets this user into the folder of `path` again, for it to be deleted.
fn let_in(path: &Path) {
    set_list(path.parent().unwrap(), &format!("D:(A;OICI;FA;;;{})", me()));
}

/// Nobody the folder above names is this user, so that Windows doesn't even say that the file is one.
const STRANGERS: &str = "D:(A;CI;FA;;;BG)(A;OI;FR;;;PU)";

#[test]
fn an_owner_locked_out_from_above_keeps_what_is_for_files() {
    let dir = Dir::new("rights-locked-above");
    let (path, other) = (dir.file("folder/a.txt", "a"), dir.file("folder/b.txt", "b"));
    set_list(path.parent().unwrap(), STRANGERS);
    let wanted = rights(&other).unwrap().entries.unwrap();
    assert!(!wanted.is_empty() && std::fs::read(&path).is_err());
    let mine = entry(me().as_str(), Verdict::Allow, mask::FULL);
    add(&path, mine.clone());
    let after = rights(&path).unwrap();
    assert!(!after.protected);
    assert_eq!(entries(&after)[0], mine);
    assert_eq!(entries(&after)[1..], wanted);
    assert_eq!(std::fs::read(&path).unwrap(), b"a");
    let_in(&path);
}

/// What lets the user see the file in between is gone in the end.
#[test]
fn an_owner_locked_out_from_above_can_switch_inheritance_on() {
    let dir = Dir::new("rights-on-strangers");
    let (path, other) = (dir.file("folder/a.txt", "a"), dir.file("folder/b.txt", "b"));
    set_list(path.parent().unwrap(), STRANGERS);
    let wanted = rights(&other).unwrap().entries;
    set_list(&path, "D:");
    inherit(&path, true);
    let after = rights(&path).unwrap();
    assert!(!after.protected);
    assert_eq!(after.entries, wanted);
    // So can one who denies themselves everything.
    set_list(&path, &format!("D:(D;;FA;;;{})", me()));
    inherit(&path, true);
    let after = rights(&path).unwrap();
    assert!(!after.protected && entries(&after)[0].verdict == Verdict::Deny);
    assert_eq!(Some(entries(&after)[1..].to_vec()), wanted);
    let_in(&path);
}

/// Windows calls it protected, where only the sign that the list goes by the folder above is missing.
#[test]
fn a_list_that_only_looks_protected_gets_nothing_from_above() {
    let dir = Dir::new("rights-looks");
    let path = dir.file("folder/a.txt", "a");
    icacls(path.parent().unwrap(), &["/grant", "*S-1-5-32-545:(OI)(CI)(R)"]);
    let mine = entry(me().as_str(), Verdict::Allow, mask::FULL);
    set_raw_list(&path, &format!("D:(A;;FA;;;{})(A;;FR;;;BG)", me()));
    let before = rights(&path).unwrap();
    assert!(before.protected);
    write_entries(&path, &before, std::slice::from_ref(&mine)).unwrap();
    let after = rights(&path).unwrap();
    assert!(after.protected);
    assert_eq!(after.entries, Some(vec![mine]));
}

/// Each kind of reach, and what Windows makes of them for the one who makes something in there.
#[test]
fn what_is_only_for_below_stays_so_without_inheritance() {
    let dir = Dir::new("rights-off-reach");
    let file = dir.file("top/folder/below/a.txt", "a");
    let (top, folder) = (dir.join("top"), dir.join("top/folder"));
    set_list(
        &top,
        &format!(
            "D:(A;OICI;FA;;;{})(A;OICIIO;GA;;;CO)(A;CI;FR;;;BU)(A;OICINP;FR;;;BG)(A;OIIO;FW;;;BU)",
            me()
        ),
    );
    let below = dir.join("top/folder/below");
    let [had, had_below, had_file] = [&folder, &below, &file].map(|path| rights(path).unwrap());
    assert!(entries(&had).iter().any(|entry| entry.reach.only_below), "{had:?}");
    inherit(&folder, false);
    assert_eq!(entries(&rights(&folder).unwrap()), own(entries(&had)));
    assert_eq!(rights(&below).unwrap().entries, had_below.entries);
    assert_eq!(rights(&file).unwrap().entries, had_file.entries);
}

#[test]
fn what_came_from_above_can_be_changed_as_it_becomes_the_items_own() {
    let dir = Dir::new("rights-off-change");
    let path = dir.file("folder/a.txt", "a");
    icacls(
        path.parent().unwrap(),
        &["/grant", "*S-1-5-32-545:(OI)(CI)(F)", "*S-1-5-32-546:(OI)(CI)(R)"],
    );
    let before = rights(&path).unwrap();
    let mut all = own(entries(&before));
    all.retain(|entry| entry.who.as_str() != GUESTS);
    for entry in all.iter_mut().filter(|entry| entry.who.as_str() == USERS) {
        entry.mask = mask::READ;
    }
    write_rights(&path, &before, &all, true).unwrap();
    assert_eq!(of(&path, GUESTS), []);
    assert_eq!(of(&path, USERS), [entry(USERS, Verdict::Allow, mask::READ)]);
}

#[test]
fn a_folder_above_that_gives_nothing_adds_nothing() {
    let dir = Dir::new("rights-on-nothing");
    let path = dir.file("folder/a.txt", "a");
    set_list(path.parent().unwrap(), &format!("D:(A;;FA;;;{})", me()));
    set_list(&path, &format!("D:(A;;FA;;;{})", me()));
    let before = rights(&path).unwrap();
    inherit(&path, true);
    let after = rights(&path).unwrap();
    assert!(!after.protected);
    assert_eq!(after.entries, before.entries);
}

/// Gives `path` the list `sddl` as it is, with the signs of its entries.
fn set_raw_list(path: &Path, sddl: &str) {
    let mut whole = PSECURITY_DESCRIPTOR::default();
    // SAFETY: the texts end in a zero, the call writes to a local, and what it gives is freed after its last use.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            &HSTRING::from(sddl),
            SDDL_REVISION_1,
            &raw mut whole,
            None,
        )
        .unwrap();
        SetFileSecurityW(&HSTRING::from(path), DACL_SECURITY_INFORMATION, whole)
            .ok()
            .unwrap();
        LocalFree(Some(HLOCAL(whole.0)));
    }
}

/// Some programs write such lists. Nothing comes from above there, so all entries are the item's own.
#[test]
fn a_protected_list_has_no_entries_from_above() {
    let dir = Dir::new("rights-signs");
    let path = dir.file("a.txt", "a");
    let list = format!("D:P(A;;FA;;;{})(A;ID;FR;;;BU)", me());
    let users = entry(USERS, Verdict::Allow, mask::READ);
    set_raw_list(&path, &list);
    let before = rights(&path).unwrap();
    assert!(before.protected);
    assert_eq!(of(&path, USERS), std::slice::from_ref(&users));
    // It can go, where it would have stayed as one from above.
    let mine = [entries(&before)[0].clone()];
    write_entries(&path, &before, &mine).unwrap();
    assert_eq!(rights(&path).unwrap().entries, Some(mine.to_vec()));
    // And it stays when what is given above comes.
    set_raw_list(&path, &list);
    inherit(&path, true);
    assert!(of(&path, USERS).contains(&users));
}
