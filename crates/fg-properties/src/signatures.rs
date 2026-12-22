//! Who signed a file, and whether that still holds. Each signature in it is checked on its own, offline: no revocation
//! lists are fetched. A file with none of its own may be signed through one of Windows' catalogs, which lists its hash.

use crate::com::display;
use crate::details::online_only;
use glint_num::size_u32;
use glint_win::text::{exact_path, wide};
use std::fmt::Write as _;
use std::fs::File;
use std::io;
use std::os::windows::io::AsRawHandle as _;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};
use windows::Win32::Foundation::{
    FILETIME, HANDLE, HWND, INVALID_HANDLE_VALUE, TRUST_E_NOSIGNATURE, TRUST_E_PROVIDER_UNKNOWN,
    TRUST_E_SUBJECT_FORM_UNKNOWN,
};
use windows::Win32::Security::Cryptography::Catalog::{
    CATALOG_INFO, CryptCATAdminAcquireContext2, CryptCATAdminCalcHashFromFileHandle2, CryptCATAdminEnumCatalogFromHash,
    CryptCATAdminReleaseCatalogContext, CryptCATAdminReleaseContext, CryptCATCatalogInfoFromContext,
};
use windows::Win32::Security::Cryptography::UI::CryptUIDlgViewContext;
use windows::Win32::Security::Cryptography::{
    CERT_CONTEXT, CERT_NAME_ISSUER_FLAG, CERT_NAME_SIMPLE_DISPLAY_TYPE, CERT_STORE_CERTIFICATE_CONTEXT,
    CertDuplicateCertificateContext, CertFreeCertificateContext, CertGetNameStringW,
};
use windows::Win32::Security::WinTrust::{
    WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_CATALOG_INFO, WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO,
    WINTRUST_SIGNATURE_SETTINGS, WSS_GET_SECONDARY_SIG_COUNT, WSS_VERIFY_SPECIFIC, WTD_CACHE_ONLY_URL_RETRIEVAL,
    WTD_CHOICE_CATALOG, WTD_CHOICE_FILE, WTD_REVOCATION_CHECK_NONE, WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE,
    WTD_STATEACTION_VERIFY, WTD_UI_NONE, WTHelperGetProvSignerFromChain, WTHelperProvDataFromStateData, WinVerifyTrust,
};
use windows::core::{HRESULT, PCWSTR, w};

/// Where a signature is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignedIn {
    /// In the file itself, as the one with this number.
    File(u32),
    /// In a catalog of Windows' that lists the file.
    Catalog,
}

/// A signature of a file.
#[derive(Debug)]
pub struct Signature {
    /// Who signed it.
    pub signer: String,
    /// Who says that the signer is who they say.
    pub issuer: String,
    /// The version of the signer's certificate.
    pub version: u32,
    /// When the certificate begins to be valid.
    pub valid_from: SystemTime,
    /// When it ends.
    pub valid_to: SystemTime,
    /// When it was signed, where someone else vouches for that.
    pub signed_at: Option<SystemTime>,
    /// Whether it holds, or why Windows says it doesn't.
    pub holds: Result<(), io::Error>,
    /// Where it is.
    pub place: SignedIn,
}

/// The signatures of the file at `path`, none where it isn't signed.
///
/// # Errors
///
/// When it can't be read, or its contents are only online ([`io::ErrorKind::Unsupported`]), or once `stop` is set
/// ([`io::ErrorKind::Interrupted`]).
pub fn signatures(path: &Path, stop: &AtomicBool) -> io::Result<Vec<Signature>> {
    let opened = Opened::new(path)?;
    let mut found = Vec::new();
    let mut count = 1;
    let mut at = 0;
    while at < count {
        if stop.load(Ordering::Relaxed) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let checked = opened.check_own(at);
        count = checked.secondary.saturating_add(1);
        found.extend(checked.signature(SignedIn::File(at))?);
        at += 1;
    }
    if found.is_empty() {
        if stop.load(Ordering::Relaxed) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        if let Some(checked) = opened.check_in_catalog() {
            found.extend(checked.signature(SignedIn::Catalog)?);
        }
    }
    Ok(found)
}

