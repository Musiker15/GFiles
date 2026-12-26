//! A connection as it is saved: everything but what is secret.

use serde::{Deserialize, Serialize};

/// A server or a cloud that opens like a drive or a folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Connection {
    /// Names its folder and its key, for good.
    pub id: String,
    /// What it is called.
    pub name: String,
    /// What it leads to.
    pub service: Service,
    /// The folder there that it opens. Empty for the first one.
    #[serde(default)]
    pub folder: String,
    /// Where it is on this PC.
    #[serde(default)]
    pub place: Place,
    /// It connects as GFiles starts.
    #[serde(default)]
    pub at_start: bool,
}

/// What a connection leads to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Service {
    /// A server with SSH.
    Sftp {
        /// Its name or address.
        host: String,
        /// 22, mostly.
        port: u16,
        /// Who signs in.
        user: String,
        /// How.
        #[serde(default)]
        by: SshSignIn,
    },
    /// A server with FTP.
    Ftp {
        /// Its name or address.
        host: String,
        /// 21, mostly.
        port: u16,
        /// Who signs in.
        user: String,
        /// How what is sent is encrypted.
        #[serde(default)]
        tls: FtpTls,
    },
    /// A web server with `WebDAV`, such as a Nextcloud.
    #[serde(rename = "webdav")]
    WebDav {
        /// Its address.
        url: String,
        /// What runs there.
        #[serde(default)]
        vendor: Vendor,
        /// Who signs in.
        user: String,
    },
    /// Google Drive, with the client ID everyone makes for themselves.
    GoogleDrive {
        /// That ID.
        client: String,
    },
    /// `OneDrive`.
    #[serde(rename = "onedrive")]
    OneDrive,
    /// Dropbox.
    Dropbox,
}

/// How someone signs in over SSH.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SshSignIn {
    /// With a password.
    #[default]
    Password,
    /// With the key in this file.
    KeyFile(String),
    /// With a key that the SSH agent of this PC has: each of them is tried.
    Agent,
    /// With this one of the agent's keys, told by the file with its public half.
    AgentKey(String),
}

/// How what goes to an FTP server is encrypted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FtpTls {
    /// Once connected (`AUTH TLS`).
    #[default]
    Explicit,
    /// From the first byte.
    Implicit,
    /// Not at all: the password can be read on the way.
    None,
}

/// What a `WebDAV` server is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Vendor {
    /// A Nextcloud.
    #[default]
    Nextcloud,
    /// An ownCloud.
    Owncloud,
    /// Any other.
    Other,
}

/// Where a connection is on this PC.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Place {
    /// The last drive letter that is free.
    #[default]
    AnyDrive,
    /// This drive letter.
    Drive(char),
    /// A folder in `GFiles` in the person's own folder.
    Folder,
}

/// What must not be written where others can read it. It goes into rclone's encrypted settings and nowhere else.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Secrets {
    /// The password, or that of the key file.
    pub password: String,
    /// The secret that goes with a client ID.
    pub client: String,
}

impl std::fmt::Debug for Secrets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secrets")
    }
}

impl Service {
    /// Whether signing in is done in the browser.
    #[must_use]
    pub const fn in_browser(&self) -> bool {
        matches!(self, Self::GoogleDrive { .. } | Self::OneDrive | Self::Dropbox)
    }

