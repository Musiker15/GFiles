//! rclone as it runs for one connection: a process of its own that answers on this PC alone, to whoever knows a password
//! made for this run. Its settings are encrypted with a key that Credential Manager keeps.

use crate::Error;
use glint_core::{proc, tools};
use serde_json::{Map, Value, json};
use std::collections::VecDeque;
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Has rclone name the page to sign in at instead of opening it. It isn't kept, so it goes with each step.
const NO_BROWSER: &str = "config_auth_no_browser";
/// What the connection is called in its own settings.
pub(crate) const REMOTE: &str = "gfiles";
/// The settings file in a connection's folder.
pub(crate) const SETTINGS: &str = "rclone.conf";
/// Who asks rclone.
const USER: &str = "gfiles";
/// The variable that hands the key over once, so it is on no command line.
const KEY: &str = "GFILES_CONNECTION_KEY";
/// How long rclone may take to answer at all after it was started.
const STARTS_IN: Duration = Duration::from_secs(20);
/// The most lines of what it says that are kept.
const LINES: usize = 40;

/// A running rclone. It ends when this is dropped, and with GFiles.
pub(crate) struct Daemon {
    child: Child,
    port: u16,
    password: String,
    said: Arc<Mutex<VecDeque<String>>>,
    /// Open for as long as this runs: two at once would spoil what is kept here of the server's files.
    _held: fs::File,
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The way to a running rclone.
#[derive(Clone)]
pub(crate) struct Line {
    port: u16,
    password: String,
}

/// `length` random bytes, as text.
///
/// # Errors
///
/// When Windows gives none.
pub(crate) fn random(length: usize) -> Result<String, Error> {
    use windows::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};
    let mut bytes = vec![0; length];
    // SAFETY: the call fills the buffer it is given, which is as long as it says.
    unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }
        .ok()
        .map_err(|error| Error::Io(error.into()))?;
    Ok(bytes
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<Vec<_>>()
        .concat())
}

/// rclone, without what the person's own settings of it would change here.
///
/// # Errors
///
/// When it isn't installed.
fn command(settings: &Path) -> Result<Command, Error> {
    let mut command = tools::command("rclone").map_err(|_| Error::NoRclone)?;
    for (name, _) in std::env::vars_os() {
        if name
            .as_encoded_bytes()
            .get(..7)
            .is_some_and(|start| start.eq_ignore_ascii_case(b"RCLONE_"))
        {
            command.env_remove(name);
        }
    }
    command.env("RCLONE_CONFIG", settings).arg("--ask-password=false");
    command.stdin(Stdio::null());
    Ok(command)
}

/// Makes an empty settings file in `folder`, encrypted with `key`.
///
/// # Errors
///
/// When rclone isn't there or can't write it.
fn make_settings(folder: &Path, key: &str) -> Result<(), Error> {
    fs::create_dir_all(folder)?;
    // Under another name until it is encrypted: a file that isn't must never be taken for the settings.
    let settings = folder.join("rclone.new");
    // It takes a file with something in it. This says nothing.
    fs::write(&settings, "[none]\ntype = memory\n")?;
    let system = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let mut says = std::ffi::OsString::from("--password-command=\"");
    says.push(PathBuf::from(system).join(r"System32\cmd.exe"));
    says.push(format!("\" /d /c echo %{KEY}%"));
    let mut command = command(&settings)?;
    command.args(["config", "encryption", "set"]).arg(says).env(KEY, key);
    let out = command.output()?;
    if out.status.success() && is_encrypted(&settings) {
        return Ok(fs::rename(&settings, folder.join(SETTINGS))?);
    }
    fs::remove_file(&settings)?;
    Err(Error::Rclone(String::from_utf8_lossy(&out.stderr).trim().to_string()))
}

/// Whether the settings file at `path` is there and encrypted.
pub(crate) fn is_encrypted(path: &Path) -> bool {
    let mark = b"RCLONE_ENCRYPT_V0:";
    fs::read(path).is_ok_and(|text| text.windows(mark.len()).any(|part| part == mark))
}

/// Keeps `folder` for one rclone. It is given back when the file is closed.
///
/// # Errors
///
/// When another has it.
pub(crate) fn hold(folder: &Path) -> Result<fs::File, Error> {
    fs::create_dir_all(folder)?;
    fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .open(folder.join("in-use"))
        .map_err(|_| Error::InUse)
}

