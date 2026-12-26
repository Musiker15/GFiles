//! `PuTTY`'s key files (`.ppk`). rclone reads only `OpenSSH`'s, so such a key goes into rclone's encrypted settings as
//! `OpenSSH` writes it, and the file stays as it is.

use crate::Error;
use serde_json::{Map, Value};
use ssh_key::{LineEnding, PrivateKey};
use std::{fs::File, io::Read as _};

/// How such a file begins.
const BEGINS: &str = "PuTTY-User-Key-File-";
/// No key file is as long as this.
const MOST: u64 = 64 * 1024;

/// Puts the key itself into `settings`, which are for rclone, where they name a file of `PuTTY`'s. `password` opens it.
/// `before` are the settings so far: the key in them stays when it came from the same file and nobody typed a password.
///
/// # Errors
///
/// When the file is broken, or `password` doesn't open it.
pub(crate) fn take_in(settings: &mut Map<String, Value>, password: &str, before: &Value) -> Result<(), Error> {
    let of = |all: &Map<String, Value>, name: &str| {
        let text = all.get(name).and_then(Value::as_str);
        text.unwrap_or_default().to_string()
    };
    let file = of(settings, "key_file");
    if file.is_empty() || of(settings, "key_use_agent") == "true" {
        return Ok(());
    }
    let Some(text) = read(&file) else { return Ok(()) };
    let has_it = before
        .as_object()
        .is_some_and(|before| of(before, "key_file") == file && !of(before, "key_pem").is_empty());
    match as_openssh(&text, password) {
        Ok(key) => {
            settings.insert("key_pem".into(), key.into());
            // The key is open now; rclone's settings are what is encrypted.
            settings.insert("key_file_pass".into(), "".into());
        }
        Err(_) if password.is_empty() && has_it => {
            settings.remove("key_pem");
        }
        Err(error) => return Err(error),
    }
    Ok(())
}

/// What is in `file`, if that is one of `PuTTY`'s. What is wrong with any other, rclone says.
fn read(file: &str) -> Option<String> {
    let mut all = Vec::new();
    File::open(file).ok()?.take(MOST).read_to_end(&mut all).ok()?;
    let text = String::from_utf8(all).ok()?;
    text.starts_with(BEGINS).then_some(text)
}

/// The key as `OpenSSH` writes it, on the one line that rclone takes.
///
/// # Errors
///
/// When it is broken, or `password` doesn't open it.
fn as_openssh(text: &str, password: &str) -> Result<String, Error> {
    let password = (!password.is_empty()).then(|| password.to_string());
    let key = PrivateKey::from_ppk(text, password).map_err(|_| Error::KeyFile)?;
    let lines = key.to_openssh(LineEnding::LF).map_err(|_| Error::KeyFile)?;
    Ok(lines.replace('\n', "\\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_opened_with_its_password_alone() {
        for (text, password) in crate::tests::PUTTYS {
            let key = as_openssh(text, password).expect("it opens");
            assert!(key.starts_with("-----BEGIN OPENSSH PRIVATE KEY-----\\n"), "{password}");
            assert!(!key.contains('\n'));
            let read = PrivateKey::from_openssh(key.replace("\\n", "\n")).expect("a key");
            let public = PrivateKey::from_ppk(text, Some(password.into())).expect("the same");
            assert_eq!(read.public_key().key_data(), public.public_key().key_data());
            if !password.is_empty() {
                assert!(matches!(as_openssh(text, ""), Err(Error::KeyFile)));
                assert!(matches!(as_openssh(text, "wrong"), Err(Error::KeyFile)));
            }
        }
        assert!(matches!(as_openssh("PuTTY-User-Key-File-3: ", ""), Err(Error::KeyFile)));
    }
}