    /// What rclone calls it.
    #[must_use]
    pub const fn backend(&self) -> &'static str {
        match self {
            Self::Sftp { .. } => "sftp",
            Self::Ftp { .. } => "ftp",
            Self::WebDav { .. } => "webdav",
            Self::GoogleDrive { .. } => "drive",
            Self::OneDrive => "onedrive",
            Self::Dropbox => "dropbox",
        }
    }

    /// The server's address as someone knows it. None for a cloud.
    #[must_use]
    pub fn host(&self) -> Option<&str> {
        match self {
            Self::Sftp { host, .. } | Self::Ftp { host, .. } => Some(host),
            Self::WebDav { url, .. } => {
                let rest = url.split_once("://").map_or(url.as_str(), |(_, rest)| rest);
                rest.split(['/', '?', '#']).next()
            }
            _ => None,
        }
    }

    /// What is missing before it can be tried.
    #[must_use]
    pub fn complete(&self) -> bool {
        match self {
            Self::Sftp { host, user, by, .. } => {
                let key = !matches!(by, SshSignIn::KeyFile(file) | SshSignIn::AgentKey(file) if file.trim().is_empty());
                !host.trim().is_empty() && !user.trim().is_empty() && key
            }
            Self::Ftp { host, user, .. } => !host.trim().is_empty() && !user.trim().is_empty(),
            Self::WebDav { url, .. } => {
                self.host().is_some_and(|host| !host.is_empty()) && !url.contains(char::is_whitespace)
            }
            Self::GoogleDrive { client } => !client.trim().is_empty(),
            Self::OneDrive | Self::Dropbox => true,
        }
    }

    /// The settings rclone takes for it, by their names there. A password that is empty is left out, so the one kept
    /// stays.
    #[must_use]
    pub fn parameters(&self, secrets: &Secrets) -> serde_json::Map<String, serde_json::Value> {
        let mut all: Vec<(&str, String)> = Vec::new();
        let mut password = "pass";
        match self {
            Self::Sftp { host, port, user, by } => {
                all.extend([
                    ("host", host.trim().into()),
                    ("port", port.to_string()),
                    ("user", user.trim().into()),
                ]);
                let (file, agent) = match by {
                    SshSignIn::Password => ("", false),
                    SshSignIn::KeyFile(file) => (file.trim(), false),
                    SshSignIn::Agent => ("", true),
                    // With the agent, rclone takes this file for the public half and offers the server no other key.
                    SshSignIn::AgentKey(file) => (file.trim(), true),
                };
                if !file.is_empty() && !agent {
                    password = "key_file_pass";
                }
                all.push(("key_file", file.into()));
                // Where it is one of PuTTY's, the key itself comes here, and goes with the file.
                all.push(("key_pem", String::new()));
                all.push(("key_use_agent", agent.to_string()));
                // Asking the server for checksums runs commands there, which a copy doesn't need.
                all.push(("disable_hashcheck", "true".into()));
            }
            Self::Ftp { host, port, user, tls } => {
                all.extend([
                    ("host", host.trim().into()),
                    ("port", port.to_string()),
                    ("user", user.trim().into()),
                ]);
                all.push(("explicit_tls", (*tls == FtpTls::Explicit).to_string()));
                all.push(("tls", (*tls == FtpTls::Implicit).to_string()));
            }
            Self::WebDav { url, vendor, user } => {
                all.push(("url", web_address(url, *vendor, user)));
                all.push(("vendor", vendor.word().into()));
                all.push(("user", user.trim().into()));
            }
            Self::GoogleDrive { client } => {
                all.push(("client_id", client.trim().into()));
                all.push(("scope", "drive".into()));
                if !secrets.client.is_empty() {
                    all.push(("client_secret", secrets.client.trim().into()));
                }
            }
            Self::OneDrive | Self::Dropbox => {}
        }
        if !secrets.password.is_empty() && !self.in_browser() {
            all.push((password, secrets.password.clone()));
        }
        all.into_iter()
            .map(|(name, value)| (name.to_string(), value.into()))
            .collect()
    }
}

impl Vendor {
    const fn word(self) -> &'static str {
        match self {
            Self::Nextcloud => "nextcloud",
            Self::Owncloud => "owncloud",
            Self::Other => "other",
        }
    }
}

/// The address of a person's files on a `WebDAV` server. For a Nextcloud or an ownCloud the address of its page is
/// enough. One without a scheme gets the encrypted one.
fn web_address(typed: &str, vendor: Vendor, user: &str) -> String {
    let typed = typed.trim().trim_end_matches('/');
    let whole = if typed.contains("://") {
        typed.to_string()
    } else {
        format!("https://{typed}")
    };
    if vendor == Vendor::Other || whole.contains("/remote.php/") {
        return whole;
    }
    let whole = whole.strip_suffix("/index.php").unwrap_or(&whole);
    format!("{whole}/remote.php/dav/files/{}/", encoded(user.trim()))
}

/// `text` as a part of an address.
fn encoded(text: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~@".contains(&byte) {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

/// A new connection's id, made of its name: small letters, digits and dashes, and unlike those `taken`.
#[must_use]
pub(crate) fn new_id<'a>(name: &str, taken: impl IntoIterator<Item = &'a str>) -> String {
    let taken: Vec<&str> = taken.into_iter().collect();
    let mut base = String::new();
    for letter in name.to_lowercase().chars() {
        if letter.is_ascii_alphanumeric() {
            base.push(letter);
        } else if !base.is_empty() && !base.ends_with('-') {
            base.push('-');
        }
    }
    base.truncate(32);
    let base = match base.trim_end_matches('-') {
        "" => "connection",
        base => base,
    };
    let mut id = base.to_string();
    let mut next = 2;
    while taken.contains(&id.as_str()) {
        id = format!("{base}-{next}");
        next += 1;
    }
    id
}

