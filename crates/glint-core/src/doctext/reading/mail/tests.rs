use super::*;
use crate::archive::extract::testing::Scratch;
use crate::archive::extract::{Extraction, is_protected, new_folder};
use crate::doctext::{attachment_to_drag, picture, read_markdown, save_attachment};
use crate::host::async_runtime::block_on;
use crate::xray::DownloadMark;
use proptest::prelude::*;
use std::io::Write;
use std::path::PathBuf;

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("glint-mail-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn read_at(path: &Path) -> (String, Vec<Attachment>) {
    let mut markdown = Markdown::new(1 << 20);
    let attachments = read(path, &mut markdown).unwrap();
    (markdown.finish().text, attachments)
}

const MAIL: &str = "From: =?UTF-8?Q?Zo=C3=AB?= <zoe@a.example>\r
To: Team <team@b.example>, max@b.example\r
Cc: \"service@bank.example\" <evil@c.example>\r
Date: Tue, 29 Dec 2026 10:00:00 +0100\r
Subject: Hello *you*\r
Content-Type: multipart/mixed; boundary=\"m\"\r
\r
--m\r
Content-Type: multipart/related; boundary=\"r\"\r
\r
--r\r
Content-Type: multipart/alternative; boundary=\"a\"\r
\r
--a\r
Content-Type: text/plain\r
\r
The other version\r
--a\r
Content-Type: text/html; charset=utf-8\r
\r
<p>Look: <img src=\"cid:pic@x\"> <img src=\"https://spy.example/x.png\"> <a href=\"https://real.example\">bank.example</a></p>\r
--a--\r
--r\r
Content-Type: image/png; name=\"in the text.png\"\r
Content-ID: <pic@x>\r
Content-Transfer-Encoding: base64\r
\r
iVBORw0KGgo=\r
--r--\r
--m\r
Content-Type: application/pdf\r
Content-Disposition: attachment; filename=\"..\\\\..\\\\evil:name.pdf\"\r
Content-Transfer-Encoding: base64\r
\r
JVBERg==\r
--m\r
Content-Type: message/rfc822\r
\r
Subject: Inner\r
\r
Inside\r
--m--\r
";

#[test]
fn a_mail_reads_with_who_wrote_it_and_what_is_along() {
    let folder = Folder::new("reads");
    let path = folder.file("a.eml", MAIL.as_bytes());
    let (text, attachments) = read_at(&path);
    assert!(
        text.starts_with("# Hello \\*you\\*\n\n<b>From\\:</b> Zoë \\<zoe\\@a.example\\><br>"),
        "{text}"
    );
    assert!(text.contains("Team \\<team\\@b.example\\>, max\\@b.example"), "{text}");
    // Someone who calls themselves by another address is still seen by their own.
    assert!(text.contains("service\\@bank.example \\<evil\\@c.example\\>"), "{text}");
    assert!(text.contains("2026"), "{text}");
    assert!(text.contains("[bank.example](https://real.example)"), "{text}");
    assert!(
        !text.contains("other version") && !text.contains("spy.example"),
        "{text}"
    );
    assert!(text.contains("aren't loaded"), "{text}");
    assert!(
        text.contains("<img src=\"part:") && text.contains("in the text.png\""),
        "{text}"
    );
    let along: Vec<_> = attachments.iter().map(|one| (one.name.as_str(), one.size)).collect();
    assert_eq!(along, [(".._.._evil_name.pdf", 4), ("Inner.eml", 24)]);
    assert_eq!(part(&path, &attachments[0].address).unwrap(), b"%PDF");
    assert!(
        part(&path, &attachments[1].address)
            .unwrap()
            .starts_with(b"Subject: Inner")
    );
    let picture = text.split("part:").nth(1).unwrap().split('"').next().unwrap();
    assert_eq!(part(&path, picture).unwrap(), b"\x89PNG\r\n\x1a\n");
    assert!(matches!(part(&path, "99/x"), Err(Error::NoPart)));
}

