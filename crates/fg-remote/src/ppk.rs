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
    let password = Some(password).filter(|password| !password.is_empty());
    match as_openssh(&text, password) {
        Ok(key) => {
            settings.insert("key_pem".into(), key.into());
            // The key is open now; rclone's settings are what is encrypted.
            settings.insert("key_file_pass".into(), "".into());
        }
        Err(_) if password.is_none() && has_it => {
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
fn as_openssh(text: &str, password: Option<&str>) -> Result<String, Error> {
    let key = PrivateKey::from_ppk(text, password.map(str::to_string)).map_err(|error| why(&error))?;
    let lines = key.to_openssh(LineEnding::LF).map_err(|_| Error::KeyFile)?;
    Ok(lines.replace('\n', "\\n"))
}

/// What `error` means: with a wrong password, the file's own check of what came out of it fails. The crate doesn't let
/// anyone name its errors about these files, so they are told apart by what they say.
fn why(error: &ssh_key::Error) -> Error {
    let ssh_key::Error::Ppk(error) = error else {
        return Error::KeyFile;
    };
    match error.to_string().as_str() {
        "incorrect MAC" | "private key is encrypted" => Error::KeyPassword,
        _ => Error::KeyFile,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_opened_with_its_password_alone() {
        for (index, (text, password)) in crate::tests::PUTTYS.into_iter().enumerate() {
            let key = as_openssh(text, Some(password)).expect("it opens");
            assert!(
                key.starts_with("-----BEGIN OPENSSH PRIVATE KEY-----\\n"),
                "file {index}"
            );
            assert!(!key.contains('\n'), "file {index}");
            let read = PrivateKey::from_openssh(key.replace("\\n", "\n")).expect("a key");
            let public = PrivateKey::from_ppk(text, Some(password.into())).expect("the same");
            assert_eq!(read.public_key().key_data(), public.public_key().key_data());
            // A file without a password opens with none and with any.
            let wrong = format!("{password}{index}");
            for other in [None, Some(wrong.as_str())] {
                let opened = as_openssh(text, other);
                if password.is_empty() {
                    assert!(opened.is_ok(), "file {index}");
                } else {
                    assert!(matches!(opened, Err(Error::KeyPassword)), "file {index}");
                }
            }
        }
        assert!(matches!(as_openssh(BEGINS, None), Err(Error::KeyFile)));
    }
}
