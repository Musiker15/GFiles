//! `PuTTY`'s key files (`.ppk`). rclone reads only `OpenSSH`'s, so such a key goes into rclone's encrypted settings as
//! `OpenSSH` writes it, and the file stays as it is.

use crate::Error;
use crate::rclone::{base64, from_base64};
use aes::Aes256;
use argon2::{Algorithm, Argon2, Params, Version};
use cbc::Decryptor;
use cbc::cipher::block_padding::NoPadding;
use cbc::cipher::{BlockModeDecrypt as _, KeyIvInit as _};
use hmac::{Hmac, KeyInit, Mac};
use serde_json::{Map, Value};
use sha1::Sha1;
use sha2::{Digest as _, Sha256};
use ssh_key::{LineEnding, PrivateKey};
use std::collections::HashMap;
use std::{fs::File, io::Read as _};
use windows::Win32::Globalization::{CP_ACP, WideCharToMultiByte};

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
    let file = Ppk::read(text).ok_or(Error::KeyFile)?;
    let ways = match password {
        Some(password) if file.is_encrypted => coded(password),
        None if file.is_encrypted => return Err(Error::KeyPassword),
        _ => vec![Vec::new()],
    };
    let mut opened = Err(Error::KeyPassword);
    for way in ways {
        opened = file.open(&way);
        if !matches!(opened, Err(Error::KeyPassword)) {
            break;
        }
    }
    let private = opened?;
    let key = PrivateKey::from_ppk(file.plain(&private), None).map_err(|_| Error::KeyFile)?;
    let lines = key.to_openssh(LineEnding::LF).map_err(|_| Error::KeyFile)?;
    Ok(lines.replace('\n', "\\n"))
}

/// `password` in the encodings that programs made such files with: UTF-8, and before that the PC's own, which `WinSCP`
/// still takes. The last one is for files from another PC.
fn coded(password: &str) -> Vec<Vec<u8>> {
    let mut all = vec![password.as_bytes().to_vec()];
    if !password.is_ascii() {
        let wide: Vec<u16> = password.encode_utf16().collect();
        for page in [CP_ACP, WESTERN] {
            // SAFETY: Both slices are valid for the call, and it writes no more than the second one holds.
            let coded = |out: Option<&mut [u8]>| unsafe { WideCharToMultiByte(page, 0, &wide, out, None, None) };
            let mut way = vec![0; usize::try_from(coded(None)).unwrap_or_default()];
            if coded(Some(&mut way)) > 0 && !all.contains(&way) {
                all.push(way);
            }
        }
    }
    all
}

/// Windows' encoding for Western Europe.
const WESTERN: u32 = 1252;

/// A key file, as it is written ([the format](https://tartarus.org/~simon/putty-snapshots/htmldoc/AppendixC.html)).
struct Ppk<'a> {
    is_v2: bool,
    kind: &'a str,
    is_encrypted: bool,
    comment: &'a str,
    public: Vec<u8>,
    private: Vec<u8>,
    /// How the key to it is made of the password. Version 2 has a way of its own.
    argon2: Option<(Argon2<'a>, Vec<u8>)>,
    proof: Vec<u8>,
}

