use crate::{AccountKind, Sid, account};

fn sid(text: &str) -> Sid {
    Sid::parse(text).unwrap()
}

#[test]
fn a_sid_is_read_as_it_is_written() {
    for text in [
        "S-1-1-0",
        "S-1-5-18",
        "S-1-5-32-544",
        "S-1-5-21-1004336348-1177238915-682003330-512",
        "S-1-0x123456789ABC-7",
    ] {
        let one = sid(text);
        assert_eq!(one.as_str(), text);
        assert_eq!(Sid::read(&one.bytes().unwrap()), Some(one), "{text}");
    }
    let many = format!("S-1-5{}", "-1".repeat(16));
    for other in [
        "",
        "BA",
        "S-1",
        "S-1-",
        "S-2-5-18",
        "S-1-5-x",
        "S-1-5-4294967296",
        "S-1-5-018",
        &many,
    ] {
        assert_eq!(Sid::parse(other), None, "{other}");
    }
    assert_eq!(Sid::read(&[1, 2, 0, 0, 0, 0, 0, 5, 1, 0, 0, 0]), None);
}

#[test]
fn the_accounts_of_windows_have_names() {
    let administrators = account(&sid("S-1-5-32-544"));
    assert_eq!(administrators.kind, AccountKind::Group);
    assert!(!administrators.name.is_empty() && !administrators.name.starts_with("S-1"));
    let user = account(&sid(&glint_win::security::user_sid().unwrap()));
    assert_eq!(user.kind, AccountKind::User);
    assert_eq!(user.name, std::env::var("USERNAME").unwrap());
}

#[test]
fn an_unknown_account_shows_its_sid() {
    let gone = sid("S-1-5-21-1-2-3-4444");
    let found = account(&gone);
    assert_eq!((found.name.as_str(), found.kind), (gone.as_str(), AccountKind::Unknown));
}

/// Nothing is shown: that begins with the next call.
#[test]
fn windows_can_set_up_its_window_to_pick_an_account() {
    crate::com::in_sta(|| crate::accounts::picker().map(drop)).unwrap();
}

#[test]
fn an_account_is_found_by_the_path_windows_gives() {
    let name = std::env::var("USERNAME").unwrap();
    let computer = std::env::var("COMPUTERNAME").unwrap();
    let me = sid(&glint_win::security::user_sid().unwrap());
    let found = crate::accounts::in_path(&format!("WinNT://WORKGROUP/{computer}/{name}"));
    if account(&me).domain.eq_ignore_ascii_case(&computer) {
        assert_eq!(found, Some(me));
    }
    let administrators = account(&sid("S-1-5-32-544"));
    let path = format!("WinNT://{computer}/{}", administrators.name);
    assert_eq!(crate::accounts::in_path(&path), Some(administrators.sid));
    assert_eq!(crate::accounts::in_path("LDAP://CN=x"), None);
}
