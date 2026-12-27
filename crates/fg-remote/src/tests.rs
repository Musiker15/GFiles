//! Connections to servers that rclone itself plays on this PC. Those tests are `#[ignore]`d: they need rclone, and the
//! ones that open a drive need `WinFsp` too.

use super::*;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

/// A folder that goes when it is dropped, with the keys of the connections in it.
struct Scratch(PathBuf, String);

impl Scratch {
    fn new() -> Self {
        static MADE: AtomicU32 = AtomicU32::new(0);
        let own = format!("test-{}-{}", std::process::id(), MADE.fetch_add(1, Ordering::Relaxed));
        let folder = std::env::temp_dir().join(format!("fg-remote ä {own}"));
        fs::create_dir_all(folder.join("server/sub folder")).expect("a folder");
        fs::write(folder.join("server/hello.txt"), "hello").expect("a file");
        Self(folder, own)
    }

    fn connection(&self, service: Service, place: Place) -> Connection {
        Connection {
            id: self.1.clone(),
            name: format!("Test {}", self.1),
            service,
            folder: String::new(),
            place,
            at_start: false,
        }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = forget(&self.0, &self.1);
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A server of rclone's, which ends when this is dropped.
struct Server(Child, u16);

impl Server {
    fn new(kind: &str, scratch: &Scratch, more: &[&str]) -> Self {
        let free = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let port = free.local_addr().expect("its number").port();
        drop(free);
        Self::on(port, kind, scratch, more)
    }

    fn on(port: u16, kind: &str, scratch: &Scratch, more: &[&str]) -> Self {
        // Each has a key of its own, which it keeps there.
        static STARTED: AtomicU32 = AtomicU32::new(0);
        let cache = format!("server cache {}", STARTED.fetch_add(1, Ordering::Relaxed));
        let mut command = Command::new("rclone");
        command.args(["serve", kind, "--user", "me", "--pass", "pass \"ü%PATH%"]);
        command.arg("--addr").arg(format!("127.0.0.1:{port}")).args(more);
        command
            .arg(scratch.0.join("server"))
            .env("RCLONE_CONFIG", scratch.0.join("none.conf"));
        command.env("RCLONE_CACHE_DIR", scratch.0.join(cache));
        let child = command
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("rclone");
        for _ in 0..100 {
            if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Self(child, port)
    }

    fn sftp(&self) -> Service {
        Service::Sftp {
            host: "127.0.0.1".into(),
            port: self.1,
            user: "me".into(),
            by: SshSignIn::Password,
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn with(password: &str) -> With {
    With {
        secrets: Some(Secrets {
            password: password.into(),
            ..Secrets::default()
        }),
        ..With::default()
    }
}

const PASSWORD: &str = "pass \"ü%PATH%";

/// Signs in once: the server's key.
///
/// # Errors
///
/// As [`connect`].
fn sign_in(scratch: &Scratch, connection: &Connection, with: &With) -> Result<Option<String>, Error> {
    let (daemon, key) = mount::sign_in(&scratch.0, connection, with, &AtomicBool::new(false))?;
    daemon.quit();
    Ok(key)
}

#[test]
fn connections_come_back_as_they_were_saved_and_a_strange_one_is_left_out() {
    let scratch = Scratch::new();
    assert_eq!(List::load(&scratch.0).expect("none yet"), List::default());
    let all = [
        scratch.connection(Service::Dropbox, Place::Folder),
        scratch.connection(Service::GoogleDrive { client: "x".into() }, Place::Drive('N')),
    ];
    let own = List {
        all: all.to_vec(),
        ..List::default()
    };
    own.save(&scratch.0).expect("it is saved");
    assert_eq!(List::load(&scratch.0).expect("they are there"), own);
    let list = scratch.0.join(LIST);
    let text = fs::read_to_string(&list).expect("the list");
    let more = text
        .replacen('[', "[{\"kind\": \"from the future\"},", 1)
        .replacen(&scratch.1, "..", 1);
    fs::write(&list, more).expect("it is written");
    let read = List::load(&scratch.0).expect("the rest");
    assert_eq!(read.all, all[1..]);
    // What isn't understood isn't lost.
    read.save(&scratch.0).expect("it is saved");
    assert_eq!(List::load(&scratch.0).expect("all of it"), read);
    assert!(fs::read_to_string(&list).expect("the list").contains("from the future"));
    fs::write(&list, "{").expect("it is written");
    assert!(List::load(&scratch.0).is_err());
}

#[test]
fn what_has_not_gone_to_the_server_is_counted() {
    let scratch = Scratch::new();
    let notes = scratch.0.join(&scratch.1).join(r"cache\vfsMeta\gfiles\deep");
    fs::create_dir_all(&notes).expect("a folder");
    fs::write(notes.join("a"), "{\"Dirty\":true}").expect("a note");
    fs::write(notes.join("b"), "{\"Dirty\":false}").expect("a note");
    fs::write(notes.join("c"), "?").expect("a note");
    assert_eq!(unsent(&scratch.0, &scratch.1), 1);
    assert_eq!(unsent(&scratch.0, ".."), 0);
}

#[test]
#[ignore = "needs rclone"]
fn each_kind_of_server_lets_in_with_the_password_alone() {
    // rclone's FTP server answers a transfer on every address of the PC, so Windows' firewall would ask about it.
    let ftp = std::env::var_os("CI").is_some();
    for kind in ["sftp", "ftp", "webdav"]
        .into_iter()
        .filter(|kind| ftp || *kind != "ftp")
    {
        let scratch = Scratch::new();
        let server = Server::new(kind, &scratch, &[]);
        let (host, user, port) = ("127.0.0.1".to_string(), "me".to_string(), server.1);
        let service = match kind {
            "sftp" => server.sftp(),
            "ftp" => Service::Ftp {
                host,
                port,
                user,
                tls: FtpTls::None,
            },
            _ => Service::WebDav {
                url: format!("http://127.0.0.1:{port}"),
                vendor: Vendor::Other,
                user,
            },
        };
        let mut connection = scratch.connection(service, Place::AnyDrive);
        let wrong = sign_in(&scratch, &connection, &with("wrong"));
        assert!(matches!(wrong, Err(Error::SignIn)), "{kind}: {wrong:?}");
        let key = sign_in(&scratch, &connection, &with(PASSWORD)).expect(kind);
        assert_eq!(key.is_some(), kind == "sftp");
        // The next time nobody is asked.
        assert_eq!(sign_in(&scratch, &connection, &With::default()).expect(kind), key);
        connection.folder = "sub folder".into();
        sign_in(&scratch, &connection, &With::default()).expect(kind);
        connection.folder = "not there".into();
        let nowhere = sign_in(&scratch, &connection, &With::default());
        assert!(matches!(nowhere, Err(Error::NoFolder)), "{kind}: {nowhere:?}");
        // Two at once would spoil what is kept of its files.
        connection.folder = String::new();
        let first = mount::sign_in(&scratch.0, &connection, &With::default(), &AtomicBool::new(false)).expect(kind);
        let second = sign_in(&scratch, &connection, &With::default());
        assert!(matches!(second, Err(Error::InUse)), "{kind}: {second:?}");
        drop(first);
        // The password is in no file as it is.
        let settings = fs::read_to_string(scratch.0.join(&scratch.1).join("rclone.conf")).expect("the settings");
        assert!(
            settings.contains("RCLONE_ENCRYPT_V0:") && !settings.contains("pass"),
            "{settings}"
        );
        drop(server);
        let gone = sign_in(&scratch, &connection, &With::default());
        assert!(matches!(gone, Err(Error::NoAnswer)), "{kind}: {gone:?}");
    }
}

#[test]
#[ignore = "needs rclone"]
fn a_server_with_another_key_is_not_let_in_until_someone_says_so() {
    let scratch = Scratch::new();
    let first = Server::new("sftp", &scratch, &[]);
    let connection = scratch.connection(first.sftp(), Place::AnyDrive);
    let key = sign_in(&scratch, &connection, &with(PASSWORD))
        .expect("it lets in")
        .expect("a key");
    let port = first.1;
    drop(first);
    // The same address with a key of its own.
    let _second = Server::on(port, "sftp", &scratch, &[]);
    let refused = sign_in(&scratch, &connection, &With::default());
    let Err(Error::AnotherServerKey(offered)) = refused else {
        panic!("{refused:?}")
    };
    assert!(
        offered.starts_with("SHA256:") && !key.contains(&offered),
        "{key} {offered}"
    );
    // Nor when the password is typed again.
    let again = sign_in(&scratch, &connection, &with(PASSWORD));
    assert!(matches!(again, Err(Error::AnotherServerKey(_))), "{again:?}");
    // Only the key that was shown is taken, and what was saved stays as it is meanwhile.
    let accepts = |key: &str| With {
        new_server_key: Some(key.into()),
        copy_of: Some(scratch.1.clone()),
        ..With::default()
    };
    let copy = Connection {
        id: format!("{}-copy", scratch.1),
        ..connection.clone()
    };
    let other = sign_in(&scratch, &copy, &accepts("SHA256:another"));
    assert!(
        matches!(&other, Err(Error::AnotherServerKey(key)) if *key == offered),
        "{other:?}"
    );
    let new = sign_in(&scratch, &copy, &accepts(&offered))
        .expect("it lets in")
        .expect("a key");
    assert!(new.contains(&offered), "{new} {offered}");
    assert!(sign_in(&scratch, &copy, &With::default()).is_ok());
    let old = sign_in(&scratch, &connection, &With::default());
    assert!(matches!(old, Err(Error::AnotherServerKey(_))), "{old:?}");
    forget(&scratch.0, &copy.id).expect("it goes");
}

/// `PuTTY`'s key files with their passwords: the examples that the crate `ssh-key` tests itself with. Nobody uses them.
pub(crate) const PUTTYS: [(&str, &str); 4] = [
    (include_str!("tests/ed25519.ppk"), ""),
    (include_str!("tests/ed25519-password.ppk"), "123"),
    (include_str!("tests/ecdsa.ppk"), ""),
    (include_str!("tests/rsa-password-v2.ppk"), "123"),
];

/// One made for these tests, with its password in the encoding that Windows had before UTF-8. `WinSCP` still writes it.
pub(crate) const OLD_PASSWORD: (&str, &str) = (include_str!("tests/ed25519-old-password.ppk"), "£ and ä");

#[test]
#[ignore = "needs rclone"]
fn a_key_file_of_puttys_signs_in_and_its_password_is_asked_once() {
    let scratch = Scratch::new();
    let file = |index: usize| {
        let path = scratch.0.join(format!("{index}.ppk"));
        fs::write(&path, PUTTYS[index].0).expect("a key file");
        path.to_str().expect("a name").to_string()
    };
    let allowed = scratch.0.join("allowed");
    let all = PUTTYS.map(|(text, password)| {
        let key = ssh_key::PrivateKey::from_ppk(text, Some(password.into())).expect("a key");
        key.public_key().to_openssh().expect("its public half")
    });
    // The third one isn't let in.
    fs::write(
        &allowed,
        [&all[0], &all[1], &all[3]].map(|one| format!("{one}\n")).concat(),
    )
    .expect("a list");
    let server = Server::new(
        "sftp",
        &scratch,
        &["--authorized-keys", allowed.to_str().expect("a name")],
    );
    let with_file = |file: String| {
        let mut service = server.sftp();
        if let Service::Sftp { by, .. } = &mut service {
            *by = SshSignIn::KeyFile(file);
        }
        scratch.connection(service, Place::AnyDrive)
    };
    let plain = with_file(file(0));
    sign_in(&scratch, &plain, &with("")).expect("it lets in");
    let closed = with_file(file(1));
    for wrong in ["", "wrong"] {
        let refused = sign_in(&scratch, &closed, &with(wrong));
        assert!(matches!(refused, Err(Error::KeyPassword)), "{refused:?}");
    }
    sign_in(&scratch, &closed, &with(PUTTYS[1].1)).expect("it lets in");
    sign_in(&scratch, &closed, &With::default()).expect("it lets in the next time");
    sign_in(&scratch, &closed, &with("")).expect("an empty password leaves the kept key");
    let another = sign_in(&scratch, &with_file(file(3)), &with(""));
    assert!(matches!(another, Err(Error::KeyPassword)), "{another:?}");
    sign_in(&scratch, &with_file(file(3)), &with(PUTTYS[3].1)).expect("an RSA key lets in");
    let stranger = sign_in(&scratch, &with_file(file(2)), &with(""));
    assert!(matches!(stranger, Err(Error::SignIn)), "{stranger:?}");
    let settings = fs::read_to_string(scratch.0.join(&scratch.1).join("rclone.conf")).expect("the settings");
    assert!(!settings.contains("PRIVATE KEY"), "the key is in no file as it is");
}

#[test]
#[ignore = "needs rclone"]
fn settings_whose_key_is_gone_ask_for_the_password_again() {
    let scratch = Scratch::new();
    let server = Server::new("sftp", &scratch, &[]);
    let connection = scratch.connection(server.sftp(), Place::AnyDrive);
    sign_in(&scratch, &connection, &with(PASSWORD)).expect("it lets in");
    glint_core::remote::remote_secret_delete(&key_name(&scratch.1)).expect("it goes");
    let lost = sign_in(&scratch, &connection, &With::default());
    assert!(matches!(lost, Err(Error::KeyIsGone)), "{lost:?}");
    sign_in(&scratch, &connection, &with(PASSWORD)).expect("it lets in");
}

#[test]
#[ignore = "needs rclone and WinFsp"]
fn a_server_is_a_drive_or_a_folder_that_programs_write_to() {
    for place in [Place::AnyDrive, Place::Folder] {
        let scratch = Scratch::new();
        let server = Server::new("sftp", &scratch, &[]);
        let connection = scratch.connection(server.sftp(), place);
        let stop = AtomicBool::new(false);
        let mut there = connect(&scratch.0, &connection, &with(PASSWORD), &stop).expect("it connects");
        let own = there.place().to_path_buf();
        assert_eq!(own.parent().is_none(), place == Place::AnyDrive, "{own:?}");
        assert_eq!(fs::read_to_string(own.join("hello.txt")).expect("it is read"), "hello");
        fs::write(own.join("sub folder").join("new ä.txt"), "from here").expect("it is written");
        fs::rename(own.join("hello.txt"), own.join("hi.txt")).expect("it gets another name");
        let arrived = scratch.0.join(r"server\sub folder\new ä.txt");
        for _ in 0..100 {
            if fs::read_to_string(&arrived).is_ok_and(|text| text == "from here") {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert_eq!(fs::read_to_string(&arrived).expect("it arrived"), "from here");
        assert!(scratch.0.join(r"server\hi.txt").exists());
        assert!(there.is_there());
        // rclone counts it as sent a moment after the server has all of it.
        for _ in 0..100 {
            if there.on_the_way() == 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert_eq!(there.on_the_way(), 0);
        there.disconnect().map_err(|both| both.1).expect("it goes");
        assert!(!own.join("hi.txt").exists());
        assert_eq!(unsent(&scratch.0, &scratch.1), 0);
        let copies = scratch.0.join(&scratch.1).join("cache");
        assert!(!copies.exists(), "the copies of its files go with it");
    }
}

#[test]
fn copies_of_files_go_unless_one_is_newer_here() {
    let scratch = Scratch::new();
    let own = scratch.0.join(&scratch.1);
    let notes = own.join(r"cache\vfsMeta\gfiles");
    fs::create_dir_all(&notes).expect("a folder");
    fs::write(notes.join("a"), "{\"Dirty\":true}").expect("a note");
    tidy(&scratch.0, &scratch.1);
    assert!(notes.exists());
    fs::write(notes.join("a"), "{\"Dirty\":false}").expect("a note");
    let held = rclone::hold(&own).expect("nobody has it");
    tidy(&scratch.0, &scratch.1);
    assert!(notes.exists(), "it is connected");
    drop(held);
    tidy(&scratch.0, &scratch.1);
    assert!(!notes.exists());
}

#[test]
fn two_connections_have_two_names() {
    let scratch = Scratch::new();
    let mut nas = scratch.connection(Service::Dropbox, Place::Folder);
    nas.name = "NAS".into();
    let list = List {
        all: vec![nas],
        ..List::default()
    };
    assert_eq!(list.free_name("nas", None), "nas 2");
    assert_eq!(list.free_name("NAS", Some(&scratch.1)), "NAS", "it may keep its own");
    assert_eq!(list.free_name("Work", None), "Work");
}

#[test]
#[ignore = "needs rclone and WinFsp"]
fn what_was_written_while_the_server_was_gone_goes_there_at_the_next_connection() {
    let scratch = Scratch::new();
    let server = Server::new("sftp", &scratch, &[]);
    let connection = scratch.connection(server.sftp(), Place::AnyDrive);
    let stop = AtomicBool::new(false);
    let there = connect(&scratch.0, &connection, &with(PASSWORD), &stop).expect("it connects");
    let port = server.1;
    assert_eq!(fs::read_dir(there.place()).expect("it is read").count(), 2);
    drop(server);
    fs::write(there.place().join("late.txt"), "late").expect("it is written");
    std::thread::sleep(Duration::from_secs(3));
    there.disconnect().map_err(|both| both.1).expect("it goes");
    assert_eq!(unsent(&scratch.0, &scratch.1), 1);
    let _server = Server::on(port, "sftp", &scratch, &[]);
    let Err(Error::AnotherServerKey(key)) = connect(&scratch.0, &connection, &With::default(), &stop) else {
        panic!("it has another key")
    };
    let accepted = With {
        new_server_key: Some(key),
        ..With::default()
    };
    let there = connect(&scratch.0, &connection, &accepted, &stop).expect("it connects");
    let arrived = scratch.0.join(r"server\late.txt");
    for _ in 0..300 {
        if arrived.exists() && there.on_the_way() == 0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(fs::read_to_string(&arrived).expect("it arrived"), "late");
}
