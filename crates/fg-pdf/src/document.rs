//! A PDF opened, and written as a new one: with its password, if it has one.

use crate::apart::lock_apart;
use crate::objects::{self, dictionary, tidy};
use crate::trouble::What;
use lopdf::encryption::crypt_filters::{Aes256CryptFilter, CryptFilter};
use lopdf::{
    DecompressError, Document, EncryptionState, EncryptionVersion, Error, LoadOptions, Object, ObjectId, Permissions,
    SaveOptions, dictionary,
};
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

/// Where in a file its kind has to be said.
const HEAD: usize = 1024;

/// A PDF that was read.
pub(crate) struct Opened {
    pub(crate) doc: Document,
    /// How it was locked.
    pub(crate) lock: Option<Lock>,
}

/// What a PDF is locked with.
#[derive(Clone)]
pub(crate) struct Lock {
    /// Opens it. Empty for one that opens without.
    user: String,
    /// Allows everything in it.
    owner: String,
    /// What someone may do who knows the first alone.
    permissions: Permissions,
}

impl Lock {
    /// One password for everything.
    pub(crate) fn whole(password: &str) -> Self {
        Self {
            user: password.into(),
            owner: password.into(),
            permissions: Permissions::all(),
        }
    }
}

/// Reads a PDF.
///
/// # Errors
///
/// When it isn't one, can't be read, needs a password that is missing or wrong, or when its author doesn't allow it to
/// be changed without another password than the one given.
pub(crate) fn open(bytes: &[u8], password: Option<&str>) -> Result<Opened, What> {
    let doc = open_to_see(bytes, password)?;
    let lock = match &doc.encryption_state {
        Some(state) => lock_of(&doc, state, password)?,
        None => None,
    };
    Ok(Opened { doc, lock })
}

/// Reads a PDF that nothing new is made of, so whatever else its author allows doesn't matter.
///
/// # Errors
///
/// As [`open`]'s, but for the last.
pub(crate) fn open_to_see(bytes: &[u8], password: Option<&str>) -> Result<Document, What> {
    let head = bytes.get(..HEAD).unwrap_or(bytes);
    if !head.windows(5).any(|part| part == b"%PDF-") {
        return Err(What::NotPdf);
    }
    let apart = lock_apart(bytes);
    let bytes = apart.as_deref().unwrap_or(bytes);
    let options = LoadOptions {
        password: password.map(String::from),
        ..LoadOptions::default()
    };
    let doc = Document::load_mem_with_options(bytes, options).map_err(|error| match error {
        Error::InvalidPassword => What::Password { wrong: true },
        Error::Decryption(_) | Error::UnsupportedSecurityHandler(_) => What::Unsupported,
        Error::Decompress(DecompressError::MemoryLimitExceeded { .. }) => What::TooBig,
        _ => What::Damaged,
    })?;
    if doc.is_encrypted() {
        return Err(What::Password { wrong: false });
    }
    if doc.page_iter().next().is_none() {
        return Err(What::Damaged);
    }
    Ok(doc)
}

/// How the document, read with `password`, was locked, for what is made of it to be locked the same way.
///
/// # Errors
///
/// When its author doesn't allow everything to whom has this password.
fn lock_of(doc: &Document, state: &EncryptionState, password: Option<&str>) -> Result<Option<Lock>, What> {
    // Reading took out what the passwords are checked with.
    let mut probe = Document::new();
    let encrypted = state.encode().map_err(|_| What::Unsupported)?;
    let id = probe.add_object(encrypted);
    probe.trailer.set("Encrypt", id);
    if let Ok(first) = doc.trailer.get(b"ID") {
        // It may be an object of its own.
        let first = doc.dereference(first).map_err(|_| What::Damaged)?.1;
        probe.trailer.set("ID", first.clone());
    }
    let is_owner = password.is_some_and(|password| probe.authenticate_owner_password(password).is_ok());
    let is_open = probe.authenticate_user_password("").is_ok();
    let basic = Permissions::PRINTABLE | Permissions::MODIFIABLE | Permissions::COPYABLE | Permissions::ANNOTABLE;
    let newer = Permissions::FILLABLE | Permissions::ASSEMBLABLE | Permissions::PRINTABLE_IN_HIGH_QUALITY;
    let everything = if state.revision() < 3 { basic } else { basic | newer };
    let permissions = state.permissions();
    let is_free = permissions.contains(everything);
    if !is_owner && !is_free {
        return Err(What::Restricted);
    }
    let password = password.unwrap_or_default();
    // Locked with nothing at all.
    let is_locked = !is_open || !is_free;
    Ok(is_locked.then(|| Lock {
        user: if is_open { String::new() } else { password.into() },
        owner: password.into(),
        permissions: if is_free { Permissions::all() } else { permissions },
    }))
}