impl Daemon {
    /// Starts rclone with the settings in `folder`, which `key` opens. Makes them when there are none. `held` is
    /// what [`hold`] gave for the folder.
    ///
    /// # Errors
    ///
    /// When rclone isn't there, doesn't start, or `key` isn't theirs.
    pub(crate) fn start(folder: &Path, key: &str, held: fs::File) -> Result<Self, Error> {
        let settings = folder.join(SETTINGS);
        if !is_encrypted(&settings) {
            make_settings(folder, key)?;
        }
        let password = random(24)?;
        let mut command = command(&settings)?;
        command.args(["rcd", "--rc-addr=127.0.0.1:0", "--use-json-log", "--log-level=NOTICE"]);
        command
            .arg(format!("--rc-user={USER}"))
            .env("RCLONE_RC_PASS", &password);
        command
            .env("RCLONE_CONFIG_PASS", key)
            .env("RCLONE_CACHE_DIR", folder.join("cache"));
        command.stdout(Stdio::null()).stderr(Stdio::piped());
        let mut child = proc::spawn_tool(&mut command)?;
        let said = Arc::new(Mutex::new(VecDeque::new()));
        let (found, port) = mpsc::channel();
        if let Some(lines) = child.stderr.take() {
            let said = Arc::clone(&said);
            std::thread::Builder::new()
                .name("rclone".into())
                .spawn(move || listen(lines, &found, &said))?;
        }
        let mut daemon = Self {
            child,
            port: 0,
            password,
            said,
            _held: held,
        };
        match port.recv_timeout(STARTS_IN) {
            Ok(port) => daemon.port = port,
            // The channel closes when rclone does, so what it said is known.
            Err(_) => return Err(daemon.why()),
        }
        Ok(daemon)
    }

    /// Why it ended, by its last words.
    fn why(&self) -> Error {
        let said = self.said.lock().unwrap_or_else(PoisonError::into_inner);
        let all = said.iter().cloned().collect::<Vec<_>>().join("\n");
        if all.contains("unable to decrypt configuration") {
            return Error::KeyIsGone;
        }
        Error::Rclone(said.back().cloned().unwrap_or_default())
    }

    /// Whether it still runs.
    pub(crate) fn runs(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// Has rclone do `what` with `input`, for at most as long as `most`: its answer.
    ///
    /// # Errors
    ///
    /// What rclone says, or when it doesn't answer in time or is stopped.
    pub(crate) fn call(&self, what: &str, input: &Value, most: Duration, stop: &AtomicBool) -> Result<Value, Error> {
        self.line().call(what, input, most, stop)
    }

    /// The way to it, for whoever asks from another thread.
    pub(crate) fn line(&self) -> Line {
        Line {
            port: self.port,
            password: self.password.clone(),
        }
    }

    /// Settings of the connection, with `parameters` over what it has. When rclone asks something, its own answer to that
    /// is taken: among them is the sign-in in the browser, which takes as long as the person does.
    ///
    /// # Errors
    ///
    /// As [`Daemon::call`].
    pub(crate) fn set(
        &self,
        backend: &str,
        parameters: &Map<String, Value>,
        most: Duration,
        stop: &AtomicBool,
    ) -> Result<(), Error> {
        let known = self.settings(stop)?.get("type").and_then(Value::as_str) == Some(backend);
        let mut opt = json!({"obscure": true, "nonInteractive": true});
        let first = if known { "config/update" } else { "config/create" };
        // GFiles opens the browser: one that rclone starts would end with it, and would know its passwords.
        let ours = json!({NO_BROWSER: "true"});
        let mut parameters = parameters.clone();
        if let Value::Object(ours) = &ours {
            parameters.extend(ours.clone());
        }
        let mut input = json!({"name": REMOTE, "type": backend, "parameters": parameters, "opt": opt});
        let mut said = self.call(first, &input, most, stop)?;
        // One question after the other; none of the services has as many.
        for _ in 0..24 {
            let state = said
                .get("State")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            if let Some(error) = said
                .get("Error")
                .and_then(Value::as_str)
                .filter(|error| !error.is_empty())
            {
                return Err(crate::trouble::from_rclone(error));
            }
            if state.is_empty() {
                return Ok(());
            }
            opt = json!({"nonInteractive": true, "continue": true, "state": state, "result": own_answer(&said)});
            input = json!({"name": REMOTE, "parameters": ours, "opt": opt});
            said = self.call("config/update", &input, most, stop)?;
        }
        Err(Error::Rclone("it asks without end".into()))
    }

    /// The connection's settings as rclone has them, with its passwords made unreadable.
    ///
    /// # Errors
    ///
    /// As [`Daemon::call`].
    pub(crate) fn settings(&self, stop: &AtomicBool) -> Result<Value, Error> {
        self.call("config/get", &json!({"name": REMOTE}), Duration::from_secs(10), stop)
    }

    /// Ends it in its own way, and in ours when that takes too long.
    pub(crate) fn quit(mut self) {
        let _ = self.call("core/quit", &json!({}), Duration::from_secs(3), &AtomicBool::new(false));
        let until = Instant::now() + Duration::from_secs(3);
        while self.runs() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(30));
        }
    }
}