/// Shows the certificate of the signature at `place` of the file at `path` in Windows' window, over the window `owner`,
/// until it is closed. For a thread of its own.
///
/// # Errors
///
/// When there is no such signature any more, the file can't be read, or Windows can't show it.
pub fn show_certificate(owner: isize, path: &Path, place: SignedIn) -> io::Result<()> {
    glint_win::com::sta();
    let opened = Opened::new(path)?;
    let checked = match place {
        SignedIn::File(at) => Some(opened.check_own(at)),
        SignedIn::Catalog => opened.check_in_catalog(),
    };
    // Other apps can write to the file again while the window is there.
    drop(opened);
    let certificate = checked
        .and_then(|checked| checked.certificate)
        .ok_or(io::ErrorKind::NotFound)?;
    // SAFETY: the certificate is held until the call returns, and any handle may be the owner's.
    unsafe {
        CryptUIDlgViewContext(
            CERT_STORE_CERTIFICATE_CONTEXT,
            certificate.0.cast(),
            Some(HWND(owner as *mut _)),
            PCWSTR::null(),
            0,
            std::ptr::null(),
        )
    }
    .ok()?;
    Ok(())
}

/// A file that is checked.
struct Opened {
    file: File,
    /// Its path, with a zero at its end.
    path: Vec<u16>,
}

impl Opened {
    /// # Errors
    ///
    /// When it can't be read, or its contents are only online.
    fn new(path: &Path) -> io::Result<Self> {
        let path = exact_path(path);
        if online_only(&path)? {
            return Err(io::ErrorKind::Unsupported.into());
        }
        Ok(Self {
            file: File::open(&path)?,
            path: wide(&*path),
        })
    }

    fn handle(&self) -> HANDLE {
        HANDLE(self.file.as_raw_handle())
    }

    /// Checks the signature with the number `at` in the file itself.
    fn check_own(&self, at: u32) -> Checked {
        let mut file = WINTRUST_FILE_INFO {
            cbStruct: size_u32::<WINTRUST_FILE_INFO>(),
            pcwszFilePath: PCWSTR(self.path.as_ptr()),
            // Windows opens no path itself that is longer than `MAX_PATH`.
            hFile: self.handle(),
            ..Default::default()
        };
        let mut settings = WINTRUST_SIGNATURE_SETTINGS {
            cbStruct: size_u32::<WINTRUST_SIGNATURE_SETTINGS>(),
            dwIndex: at,
            dwFlags: WSS_VERIFY_SPECIFIC | WSS_GET_SECONDARY_SIG_COUNT,
            ..Default::default()
        };
        let data = WINTRUST_DATA {
            dwUnionChoice: WTD_CHOICE_FILE,
            Anonymous: WINTRUST_DATA_0 { pFile: &raw mut file },
            pSignatureSettings: &raw mut settings,
            ..Default::default()
        };
        // SAFETY: `data` points to locals with their sizes set, and `file` to a path that ends in a zero and to a handle
        // that is open: all outlive the call.
        let mut checked = unsafe { check(data) };
        checked.secondary = settings.cSecondarySigs;
        checked
    }

    /// Checks it against the catalog of Windows' that lists its hash. None where no catalog does.
    fn check_in_catalog(&self) -> Option<Checked> {
        [w!("SHA256"), w!("SHA1")]
            .into_iter()
            .find_map(|algorithm| self.check_in(&Catalogs::new(algorithm)?))
    }