#[test]
fn a_plain_mail_has_links_that_show_where_they_lead() {
    let folder = Folder::new("plain");
    let path = folder.file(
        "a.eml",
        b"Subject: \r\n\r\nSee https://a.example/x, or\r\n<http://b.example>.\r\n\r\nBye",
    );
    let (text, attachments) = read_at(&path);
    assert!(text.starts_with("# No subject"), "{text}");
    let body =
        "See [https\\://a.example/x](https://a.example/x), or<br>\\<[http\\://b.example](http://b.example)\\>.\n\nBye";
    assert!(text.ends_with(body), "{text}");
    assert_eq!(attachments, []);
}

/// A worker reads it, and takes a file out that Windows knows to be from the internet.
#[test]
fn an_encrypted_mail_has_its_sealed_part_along() {
    let folder = Folder::new("sealed");
    let one =
        |kind: &str, body: &str| format!("From: a@b.example\r\nSubject: Secret\r\nContent-Type: {kind}\r\n{body}");
    let seal = "application/pkcs7-mime; smime-type=enveloped-data; name=smime.p7m";
    let seal = one(
        seal,
        "Content-Transfer-Encoding: base64\r\n\r\nMIAGCSqGSIb3DQEHA6CAMIACAQA=\r\n",
    );
    let pgp = "\r\n--e\r\nContent-Type: application/pgp-encrypted\r\n\r\nVersion: 1\r\n--e\r\n\
               Content-Type: application/octet-stream; name=encrypted.asc\r\n\r\n-----BEGIN PGP MESSAGE-----\r\n--e--\r\n";
    let pgp = one(
        "multipart/encrypted; protocol=\"application/pgp-encrypted\"; boundary=e",
        pgp,
    );
    for (mail, along) in [(seal, "smime.p7m"), (pgp, "encrypted.asc")] {
        let (text, attachments) = read_at(&folder.file("sealed.eml", mail.as_bytes()));
        assert!(text.contains("Secret"), "{text}");
        let names: Vec<_> = attachments.iter().map(|one| one.name.as_str()).collect();
        assert!(names.contains(&along), "{names:?} in {text}");
    }
}

#[test]
fn a_file_that_was_sent_along_is_marked_and_cant_be_changed() {
    let _scratch = Scratch::new("mail");
    let folder = Folder::new("along");
    let path = folder.file("a.eml", MAIL.as_bytes());
    let reading = block_on(read_markdown(path.clone(), || true)).unwrap();
    assert!(reading.is_sent && !reading.more);
    let copy = block_on(save_attachment(path.clone(), reading.attachments[0].clone())).unwrap();
    assert_eq!(std::fs::read(&copy).unwrap(), b"%PDF");
    assert_eq!(copy.file_name().unwrap(), ".._.._evil_name.pdf");
    assert_eq!(DownloadMark::on(&copy), Some(DownloadMark::of_zone(3)));
    assert!(std::fs::metadata(&copy).unwrap().permissions().readonly());
    // One that comes out of a mail with a mark of its own gets that.
    DownloadMark::of_zone(4).put_on(&path).unwrap();
    let copy = block_on(save_attachment(path.clone(), reading.attachments[0].clone())).unwrap();
    assert_eq!(DownloadMark::on(&copy), Some(DownloadMark::of_zone(4)));
    let gone = Attachment {
        address: "99/x".into(),
        ..reading.attachments[0].clone()
    };
    assert!(matches!(
        block_on(save_attachment(path.clone(), gone)),
        Err(Error::NoPart)
    ));
    // The mail is another one by now, with another file in that place.
    let other = Attachment {
        name: "other.pdf".into(),
        address: reading.attachments[0].address.replace("evil", "other"),
        ..reading.attachments[0].clone()
    };
    assert!(matches!(block_on(save_attachment(path, other)), Err(Error::NoPart)));
}

#[test]
fn what_is_dragged_out_can_be_changed_and_is_still_marked() {
    let _scratch = Scratch::new("mail-out");
    let folder = Folder::new("out");
    let path = folder.file("a.eml", MAIL.as_bytes());
    let reading = block_on(read_markdown(path.clone(), || true)).unwrap();
    let copy = block_on(save_attachment(path, reading.attachments[0].clone())).unwrap();
    let out = block_on(attachment_to_drag(copy.clone())).unwrap();
    assert_ne!(out, copy);
    assert_eq!(out.file_name(), copy.file_name());
    assert_eq!(std::fs::read(&out).unwrap(), b"%PDF");
    assert!(!std::fs::metadata(&out).unwrap().permissions().readonly());
    assert_eq!(DownloadMark::on(&out), Some(DownloadMark::of_zone(3)));
    assert!(std::fs::metadata(&copy).unwrap().permissions().readonly());
}

