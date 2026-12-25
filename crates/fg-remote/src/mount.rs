//! Connecting: rclone signs in, looks whether the folder is there, and puts it on this PC.

use crate::rclone::{Daemon, REMOTE, from_base64, random};
use crate::{Connection, Error, Place, Secrets, Service, folder_name, is_id, key_name};
use glint_core::remote::{remote_secret, remote_secret_set};
use glint_win::volumes::DriveLetters;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// How long a server may take to answer.
const ANSWERS_IN: Duration = Duration::from_secs(45);
/// How long someone may take to sign in in the browser.
const SIGNS_IN: Duration = Duration::from_mins(10);

/// What goes with an attempt to connect.
#[derive(Clone, Debug, Default)]
pub struct With {
    /// The connection is new or was changed: its settings are written, with these secrets. None leaves them as they are.
    pub secrets: Option<Secrets>,
    /// The server may have another key than before.
    pub new_server_key: bool,
    /// Begins anew, as if it had never been connected. What hasn't gone to the server yet stays.
    pub fresh: bool,
}

/// A connection that is there. It goes when this is dropped, and with GFiles.
pub struct Connected {
    daemon: Daemon,
    mounted_at: String,
    place: PathBuf,
    server_key: Option<String>,
}

/// Connects `connection`, whose things are in its own folder in `folder`.
///
/// # Errors
///
/// When something isn't installed, the server doesn't let in or answer, the place is taken, or `stop` is set.
pub fn connect(folder: &Path, connection: &Connection, with: &With, stop: &AtomicBool) -> Result<Connected, Error> {
    if !is_id(&connection.id) {
        return Err(Error::Io(io::ErrorKind::InvalidInput.into()));
    }
    if !crate::winfsp::is_installed() {
        return Err(Error::NoWinFsp);
    }
    let (daemon, server_key) = sign_in(folder, connection, with, stop)?;
    let (mounted_at, place) = where_to(connection)?;
    let mount = json!({
        "fs": remote(connection, false),
        "mountPoint": mounted_at,
        "mountType": "cmount",
        "mountOpt": mount_options(connection, &place)?,
        "vfsOpt": file_options(&connection.service),
    });
    daemon.call("mount/mount", &mount, ANSWERS_IN, stop)?;
    let connected = Connected {
        daemon,
        mounted_at,
        place,
        server_key,
    };
    // Windows shows it a moment later.
    for _ in 0..50 {
        if fs::metadata(&connected.place).is_ok() {
            return Ok(connected);
        }
        if stop.load(Ordering::SeqCst) {
            return Err(Error::Stopped);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(Error::NoAnswer)
}

/// Signs in and looks at the folder. The key of the server's own, for one that has such.
///
/// # Errors
///
/// As [`connect`].
pub(crate) fn sign_in(
    folder: &Path,
    connection: &Connection,
    with: &With,
    stop: &AtomicBool,
) -> Result<(Daemon, Option<String>), Error> {
    let own = folder.join(&connection.id);
    if with.fresh {
        match fs::remove_file(own.join(crate::rclone::SETTINGS)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error.into()),
            _ => {}
        }
    }
    let daemon = Daemon::start(&own, &key(&own, &connection.id)?)?;
    let service = &connection.service;
    let is_new = daemon.settings(stop)?.get("type").is_none();
    if with.secrets.is_none() && is_new {
        // Its settings are gone: whoever signed in must do so again.
        return Err(Error::KeyIsGone);
    }
    let mut settings = Map::new();
    if let Some(secrets) = &with.secrets {
        settings = service.parameters(secrets);
        // Another server has another key.
        let host = |all: &Value| all.get("host").and_then(Value::as_str).map(str::to_string);
        let before = host(&daemon.settings(stop)?);
        if before.is_some() && before != host(&Value::Object(settings.clone())) {
            settings.insert("host_keys".into(), "".into());
        }
    }
    if with.new_server_key {
        settings.insert("host_keys".into(), "".into());
    }
    if !settings.is_empty() || with.secrets.is_some() {
        let most = if service.in_browser() { SIGNS_IN } else { ANSWERS_IN };
        daemon.set(service.backend(), &settings, most, stop)?;
    }
    let ssh = matches!(service, Service::Sftp { .. });
    let pinned = |daemon: &Daemon| -> Result<Option<String>, Error> {
        let settings = daemon.settings(stop)?;
        Ok(settings.get("host_keys").and_then(Value::as_str).and_then(fingerprint))
    };
    let mut server_key = if ssh { pinned(&daemon)? } else { None };
    if ssh && server_key.is_none() {
        look(&daemon, &remote(connection, true), stop)?;
        server_key = pinned(&daemon)?;
        // An rclone that doesn't know how to keep the key would let in any server that says it is this one.
        if server_key.is_none() {
            return Err(Error::TooOld);
        }
    } else {
        look(&daemon, &remote(connection, false), stop)?;
    }
    Ok((daemon, server_key))
}

/// The key to the settings in `own`: the one kept, or a new one when there are no settings yet.
///
/// # Errors
///
/// When there are settings and no key, or Windows doesn't keep it.
fn key(own: &Path, id: &str) -> Result<String, Error> {
    let settings = own.join(crate::rclone::SETTINGS);
    let failed = |error: Box<dyn std::error::Error + Send + Sync>| Error::Io(io::Error::other(error));
    let name = key_name(id);
    match remote_secret(&name).map_err(|error| failed(error.into()))? {
        Some(key) if settings.exists() => Ok(key),
        None if settings.exists() => {
            // Nothing opens them any more.
            fs::remove_file(&settings)?;
            Err(Error::KeyIsGone)
        }
        _ => {
            let key = random(32)?;
            remote_secret_set(&name, &key).map_err(|error| failed(error.into()))?;
            Ok(key)
        }
    }
}

/// How rclone names the connection's folder. `first` has it take the server's key as it is, and keep it.
fn remote(connection: &Connection, first: bool) -> String {
    let folder = connection.folder.trim().replace('\\', "/");
    let pin = if first { ",pin_host_key=true" } else { "" };
    format!("{REMOTE}{pin}:{folder}")
}

/// Reads the folder once, which fails where it can't be opened.
///
/// # Errors
///
/// What rclone says.
fn look(daemon: &Daemon, remote: &str, stop: &AtomicBool) -> Result<(), Error> {
    let input = json!({"fs": remote, "remote": "", "opt": {"noModTime": true, "noMimeType": true}});
    daemon.call("operations/list", &input, ANSWERS_IN, stop).map(drop)
}

/// The fingerprint of the first of a server's keys, as SSH writes it. None when there is none.
fn fingerprint(keys: &str) -> Option<String> {
    let (kind, key) = keys.split(',').next()?.trim().split_once(' ')?;
    let digest = Sha256::digest(from_base64(key.trim())?);
    let coded = crate::rclone::base64(&digest);
    Some(format!("{kind} SHA256:{}", coded.trim_end_matches('=')))
}

/// Where the connection goes on this PC: as rclone takes it, and as a folder.
///
/// # Errors
///
/// When that is taken, or no letter is free.
fn where_to(connection: &Connection) -> Result<(String, PathBuf), Error> {
    let taken = DriveLetters::now();
    let letter = match connection.place {
        Place::Drive(letter) if letter.is_ascii_alphabetic() && !taken.contains(letter) => letter.to_ascii_uppercase(),
        Place::Drive(_) => return Err(Error::DriveTaken),
        Place::AnyDrive => ('D'..='Z')
            .rev()
            .find(|letter| !taken.contains(*letter))
            .ok_or(Error::DriveTaken)?,
        Place::Folder => {
            let place = folder_place(&connection.name)?;
            let text = glint_model::paths::into_text(place.clone());
            // rclone makes the folder, and wants none there. One with something in it isn't ours.
            match fs::remove_dir(&place) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(Error::PlaceTaken(text)),
                _ => {}
            }
            return Ok((text, place));
        }
    };
    Ok((format!("{letter}:"), format!(r"{letter}:\").into()))
}

/// The folder a connection called `name` is in, in the person's own folder.
///
/// # Errors
///
/// When Windows doesn't say where that is, or the folder around it can't be made.
fn folder_place(name: &str) -> Result<PathBuf, Error> {
    let own = std::env::var_os("USERPROFILE").ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
    let around = PathBuf::from(own).join("GFiles");
    fs::create_dir_all(&around)?;
    Ok(around.join(folder_name(name)))
}

/// How Windows sees it. Only this account may open it: `WinFsp`'s own rule lets in everyone on the PC.
///
/// # Errors
///
/// When Windows doesn't say which account this is.
fn mount_options(connection: &Connection, place: &Path) -> Result<Value, Error> {
    let user = glint_win::security::user_sid().map_err(|error| Error::Io(io::Error::other(error)))?;
    let name = folder_name(&connection.name);
    let as_drive = place.parent().is_none();
    Ok(json!({
        // A network drive has its name from the last part.
        "VolumeName": if as_drive { format!(r"\\gfiles\{name}") } else { name },
        "NetworkMode": as_drive,
        "ExtraOptions": [format!("FileSecurity=D:P(A;;FA;;;SY)(A;;FA;;;{user})")],
    }))
}

/// How rclone keeps files while they are open: whole, on this PC, so every program can write anywhere in them.
fn file_options(service: &Service) -> Value {
    // The clouds say what changed there. For the others, a folder is asked for again after a minute.
    let remembered = if service.in_browser() { "5m" } else { "1m" };
    json!({
        "CacheMode": "full",
        "CacheMaxAge": "24h",
        "CacheMaxSize": "10G",
        "CacheMinFreeSpace": "2G",
        "DirCacheTime": remembered,
        "WriteBack": "1s",
    })
}

impl Connected {
    /// The drive or the folder it is.
    #[must_use]
    pub fn place(&self) -> &Path {
        &self.place
    }

    /// The fingerprint of the server's key, of one with SSH.
    #[must_use]
    pub fn server_key(&self) -> Option<&str> {
        self.server_key.as_deref()
    }

    /// Whether it is still there: rclone may have been ended by someone.
    pub fn is_there(&mut self) -> bool {
        self.daemon.runs()
    }

    /// How many files are still on their way to the server. None when rclone doesn't say.
    #[must_use]
    pub fn on_the_way(&self) -> Option<u64> {
        let stats = self
            .daemon
            .call("vfs/stats", &json!({}), Duration::from_secs(3), &AtomicBool::new(false))
            .ok()?;
        let cache = stats.get("diskCache")?;
        let of = |name| cache.get(name).and_then(Value::as_u64).unwrap_or(0);
        Some(of("uploadsInProgress") + of("uploadsQueued"))
    }

    /// Takes it off this PC. What hasn't gone to the server goes there at the next connection.
    ///
    /// # Errors
    ///
    /// When a program still has a file open in it: then it stays.
    pub fn disconnect(self) -> Result<(), Box<(Self, Error)>> {
        let input = json!({"mountPoint": self.mounted_at});
        match self.daemon.call(
            "mount/unmount",
            &input,
            Duration::from_secs(20),
            &AtomicBool::new(false),
        ) {
            Ok(_) => {
                self.daemon.quit();
                Ok(())
            }
            Err(error) => Err(Box::new((self, error))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_servers_key_is_shown_as_ssh_shows_it() {
        let keys = "ecdsa-sha2-nistp256 AAAAE2VjZHNhLXNoYTItbmlzdHAyNTYAAAAIbmlzdHAyNTYAAABBBOFdvf14hNcUHgyKN9Xox2ip3pphazLml3EAGbpZnXt8VCPngJCXtcZLkVCZL23r0gRNGglw31YyWSkkN/iVssk=,x y";
        let shown = fingerprint(keys).expect("one");
        assert!(
            shown.starts_with("ecdsa-sha2-nistp256 SHA256:") && !shown.ends_with('='),
            "{shown}"
        );
        assert_eq!(fingerprint(""), None);
    }
}