/// Writes `doc`, locked with `lock`.
///
/// # Errors
///
/// When it can't be locked with that password.
pub(crate) fn write(mut doc: Document, lock: Option<&Lock>) -> Result<Vec<u8>, What> {
    tidy(&mut doc);
    for object in doc.objects.values_mut() {
        if let Object::Stream(stream) = object
            // Programs that look for it don't unpack it.
            && !stream.dict.has_type(b"Metadata")
        {
            // One that stays as it is stays readable.
            let _ = stream.compress();
        }
    }
    let mut options = SaveOptions {
        use_object_streams: true,
        use_xref_streams: true,
        ..SaveOptions::default()
    };
    if let Some(lock) = lock {
        encrypt(&mut doc, lock)?;
        options.use_object_streams = false;
    }
    let mut bytes = Vec::new();
    doc.save_with_options(&mut bytes, options).map_err(|_| What::Damaged)?;
    Ok(bytes)
}

/// Locks it with AES-256.
///
/// # Errors
///
/// When the password has characters no PDF can have in one.
fn encrypt(doc: &mut Document, lock: &Lock) -> Result<(), What> {
    let mut key = [0; 32];
    getrandom::fill(&mut key).map_err(|_| What::Unsupported)?;
    let filter: Arc<dyn CryptFilter> = Arc::new(Aes256CryptFilter);
    let state = EncryptionState::try_from(EncryptionVersion::V5 {
        encrypt_metadata: true,
        crypt_filters: BTreeMap::from([(b"StdCF".to_vec(), filter)]),
        file_encryption_key: &key,
        stream_filter: b"StdCF".to_vec(),
        string_filter: b"StdCF".to_vec(),
        owner_password: &lock.owner,
        user_password: &lock.user,
        permissions: lock.permissions,
    })
    .map_err(|_| What::BadPassword)?;
    if doc.version.as_str() < "2.0" {
        // The way to say it that programs from before PDF 2.0 know.
        doc.version = "1.7".into();
        let extension = dictionary! { "BaseVersion" => "1.7", "ExtensionLevel" => 8 };
        if let Ok(catalog) = doc.catalog_mut() {
            catalog.set("Extensions", dictionary! { "ADBE" => extension });
            catalog.remove(b"Version");
        }
    }
    doc.encrypt(&state).map_err(|_| What::BadPassword)
}

/// The signatures with something signed.
fn signatures(doc: &Document) -> HashSet<ObjectId> {
    let is_signature = |object: &Object| object.as_dict().is_ok_and(|one| one.has(b"ByteRange"));
    doc.objects
        .iter()
        .filter(|(_, object)| is_signature(object))
        .map(|(&id, _)| id)
        .collect()
}

/// Whether someone signed it digitally.
pub(crate) fn is_signed(doc: &Document) -> bool {
    let signatures = signatures(doc);
    doc.objects.values().any(|object| {
        dictionary(doc, object)
            .and_then(|field| field.get(b"V").ok())
            .is_some_and(|value| is_one(value, &signatures))
    })
}

fn is_one(value: &Object, signatures: &HashSet<ObjectId>) -> bool {
    match value {
        Object::Reference(id) => signatures.contains(id),
        Object::Dictionary(direct) => direct.has(b"ByteRange"),
        _ => false,
    }
}

/// Takes the signatures out, which hold for the file as it was signed alone. What they show on a page stays.
pub(crate) fn unsign(doc: &mut Document) {
    let signatures = signatures(doc);
    objects::every_dictionary(doc, |one| {
        if one.get(b"V").is_ok_and(|value| is_one(value, &signatures)) {
            one.remove(b"V");
        }
        // The form's own word that there are some.
        one.remove(b"SigFlags");
    });
    if let Ok(catalog) = doc.catalog_mut() {
        catalog.remove(b"Perms");
        catalog.remove(b"DSS");
    }
}