    fn check_in(&self, catalogs: &Catalogs) -> Option<Checked> {
        let mut size = 0u32;
        // SAFETY: both handles are open, and with no buffer the call only writes the hash's size to a local. It says
        // that the buffer is too small, which is no failure.
        let _ = unsafe { CryptCATAdminCalcHashFromFileHandle2(catalogs.0, self.handle(), &raw mut size, None, None) };
        let mut hash = vec![0u8; usize::try_from(size).ok().filter(|size| *size > 0)?];
        // SAFETY: as above, and the buffer has the size the call is told.
        unsafe {
            CryptCATAdminCalcHashFromFileHandle2(
                catalogs.0,
                self.handle(),
                &raw mut size,
                Some(hash.as_mut_ptr()),
                None,
            )
        }
        .ok()?;
        // SAFETY: the handle is open, and the hash goes with its length.
        let catalog = unsafe { CryptCATAdminEnumCatalogFromHash(catalogs.0, &hash, None, None) };
        if catalog == 0 {
            return None;
        }
        let mut info = CATALOG_INFO {
            cbStruct: size_u32::<CATALOG_INFO>(),
            ..Default::default()
        };
        // SAFETY: the catalog was just given and isn't zero. It is released once, after its name was written to a local
        // with its size set.
        let named = unsafe {
            let named = CryptCATCatalogInfoFromContext(catalog, &raw mut info, 0);
            let _ = CryptCATAdminReleaseCatalogContext(catalogs.0, catalog, 0);
            named
        };
        named.ok()?;
        // A catalog lists its members by their hash, in capital digits.
        let tag = wide(hash.iter().fold(String::new(), |mut digits, byte| {
            let _ = write!(digits, "{byte:02X}");
            digits
        }));
        let mut member = WINTRUST_CATALOG_INFO {
            cbStruct: size_u32::<WINTRUST_CATALOG_INFO>(),
            pcwszCatalogFilePath: PCWSTR(info.wszCatalogFile.as_ptr()),
            pcwszMemberTag: PCWSTR(tag.as_ptr()),
            pcwszMemberFilePath: PCWSTR(self.path.as_ptr()),
            hMemberFile: self.handle(),
            pbCalculatedFileHash: hash.as_mut_ptr(),
            cbCalculatedFileHash: size,
            hCatAdmin: catalogs.0,
            ..Default::default()
        };
        let data = WINTRUST_DATA {
            dwUnionChoice: WTD_CHOICE_CATALOG,
            Anonymous: WINTRUST_DATA_0 {
                pCatalog: &raw mut member,
            },
            ..Default::default()
        };
        // SAFETY: `data` points to a local with its size set, whose texts end in a zero, whose hash goes with its length
        // and whose handles are open: all outlive the call.
        Some(unsafe { check(data) })
    }
}

/// Windows' catalogs that list files by one kind of hash.
struct Catalogs(isize);

impl Catalogs {
    fn new(algorithm: PCWSTR) -> Option<Self> {
        let mut admin = 0isize;
        // SAFETY: the call writes a local, and the name is a literal that ends in a zero.
        let opened = unsafe { CryptCATAdminAcquireContext2(&raw mut admin, None, algorithm, None, None) };
        opened.is_ok().then_some(Self(admin))
    }
}

impl Drop for Catalogs {
    fn drop(&mut self) {
        // SAFETY: it was opened by `new`, and this is the one time it is let go.
        let _ = unsafe { CryptCATAdminReleaseContext(self.0, 0) };
    }
}

/// A certificate that is held.
struct Certificate(*const CERT_CONTEXT);

impl Certificate {
    /// Its name, or with `CERT_NAME_ISSUER_FLAG` that of who issued it.
    fn name(&self, flags: u32) -> String {
        // SAFETY: the certificate is held, and with no buffer the call only measures.
        let units = unsafe { CertGetNameStringW(self.0, CERT_NAME_SIMPLE_DISPLAY_TYPE, flags, None, None) };
        let mut room = vec![0u16; usize::try_from(units).unwrap_or(0)];
        // SAFETY: as above, and the buffer goes with its length.
        unsafe { CertGetNameStringW(self.0, CERT_NAME_SIMPLE_DISPLAY_TYPE, flags, None, Some(&mut room)) };
        // The length counts the zero at the end.
        room.pop();
        display(&room)
    }
}

impl Drop for Certificate {
    fn drop(&mut self) {
        // SAFETY: it was taken by `check`, and this is the one time it is let go.
        let _ = unsafe { CertFreeCertificateContext(Some(self.0)) };
    }
}

/// What Windows said of a signature.
struct Checked {
    status: HRESULT,
    certificate: Option<Certificate>,
    signed_at: Option<SystemTime>,
    /// How many signatures the file has beside its first.
    secondary: u32,
}