impl<'a> Ppk<'a> {
    /// What `text` says. None when something is missing or unknown.
    fn read(text: &'a str) -> Option<Self> {
        let mut lines = text.lines();
        let (version, kind) = lines.next()?.strip_prefix(BEGINS)?.split_once(": ")?;
        let is_v2 = match version {
            "2" => true,
            "3" => false,
            _ => return None,
        };
        let (mut fields, mut public, mut private) = (HashMap::new(), None, None);
        while let Some(line) = lines.next() {
            let Some((name, value)) = line.split_once(": ") else {
                continue;
            };
            if let "Public-Lines" | "Private-Lines" = name {
                let coded: String = lines.by_ref().take(value.parse().ok()?).collect();
                let half = if name == "Public-Lines" {
                    &mut public
                } else {
                    &mut private
                };
                *half = Some(from_base64(&coded)?);
            } else {
                fields.insert(name, value);
            }
        }
        let is_encrypted = match *fields.get("Encryption")? {
            "none" => false,
            "aes256-cbc" => true,
            _ => return None,
        };
        let argon2 = if is_encrypted && !is_v2 {
            let number = |name| fields.get(name)?.parse::<u32>().ok();
            let memory = number("Argon2-Memory")?;
            let (rounds, threads) = (number("Argon2-Passes")?, number("Argon2-Parallelism")?);
            // More than any program asks for: such a file would only keep this PC busy.
            if memory > 1 << 20 || rounds > 1 << 10 || threads > 64 {
                return None;
            }
            let how = match *fields.get("Key-Derivation")? {
                "Argon2id" => Algorithm::Argon2id,
                "Argon2i" => Algorithm::Argon2i,
                "Argon2d" => Algorithm::Argon2d,
                _ => return None,
            };
            let params = Params::new(memory, rounds, threads, None).ok()?;
            let salt = from_hex(fields.get("Argon2-Salt")?)?;
            Some((Argon2::new(how, Version::V0x13, params), salt))
        } else {
            None
        };
        Some(Self {
            is_v2,
            kind,
            is_encrypted,
            comment: fields.get("Comment")?,
            public: public?,
            private: private?,
            argon2,
            proof: from_hex(fields.get("Private-MAC")?)?,
        })
    }

    /// The private half, opened with `password`.
    ///
    /// # Errors
    ///
    /// When that isn't the password, or the file isn't as it was written.
    fn open(&self, password: &[u8]) -> Result<Vec<u8>, Error> {
        // The key, where the cipher starts, and what proves the file.
        let mut made = Vec::new();
        if let Some((argon2, salt)) = &self.argon2 {
            made.resize(80, 0);
            let done = argon2.hash_password_into(password, salt, &mut made);
            done.map_err(|_| Error::KeyFile)?;
        } else if self.is_v2 {
            let digest = |first: &[u8]| Sha1::new().chain_update(first).chain_update(password).finalize();
            made.extend_from_slice(&digest(&0u32.to_be_bytes()));
            made.extend_from_slice(&digest(&1u32.to_be_bytes())[..12]);
            made.resize(48, 0);
            made.extend_from_slice(&digest(b"putty-private-key-file-mac-key"));
        }
        let mut private = self.private.clone();
        if self.is_encrypted {
            if !private.len().is_multiple_of(16) {
                return Err(Error::KeyFile);
            }
            let cipher = Decryptor::<Aes256>::new_from_slices(&made[..32], &made[32..48]);
            let cipher = cipher.map_err(|_| Error::KeyFile)?;
            let done = cipher.decrypt_padded::<NoPadding>(&mut private);
            done.map_err(|_| Error::KeyFile)?;
        }
        let proves = made.get(48..).unwrap_or_default();
        let written = self.written(&private);
        let is_right = if self.is_v2 {
            proven::<Hmac<Sha1>>(proves, &written, &self.proof)
        } else {
            proven::<Hmac<Sha256>>(proves, &written, &self.proof)
        };
        match is_right {
            true => Ok(private),
            false if self.is_encrypted => Err(Error::KeyPassword),
            false => Err(Error::KeyFile),
        }
    }

    /// What the file's own proof is about, with `private` as the private half.
    fn written(&self, private: &[u8]) -> Vec<u8> {
        let how = if self.is_encrypted { "aes256-cbc" } else { "none" };
        let parts = [
            self.kind.as_bytes(),
            how.as_bytes(),
            self.comment.as_bytes(),
            &self.public,
            private,
        ];
        parts.into_iter().flat_map(counted).collect()
    }