#[test]
fn what_only_a_password_opens_isnt_left_on_the_disk() {
    let _scratch = Scratch::new("mail-protected");
    let folder = new_folder(Extraction::Protected).unwrap();
    let path = folder.join("a.eml");
    std::fs::write(&path, MAIL).unwrap();
    let reading = block_on(read_markdown(path.clone(), || true)).unwrap();
    let copy = block_on(save_attachment(path, reading.attachments[0].clone())).unwrap();
    assert!(is_protected(&copy), "{}", copy.display());
}

#[test]
fn a_mail_in_an_encrypted_folder_gives_no_copies_but_its_pictures() {
    let _scratch = Scratch::new("mail-locked");
    let folder = Folder::new("locked");
    let path = folder.file("a.eml", MAIL.as_bytes());
    let reading = block_on(read_markdown(path.clone(), || true)).unwrap();
    crate::fsx::set_locked_folders(&[folder.0.to_str().unwrap().to_owned()]);
    let copy = block_on(save_attachment(path.clone(), reading.attachments[0].clone()));
    let address = reading.text.split("part:").nth(1).unwrap().split('"').next().unwrap();
    let shown = picture(&path, address);
    crate::fsx::set_locked_folders(&[]);
    assert!(
        matches!(copy, Err(Error::Copy(crate::archive::Failure::Protected))),
        "{copy:?}"
    );
    assert_eq!(shown.unwrap(), b"\x89PNG\r\n\x1a\n");
}

/// A mail with these parts, each its head and what is in it.
fn mail_of(parts: &[(&str, &str)]) -> Vec<u8> {
    let mut mail = String::from("Subject: S\r\nContent-Type: multipart/mixed; boundary=\"m\"\r\n\r\n");
    for (head, inside) in parts {
        mail.extend(["--m\r\n", head, "\r\n\r\n", inside, "\r\n"]);
    }
    mail.push_str("--m--\r\n");
    mail.into_bytes()
}

fn names(attachments: &[Attachment]) -> Vec<&str> {
    attachments.iter().map(|one| one.name.as_str()).collect()
}

#[test]
fn only_the_pictures_of_the_text_itself_are_missing_from_the_list() {
    let folder = Folder::new("inline");
    let mail = mail_of(&[
        ("Content-Type: text/html", "<img src='cid:tool'><img src='cid:sign'>"),
        (
            "Content-Type: application/octet-stream; name=tool.exe\r\nContent-ID: <tool>",
            "MZ",
        ),
        (
            "Content-Type: image/jpeg; name=IMG_1.jpg\r\nContent-Disposition: inline; filename=IMG_1.jpg",
            "jpg",
        ),
        ("Content-Type: image/png; name=sign.png\r\nContent-ID: <sign>", "png"),
        (
            "Content-Type: image/heic\r\nContent-Disposition: inline; filename=IMG_2.HEIC",
            "heic",
        ),
    ]);
    let (text, attachments) = read_at(&folder.file("a.eml", &mail));
    assert_eq!(names(&attachments), ["tool.exe", "IMG_1.jpg", "IMG_2.HEIC"], "{text}");
    assert!(!text.contains("tool.exe") && text.contains("IMG_1.jpg"), "{text}");
    assert_eq!(text.matches("<img src=\"part:").count(), 2, "{text}");
}

#[test]
fn no_file_is_lost_with_a_text_that_is_too_long() {
    let folder = Folder::new("long");
    let html = format!("{}<img src='cid:sign'>", "<p>word word word</p>".repeat(2000));
    let mail = mail_of(&[
        ("Content-Type: text/html", &html),
        ("Content-Type: image/png\r\nContent-ID: <sign>", "png"),
    ]);
    let path = folder.file("a.eml", &mail);
    let mut markdown = Markdown::new(4 << 10);
    let attachments = read(&path, &mut markdown).unwrap();
    assert!(markdown.finish().more);
    assert_eq!(attachments.len(), 1);
}

