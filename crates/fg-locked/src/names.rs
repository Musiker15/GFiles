//! Encrypted names. One is, in Base32: ten bytes by which a name is found whatever its case, then the name itself,
//! encrypted with AES-256-SIV. The same name gives the same encrypted one, in every folder.

use crate::key::Key;
use aes_siv::KeyInit;
use aes_siv::siv::Aes256Siv;
use data_encoding::BASE32_NOPAD;
use hkdf::hmac::{Hmac, Mac};
use sha2::Sha256;
use zeroize::Zeroizing;

/// How many letters of an encrypted name are the same for every case of it.
const FINDS: usize = 16;
/// How many bytes a name may have as UTF-8: what fits into the 255 letters Windows allows.
pub(crate) const LONGEST: usize = 255 * 5 / 8 - 10 - 16;

/// Encrypts names and reads them.
pub(crate) struct Names {
    finds: Hmac<Sha256>,
    seals: Zeroizing<[u8; 64]>,
}

impl Names {
    pub(crate) fn new(key: &Key) -> Option<Self> {
        Some(Self {
            finds: Hmac::new_from_slice(key.derive::<32>("find names", &[]).as_slice()).ok()?,
            seals: key.derive("seal names", &[]),
        })
    }

    /// What every encrypted form of `name` begins with, whatever its case.
    pub(crate) fn finds(&self, name: &str) -> String {
        let digest = self
            .finds
            .clone()
            .chain_update(name.to_lowercase())
            .finalize()
            .into_bytes();
        BASE32_NOPAD.encode(&digest[..FINDS * 5 / 8]).to_lowercase()
    }

    /// `name`, encrypted. None when it is too long.
    pub(crate) fn seal(&self, name: &str) -> Option<String> {
        if name.is_empty() || name.len() > LONGEST {
            return None;
        }
        let sealed = Aes256Siv::new(&(*self.seals).into())
            .encrypt([[0u8; 0]; 0], name.as_bytes())
            .ok()?;
        let mut out = self.finds(name);
        out.push_str(&BASE32_NOPAD.encode(&sealed).to_lowercase());
        Some(out)
    }

    /// The name that is encrypted in `sealed`. None when it isn't one of ours.
    pub(crate) fn open(&self, sealed: &str) -> Option<String> {
        let (finds, rest) = sealed.split_at_checked(FINDS)?;
        let rest = BASE32_NOPAD.decode(rest.to_ascii_uppercase().as_bytes()).ok()?;
        let name = Aes256Siv::new(&(*self.seals).into())
            .decrypt([[0u8; 0]; 0], &rest)
            .ok()?;
        let name = String::from_utf8(name).ok()?;
        // Nothing that could lead out of the folder, whoever wrote it.
        let is_plain = !name.contains(['\\', '/', ':', '\0']) && name != "." && name != "..";
        (is_plain && self.finds(&name).eq_ignore_ascii_case(finds)).then_some(name)
    }
}