impl Line {
    /// As [`Daemon::call`].
    ///
    /// # Errors
    ///
    /// As [`Daemon::call`].
    pub(crate) fn call(&self, what: &str, input: &Value, most: Duration, stop: &AtomicBool) -> Result<Value, Error> {
        let body = input.to_string();
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, self.port));
        let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(5))?;
        // An old version of the protocol: the answer ends with the connection and comes in one piece.
        let head = format!(
            "POST /{what} HTTP/1.0\r\nHost: 127.0.0.1\r\nAuthorization: Basic {}\r\nContent-Type: application/json\r\n\
             Content-Length: {}\r\n\r\n",
            base64(format!("{USER}:{}", self.password).as_bytes()),
            body.len(),
        );
        stream.write_all(head.as_bytes())?;
        stream.write_all(body.as_bytes())?;
        stream.set_read_timeout(Some(Duration::from_millis(200)))?;
        let until = Instant::now() + most;
        let (mut all, mut part) = (Vec::new(), [0; 16 << 10]);
        loop {
            if stop.load(Ordering::SeqCst) {
                return Err(Error::Stopped);
            }
            match stream.read(&mut part) {
                Ok(0) => break,
                Ok(count) => all.extend_from_slice(&part[..count]),
                Err(error) if matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {
                    if Instant::now() > until {
                        return Err(Error::NoAnswer);
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error.into()),
            }
        }
        answer(&all)
    }
}

/// What rclone would answer to its own question.
fn own_answer(said: &Value) -> String {
    let option = said.get("Option").unwrap_or(&Value::Null);
    let text = |value: Option<&Value>| value.and_then(Value::as_str).unwrap_or_default().to_string();
    let own = text(option.get("DefaultStr"));
    if !own.is_empty() || option.get("Exclusive").and_then(Value::as_bool) != Some(true) {
        return own;
    }
    text(
        option
            .get("Examples")
            .and_then(|all| all.get(0))
            .and_then(|first| first.get("Value")),
    )
}

/// Reads what rclone says: first the port it answers on, then its complaints, of which the last ones are kept.
fn listen(lines: impl Read, found: &mpsc::Sender<u16>, said: &Mutex<VecDeque<String>>) {
    for line in BufReader::new(lines).lines() {
        let Ok(line) = line else { continue };
        let text = serde_json::from_str::<Value>(&line)
            .ok()
            .and_then(|line| Some(line.get("msg")?.as_str()?.trim().to_string()))
            .unwrap_or(line);
        if let Some(port) = port_in(&text) {
            let _ = found.send(port);
        }
        if let Some(page) = sign_in_page(&text) {
            let _ = glint_win::shell::open::with_open_verb(page.as_ref());
        }
        let mut said = said.lock().unwrap_or_else(PoisonError::into_inner);
        said.push_back(text);
        if said.len() > LINES {
            said.pop_front();
        }
    }
}

fn port_in(line: &str) -> Option<u16> {
    let rest = line.strip_prefix("Serving remote control on http://127.0.0.1:")?;
    rest.trim_end_matches('/').parse().ok()
}