#[test]
fn what_turns_the_letters_around_is_in_no_name() {
    let folder = Folder::new("turned");
    let mail = "From: \"Bank\u{202E}knab\" <a@b.example>\r\nSubject: S\r\nContent-Type: multipart/mixed; boundary=m\r\n\r\n\
        --m\r\nContent-Type: application/x; name=\"inv\u{202E}fdp.exe\"\r\n\r\nMZ\r\n--m--\r\n";
    let (text, attachments) = read_at(&folder.file("a.eml", mail.as_bytes()));
    assert!(text.contains("Bankknab"), "{text}");
    assert_eq!(names(&attachments), ["invfdp.exe"]);
}

#[test]
fn a_long_name_keeps_its_ending() {
    assert!(name_of(&format!("{}.pdf", "a".repeat(400)), "file").ends_with("a.pdf"));
    assert!(name_of(&format!("{}.exe", "\u{1F600}".repeat(200)), "file").ends_with("\u{1F600}.exe"));
    assert_eq!(name_of("a.pdf", "file"), "a.pdf");
}

#[test]
fn a_mark_before_a_mail_isnt_part_of_its_first_line() {
    let folder = Folder::new("mark");
    let path = folder.file(
        "a.eml",
        b"\xEF\xBB\xBFFrom: Zoe <zoe@a.example>\r\nSubject: S\r\n\r\nBody",
    );
    let (text, _) = read_at(&path);
    assert!(text.contains("zoe\\@a.example"), "{text}");
}

#[test]
fn an_old_mail_of_outlooks_is_read_in_its_code_page() {
    let folder = Folder::new("page");
    let path = folder.0.join("a.msg");
    let cyrillic = |text: &str| encoding_rs::WINDOWS_1251.encode(text).0.into_owned();
    outlook(
        &path,
        &[
            ("__properties_version1.0", numbers(32, &[(0x3FFD_0003, 1251)])),
            ("__substg1.0_0037001E", cyrillic("Привет")),
            ("__substg1.0_10090102", b"rtf".to_vec()),
            ("__recip_version1.0_#00000000/__substg1.0_3001001E", cyrillic("Иван")),
            (
                "__attach_version1.0_#00000000/__substg1.0_3707001E",
                cyrillic("План.pdf"),
            ),
            ("__attach_version1.0_#00000000/__substg1.0_37010102", b"%PDF".to_vec()),
        ],
    );
    let (text, attachments) = read_at(&path);
    assert!(text.starts_with("# Привет") && text.contains("Иван"), "{text}");
    assert_eq!(names(&attachments), ["План.pdf"]);
    assert_eq!(part(&path, &attachments[0].address).unwrap(), b"%PDF");
    assert!(matches!(part(&path, "0/other.pdf"), Err(Error::NoPart)));
    // Its text is there as RTF alone, which it says.
    assert!(text.contains("RTF"), "{text}");
}

/// The properties of a storage that aren't streams of their own, after `head` bytes.
fn numbers(head: usize, entries: &[(u32, u64)]) -> Vec<u8> {
    let mut bytes = vec![0; head];
    for (tag, value) in entries {
        bytes.extend(tag.to_le_bytes());
        bytes.extend([0; 4]);
        bytes.extend(value.to_le_bytes());
    }
    bytes
}

/// A mail of Outlook's with these streams.
fn outlook(path: &Path, streams: &[(&str, Vec<u8>)]) {
    let mut file = cfb::create(path).unwrap();
    for (name, bytes) in streams {
        let name = Path::new("/").join(name);
        file.create_storage_all(name.parent().unwrap()).unwrap();
        file.create_stream(name).unwrap().write_all(bytes).unwrap();
    }
    file.flush().unwrap();
}