/// `name` as the name of a folder: without what Windows doesn't take in one.
#[must_use]
pub fn folder_name(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|letter| {
            if letter.is_control() || "\\/:*?\"<>|,;".contains(letter) {
                ' '
            } else {
                letter
            }
        })
        .collect();
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    let clean = clean.trim_matches(['.', ' ']);
    let first = clean
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    let device = matches!(first.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (first.len() == 4
            && (first.starts_with("COM") || first.starts_with("LPT"))
            && first.as_bytes()[3].is_ascii_digit());
    match clean {
        "" => "Connection".into(),
        clean if device => format!("{clean} -"),
        clean => clean
            .chars()
            .take(64)
            .collect::<String>()
            .trim_end_matches(['.', ' '])
            .to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value<'a>(all: &'a serde_json::Map<String, serde_json::Value>, name: &str) -> Option<&'a str> {
        all.get(name)?.as_str()
    }

    #[test]
    fn a_connection_is_saved_without_its_secrets_and_read_again() {
        let connection = Connection {
            id: "nas".into(),
            name: "Größe".into(),
            service: Service::Sftp {
                host: "nas".into(),
                port: 22,
                user: "me".into(),
                by: SshSignIn::KeyFile(r"C:\key".into()),
            },
            folder: String::new(),
            place: Place::Drive('N'),
            at_start: true,
        };
        let text = serde_json::to_string(&connection).expect("text");
        assert_eq!(serde_json::from_str::<Connection>(&text).expect("read"), connection);
        assert_eq!(
            format!(
                "{:?}",
                Secrets {
                    password: "x1y2".into(),
                    client: String::new()
                }
            ),
            "Secrets"
        );
    }

    #[test]
    fn a_sign_in_with_the_agent_that_was_saved_before_a_key_could_be_chosen_is_read() {
        let read = |text| serde_json::from_str::<SshSignIn>(text).expect("read");
        assert_eq!(read(r#""agent""#), SshSignIn::Agent);
        assert_eq!(read(r#"{"agent-key":"k.pub"}"#), SshSignIn::AgentKey("k.pub".into()));
    }

    #[test]
    fn a_password_goes_where_it_belongs_and_an_empty_one_leaves_the_kept_one_alone() {
        let secret = Secrets {
            password: "pw".into(),
            client: String::new(),
        };
        let ssh = |by| Service::Sftp {
            host: " h ".into(),
            port: 2222,
            user: "u".into(),
            by,
        };
        let with = ssh(SshSignIn::Password).parameters(&secret);
        assert_eq!(
            (value(&with, "pass"), value(&with, "host"), value(&with, "port")),
            (Some("pw"), Some("h"), Some("2222"))
        );
        let with = ssh(SshSignIn::KeyFile("k".into())).parameters(&secret);
        assert_eq!(
            (value(&with, "pass"), value(&with, "key_file_pass")),
            (None, Some("pw"))
        );
        let with = ssh(SshSignIn::Agent).parameters(&Secrets::default());
        assert_eq!(
            (value(&with, "pass"), value(&with, "key_use_agent")),
            (None, Some("true"))
        );
        assert_eq!(value(&with, "key_file"), Some(""), "every key of the agent");
        let with = ssh(SshSignIn::AgentKey(r" C:\k.pub ".into())).parameters(&Secrets::default());
        assert_eq!(
            (value(&with, "key_use_agent"), value(&with, "key_file")),
            (Some("true"), Some(r"C:\k.pub")),
            "only this one"
        );
        assert_eq!(value(&Service::OneDrive.parameters(&secret), "pass"), None);
    }

    #[test]
    fn a_nextcloud_is_found_by_the_address_of_its_page() {
        let at = |typed| web_address(typed, Vendor::Nextcloud, "jo ä");
        assert_eq!(
            at("cloud.example.com/"),
            "https://cloud.example.com/remote.php/dav/files/jo%20%C3%A4/"
        );
        assert_eq!(
            at("https://example.com/nc/index.php"),
            "https://example.com/nc/remote.php/dav/files/jo%20%C3%A4/"
        );
        let whole = "https://example.com/remote.php/dav/files/jo";
        assert_eq!(at(whole), whole);
        assert_eq!(web_address("http://nas:5005/x", Vendor::Other, ""), "http://nas:5005/x");
    }

    #[test]
    fn ids_and_folder_names_are_safe() {
        assert_eq!(new_id("Mein NAS!", []), "mein-nas");
        assert_eq!(new_id("NAS", ["nas", "nas-2"]), "nas-3");
        assert_eq!(new_id("日本", []), "connection");
        assert_eq!(folder_name(r"..\..\Windows"), "Windows");
        assert_eq!(folder_name("a/b: c."), "a b c");
        assert_eq!(folder_name("con"), "con -");
        assert_eq!(folder_name("..."), "Connection");
    }
}