/// The page to sign in at, which rclone has on this PC and which leads on to the cloud's.
fn sign_in_page(line: &str) -> Option<&str> {
    let page = line.strip_prefix("Please go to the following link: ")?.trim();
    page.starts_with("http://127.0.0.1:").then_some(page)
}

/// What an answer holds.
///
/// # Errors
///
/// What rclone says went wrong, or when it isn't an answer.
fn answer(all: &[u8]) -> Result<Value, Error> {
    let strange = || Error::Rclone("a strange answer".into());
    let split = all
        .windows(4)
        .position(|part| part == b"\r\n\r\n")
        .ok_or_else(strange)?;
    let (head, body) = (&all[..split], &all[split + 4..]);
    let status = head.split(|byte| *byte == b' ').nth(1).ok_or_else(strange)?;
    let body: Value = serde_json::from_slice(body).map_err(|_| strange())?;
    if status == b"200" {
        return Ok(body);
    }
    let error = body.get("error").and_then(Value::as_str).unwrap_or_default();
    Err(crate::trouble::from_rclone(error))
}

/// `bytes` as Base64.
pub(crate) fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for three in bytes.chunks(3) {
        let all = three.iter().fold(0u32, |all, byte| (all << 8) | u32::from(*byte)) << (8 * (3 - three.len()));
        for at in 0..4 {
            let letter = LETTERS[(all >> (18 - 6 * at)) as usize & 63];
            out.push(if at <= three.len() { char::from(letter) } else { '=' });
        }
    }
    out
}

/// What `text` in Base64 stands for. None when it isn't that.
pub(crate) fn from_base64(text: &str) -> Option<Vec<u8>> {
    let (mut out, mut all, mut bits) = (Vec::new(), 0u32, 0);
    for letter in text.trim_end_matches('=').bytes() {
        let six = match letter {
            b'A'..=b'Z' => letter - b'A',
            b'a'..=b'z' => letter - b'a' + 26,
            b'0'..=b'9' => letter - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        all = ((all << 6) | u32::from(six)) & 0xff_ffff;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((all >> bits) & 0xff) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_goes_there_and_back() {
        for (plain, coded) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foobar?", "Zm9vYmFyPw=="),
        ] {
            assert_eq!(base64(plain.as_bytes()), coded);
            assert_eq!(from_base64(coded).as_deref(), Some(plain.as_bytes()));
        }
        assert_eq!(from_base64("a b"), None);
    }

    #[test]
    fn an_answer_is_read_and_a_failure_is_one() {
        let good = b"HTTP/1.0 200 OK\r\nContent-Type: application/json\r\n\r\n{\"a\":1}";
        assert_eq!(answer(good).expect("one")["a"], 1);
        let bad = b"HTTP/1.0 500 Internal Server Error\r\n\r\n{\"error\":\"dial tcp: lookup x: no such host\"}";
        assert!(matches!(answer(bad), Err(Error::NoServer)));
        assert!(answer(b"what?").is_err());
    }

    #[test]
    fn rclones_own_answer_is_its_default_or_the_first_of_a_list() {
        let asked = |option: Value| json!({"State": "x", "Option": option});
        assert_eq!(
            own_answer(&asked(json!({"DefaultStr": "true", "Exclusive": true}))),
            "true"
        );
        let drives = json!({"DefaultStr": "", "Exclusive": true, "Examples": [{"Value": "b!1"}, {"Value": "b!2"}]});
        assert_eq!(own_answer(&asked(drives)), "b!1");
        assert_eq!(own_answer(&asked(json!({"DefaultStr": "", "Exclusive": false}))), "");
    }

    #[test]
    fn only_a_page_on_this_pc_is_opened_to_sign_in() {
        let page = "http://127.0.0.1:53682/auth?state=x";
        let line = |page: &str| format!("Please go to the following link: {page}\n");
        assert_eq!(sign_in_page(&line(page)), Some(page));
        assert_eq!(sign_in_page(&line("http://example.com/")), None);
        assert_eq!(sign_in_page(page), None);
    }

    #[test]
    fn the_port_is_read_from_its_own_line_alone() {
        assert_eq!(
            port_in("Serving remote control on http://127.0.0.1:54134/"),
            Some(54134)
        );
        assert_eq!(port_in("could be Serving remote control on http://127.0.0.1:1/"), None);
    }
}