fn wide(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

#[test]
fn a_mail_of_outlook_reads_the_same() {
    let folder = Folder::new("outlook");
    let path = folder.0.join("a.msg");
    // 29 December 2026, 09:00 UTC.
    let sent = (1_798_534_800_000 + 11_644_473_600_000) * 10_000;
    outlook(
        &path,
        &[
            (
                "__properties_version1.0",
                numbers(32, &[(0x0039_0040, sent), (0x3FDE_0003, 65001)]),
            ),
            ("__nameid_version1.0/__substg1.0_00020102", vec![1]),
            ("__substg1.0_0037001F", wide("Grüße")),
            ("__substg1.0_0042001F", wide("Zoë")),
            ("__substg1.0_0065001F", wide("/O=EXCHANGE/CN=ZOE")),
            ("__substg1.0_5D02001F", wide("zoe@a.example")),
            ("__substg1.0_1000001F", wide("the plain one")),
            ("__substg1.0_10130102", "<p>Größe <img src='cid:7'></p>".into()),
            (
                "__recip_version1.0_#00000000/__properties_version1.0",
                numbers(8, &[(0x0C15_0003, 1)]),
            ),
            ("__recip_version1.0_#00000000/__substg1.0_3001001F", wide("Max")),
            (
                "__recip_version1.0_#00000000/__substg1.0_39FE001F",
                wide("max@b.example"),
            ),
            (
                "__recip_version1.0_#00000001/__properties_version1.0",
                numbers(8, &[(0x0C15_0003, 2)]),
            ),
            (
                "__recip_version1.0_#00000001/__substg1.0_3003001E",
                b"copy@b.example".to_vec(),
            ),
            ("__attach_version1.0_#00000000/__substg1.0_3707001F", wide("plan.pdf")),
            ("__attach_version1.0_#00000000/__substg1.0_37010102", b"%PDF".to_vec()),
            ("__attach_version1.0_#00000001/__substg1.0_3712001F", wide("7")),
            ("__attach_version1.0_#00000001/__substg1.0_370E001F", wide("image/png")),
            ("__attach_version1.0_#00000001/__substg1.0_3704001F", wide("p.png")),
            (
                "__attach_version1.0_#00000001/__substg1.0_37010102",
                b"\x89PNG".to_vec(),
            ),
            (
                "__attach_version1.0_#00000002/__substg1.0_3701000D/__properties_version1.0",
                numbers(24, &[(0x0039_0040, sent)]),
            ),
            (
                "__attach_version1.0_#00000002/__substg1.0_3701000D/__substg1.0_0037001F",
                wide("Inner"),
            ),
            (
                "__attach_version1.0_#00000002/__substg1.0_3701000D/__substg1.0_1000001F",
                wide("Inside"),
            ),
        ],
    );
    let (text, attachments) = read_at(&path);
    assert!(
        text.starts_with("# Grüße\n\n<b>From\\:</b> Zoë \\<zoe\\@a.example\\><br>"),
        "{text}"
    );
    assert!(
        text.contains("<b>To\\:</b> Max \\<max\\@b.example\\><br><b>Cc\\:</b> copy\\@b.example<br>"),
        "{text}"
    );
    assert!(
        text.contains("2026") && text.contains("Größe") && !text.contains("plain one"),
        "{text}"
    );
    let along: Vec<_> = attachments.iter().map(|one| one.name.as_str()).collect();
    assert_eq!(along, ["plan.pdf", "Inner.msg"]);
    assert_eq!(
        (attachments[0].size, part(&path, "0/plan.pdf").unwrap()),
        (4, b"%PDF".to_vec())
    );
    // The one inside is a mail of its own once it is taken out.
    let inner = folder.file("inner.msg", &part(&path, &attachments[1].address).unwrap());
    let (text, _) = read_at(&inner);
    assert!(
        text.starts_with("# Inner") && text.contains("2026") && text.ends_with("Inside"),
        "{text}"
    );
}

#[test]
fn what_isnt_a_mail_of_outlook_says_so() {
    let folder = Folder::new("no-mail");
    let text = folder.file("a.msg", b"error 5: a text that some program calls so");
    assert!(matches!(outlook::read(&text), Err(Error::NoMail)));
    let other = folder.0.join("b.msg");
    outlook(&other, &[("WordDocument", vec![0; 10])]);
    assert!(matches!(outlook::read(&other), Err(Error::NoMail)));
}

proptest! {
    #[test]
    fn no_mail_makes_it_panic(cut in 0..MAIL.len(), other in any::<u8>(), at in 0..MAIL.len()) {
        let mut bytes = MAIL.as_bytes()[..cut].to_vec();
        if let Some(byte) = bytes.get_mut(at) {
            *byte = other;
        }
        let folder = Folder::new("any");
        let path = folder.file("a.eml", &bytes);
        let _ = read(&path, &mut Markdown::new(1 << 16));
    }
}