    /// The same key without a password, as `ssh-key` reads it. An Ed25519 key is a number whose last zeros some programs
    /// left out. `PuTTY` takes it without them, and here they come back.
    fn plain(&self, private: &[u8]) -> String {
        let mut private = private.to_vec();
        if self.kind == "ssh-ed25519"
            && let Some((length, rest)) = private.split_first_chunk::<4>()
            && let Some(number) = rest.get(..u32::from_be_bytes(*length) as usize)
            && number.len() < 32
        {
            let mut whole = number.to_vec();
            whole.resize(32, 0);
            private = counted(&whole);
        }
        let open = Self {
            is_v2: false,
            is_encrypted: false,
            kind: self.kind,
            comment: self.comment,
            public: self.public.clone(),
            private: Vec::new(),
            argon2: None,
            proof: Vec::new(),
        };
        let proof = to_hex(&proof_of::<Hmac<Sha256>>(&[], &open.written(&private)));
        format!(
            "{BEGINS}3: {}\nEncryption: none\nComment: {}\nPublic-Lines: 1\n{}\nPrivate-Lines: 1\n{}\nPrivate-MAC: {proof}\n",
            self.kind,
            self.comment,
            base64(&self.public),
            base64(&private)
        )
    }
}

/// `part` with its length before it.
fn counted(part: &[u8]) -> Vec<u8> {
    let length = u32::try_from(part.len()).unwrap_or(u32::MAX);
    [&length.to_be_bytes(), part].concat()
}

/// Whether `proof` is what `key` makes of `written`.
fn proven<M: Mac + KeyInit>(key: &[u8], written: &[u8], proof: &[u8]) -> bool {
    <M as KeyInit>::new_from_slice(key).is_ok_and(|mac| mac.chain_update(written).verify_slice(proof).is_ok())
}

/// What `key` makes of `written`. Nothing for a key of a length it doesn't take, and an HMAC takes any.
fn proof_of<M: Mac + KeyInit>(key: &[u8], written: &[u8]) -> Vec<u8> {
    let made = <M as KeyInit>::new_from_slice(key).map(|mac| mac.chain_update(written).finalize());
    made.map(|proof| proof.into_bytes().to_vec()).unwrap_or_default()
}

fn to_hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let digit = |four: u8| char::from(DIGITS[usize::from(four & 15)]);
    bytes.iter().flat_map(|byte| [digit(byte >> 4), digit(*byte)]).collect()
}

fn from_hex(text: &str) -> Option<Vec<u8>> {
    let pairs = text.as_bytes().chunks(2);
    pairs
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok().filter(|pair| pair.len() == 2)?, 16).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_whose_last_zeros_were_left_out_is_read() {
        // Made for this test: 31 bytes, and the public half of them with a zero behind.
        let text = include_str!("tests/ed25519-short.ppk");
        let key = as_openssh(text, None).expect("it opens");
        let read = PrivateKey::from_openssh(key.replace("\\n", "\n")).expect("a key");
        let pair = read.key_data().ed25519().expect("Ed25519");
        let public = ssh_key::public::Ed25519PublicKey::from(&pair.private);
        assert_eq!(public, pair.public, "both halves belong together");
    }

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

    #[test]
    fn a_password_in_windows_own_encoding_opens_too() {
        let (text, password) = crate::tests::OLD_PASSWORD;
        assert!(as_openssh(text, Some(password)).is_ok());
        let other = password.replace('£', "$");
        assert!(matches!(as_openssh(text, Some(&other)), Err(Error::KeyPassword)));
        // Plain ASCII is the same in all of them.
        let plain = text.lines().next().expect("a first line");
        assert_eq!(coded(plain), [plain.as_bytes()]);
    }

    #[test]
    fn a_file_that_was_changed_or_cut_is_no_key() {
        let text = crate::tests::PUTTYS[0].0;
        let other = text.replacen("Comment: ", "Comment: x", 1);
        assert!(matches!(as_openssh(&other, None), Err(Error::KeyFile)));
        for end in 0..text.trim_end().len() {
            assert!(
                as_openssh(text.get(..end).expect("plain letters"), None).is_err(),
                "{end}"
            );
        }
    }
}
