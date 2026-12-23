use super::Dir;
use crate::Tagged;
use crate::registry::{Listed, command, parse_reg, take, tidy};
use std::fmt::Write as _;
use std::path::Path;
use std::time::{Duration, SystemTime};

pub(super) const HEAD: &str = "Windows Registry Editor Version 5.00\r\n\r\n[HKEY_CURRENT_USER\\Software\\Files Community]\r\n\r\n\
                    [HKEY_CURRENT_USER\\Software\\Files Community\\Files\\v1]\r\n\r\n";

/// `reg.exe`'s text of a list of texts, with its lines broken as `reg.exe` breaks them.
pub(super) fn texts(list: &[&str]) -> String {
    let bytes = list
        .iter()
        .flat_map(|text| text.encode_utf16().chain([0]))
        .chain([0])
        .flat_map(u16::to_le_bytes);
    let mut out = "hex(7):".to_string();
    for (n, byte) in bytes.enumerate() {
        if n > 0 {
            out.push(',');
        }
        if n > 0 && n % 25 == 0 {
            out.push_str("\\\r\n  ");
        }
        write!(out, "{byte:02x}").unwrap();
    }
    out
}

/// `reg.exe`'s text of one tagged item under `key`, with its lines broken as `reg.exe` breaks them.
fn item(key: &str, path: &str, uids: &[&str], id: u64) -> String {
    let tags = texts(uids);
    let id: Vec<String> = id.to_le_bytes().iter().map(|byte| format!("{byte:02x}")).collect();
    format!(
        "[HKEY_CURRENT_USER\\Software\\Files Community\\Files\\v1\\FileTags\\{key}]\r\n\"FilePath\"=\"{}\"\r\n\
         \"Tags\"={tags}\r\n\"Frn\"=hex(b):{}\r\n\r\n",
        path.replace('\\', "\\\\"),
        id.join(",")
    )
}

#[test]
fn an_export_of_the_key_gives_each_item_once() {
    let (garden, bills) = (
        "11111111-aaaa-4aaa-8aaa-111111111111",
        "22222222-bbbb-4bbb-8bbb-222222222222",
    );
    let path = r"C:\Bücher\Anna's Garten\Plan [2].txt";
    let text = [
        HEAD,
        "[HKEY_CURRENT_USER\\Software\\Files Community\\Files\\v1\\AppInformation]\r\n\"LastLaunchVersion\"=\"4\"\r\n\r\n",
        &item(path, path, &[garden, bills], 0x0004_0000_0000_1234),
        // An item whose last tag was taken away keeps its key.
        "[HKEY_CURRENT_USER\\Software\\Files Community\\Files\\v1\\FileTags\\C:\\old.txt]\r\n\r\n",
        &item("FRN\\1125899906847284", &path.to_uppercase(), &[bills], 0x0004_0000_0000_1234),
        // Only under its number.
        &item("FRN\\77", r"D:\alone", &[bills], 77),
    ]
    .concat();
    assert_eq!(
        parse_reg(&text).tagged,
        [
            Tagged {
                path: path.into(),
                id: Some(0x0004_0000_0000_1234),
                uids: vec![garden.into(), bills.into()],
            },
            Tagged {
                path: r"D:\alone".into(),
                id: Some(77),
                uids: vec![bills.into()],
            },
        ]
    );
}

#[test]
fn no_tags_key_means_nothing_is_tagged() {
    assert_eq!(parse_reg(HEAD), Listed::default());
}

#[test]
fn a_cut_off_export_never_panics() {
    let whole = [HEAD, &item(r"C:\ä", r"C:\ä", &["ab"], 5)].concat();
    for end in (0..=whole.len()).filter(|&end| whole.is_char_boundary(end)) {
        let _ = parse_reg(whole.get(..end).unwrap());
    }
    let odd = "[HKEY_CURRENT_USER\\Software\\Files Community\\Files\\v1\\FileTags\\C:]\r\n\"FilePath\"=\"\r\n\"Tags\"=hex(7):zz,1\r\n";
    assert_eq!(parse_reg(odd), Listed::default());
}

/// What is run is fixed text: a name or a path reaches it only through the environment.
#[test]
fn nothing_of_a_path_gets_into_the_command() {
    let out = Path::new(r"C:\Users\O'Neil & Söhne; calc\Temp\files-tags.reg");
    let command = command("Files_1y0xx7n9077q4", out);
    let args: Vec<_> = command.get_args().map(|arg| arg.to_str().unwrap().to_owned()).collect();
    assert!(
        !args
            .iter()
            .any(|arg| arg.contains("calc") || arg.contains("1y0xx7n9077q4")),
        "{args:?}"
    );
    let given = |name: &str| {
        command
            .get_envs()
            .find(|(key, _)| *key == name)
            .and_then(|(_, value)| value?.to_str())
            .unwrap()
            .to_owned()
    };
    assert_eq!(given("GFILES_FAMILY"), "Files_1y0xx7n9077q4");
    assert_eq!(
        given("GFILES_ARGS"),
        r#"export "HKCU\Software\Files Community" "C:\Users\O'Neil & Söhne; calc\Temp\files-tags.reg" /y"#
    );
}

#[test]
fn an_export_is_read_only_when_it_is_whole() {
    let dir = Dir::new("take");
    let path = dir.join("files-tags.reg");
    assert_eq!(take(&path).unwrap(), None, "not there yet");
    let text: Vec<u8> = std::iter::once(0xFEFF)
        .chain("[HKEY_CURRENT_USER\\ä]".encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect();
    std::fs::write(&path, &text).unwrap();
    let writing = std::fs::File::options().append(true).open(&path).unwrap();
    assert_eq!(take(&path).unwrap(), None, "still being written");
    drop(writing);
    assert_eq!(take(&path).unwrap().as_deref(), Some("[HKEY_CURRENT_USER\\ä]"));
}

/// `reg.exe` can finish after we gave up on it, and its export has the paths of tagged items.
#[test]
fn an_export_that_came_too_late_is_removed_at_the_next_read() {
    let dir = Dir::new("tidy");
    let (late, other) = (dir.file("files-tags-1-0.reg", "x"), dir.file("mine.reg", "x"));
    tidy(&dir, SystemTime::now());
    assert!(late.exists(), "someone may be waiting for it");
    tidy(&dir, SystemTime::now() + Duration::from_secs(120));
    assert!(!late.exists());
    assert!(other.exists());
}