impl Checked {
    /// It as the signature at `place`. None where there is none.
    ///
    /// # Errors
    ///
    /// When Windows couldn't read the file.
    fn signature(self, place: SignedIn) -> io::Result<Option<Signature>> {
        const NONE: [HRESULT; 3] = [
            TRUST_E_NOSIGNATURE,
            TRUST_E_SUBJECT_FORM_UNKNOWN,
            TRUST_E_PROVIDER_UNKNOWN,
        ];
        let holds = self
            .status
            .ok()
            .map_err(|_| io::Error::from_raw_os_error(self.status.0));
        let Some(certificate) = self.certificate else {
            return match holds {
                Err(error) if !NONE.contains(&self.status) => Err(error),
                _ => Ok(None),
            };
        };
        // SAFETY: the certificate is held, and what it points to belongs to it and is never null.
        let (version, from, to) = unsafe {
            let info = &*(*certificate.0).pCertInfo;
            (info.dwVersion, info.NotBefore, info.NotAfter)
        };
        Ok(Some(Signature {
            signer: certificate.name(0),
            issuer: certificate.name(CERT_NAME_ISSUER_FLAG),
            // Counted from zero there.
            version: version.saturating_add(1),
            valid_from: time(from),
            valid_to: time(to),
            signed_at: self.signed_at,
            holds,
            place,
        }))
    }
}

/// Has Windows check `data`, what it is about already chosen.
///
/// # Safety
///
/// What `data` points to must be valid for the call.
unsafe fn check(mut data: WINTRUST_DATA) -> Checked {
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    data.cbStruct = size_u32::<WINTRUST_DATA>();
    data.dwUIChoice = WTD_UI_NONE;
    data.fdwRevocationChecks = WTD_REVOKE_NONE;
    data.dwStateAction = WTD_STATEACTION_VERIFY;
    data.dwProvFlags = WTD_CACHE_ONLY_URL_RETRIEVAL | WTD_REVOCATION_CHECK_NONE;
    let no_window = HWND(INVALID_HANDLE_VALUE.0);
    // SAFETY: both are locals, and what `data` points to is valid as the caller says.
    let status = unsafe { WinVerifyTrust(no_window, &raw mut action, (&raw mut data).cast()) };
    let mut checked = Checked {
        status: HRESULT(status),
        certificate: None,
        signed_at: None,
        secondary: 0,
    };
    // SAFETY: what Windows kept for `data` lives until the close at the end of this block. Each pointer in it is read
    // only once it isn't null and its count says that there is something. The certificate is taken for as long as it is
    // held.
    unsafe {
        let provider = WTHelperProvDataFromStateData(data.hWVTStateData);
        let signer = if provider.is_null() {
            std::ptr::null_mut()
        } else {
            WTHelperGetProvSignerFromChain(provider, 0, false, 0)
        };
        if let Some(signer) = signer.as_ref() {
            if signer.csCertChain > 0 && !signer.pasCertChain.is_null() {
                let certificate = (*signer.pasCertChain).pCert;
                if !certificate.is_null() {
                    checked.certificate = Some(Certificate(CertDuplicateCertificateContext(Some(certificate))));
                }
            }
            if signer.csCounterSigners > 0 && !signer.pasCounterSigners.is_null() {
                checked.signed_at = Some(time((*signer.pasCounterSigners).sftVerifyAsOf));
            }
        }
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(no_window, &raw mut action, (&raw mut data).cast());
    }
    checked
}

fn time(from: FILETIME) -> SystemTime {
    /// From 1601, which Windows counts from, to 1970.
    const TO_1970: Duration = Duration::from_hours(3_234_576);
    let ticks = (u64::from(from.dwHighDateTime) << 32) | u64::from(from.dwLowDateTime);
    let since = Duration::from_micros(ticks / 10);
    SystemTime::UNIX_EPOCH
        .checked_sub(TO_1970)
        .and_then(|start| start.checked_add(since))
        .unwrap_or(SystemTime::UNIX_EPOCH)
}
