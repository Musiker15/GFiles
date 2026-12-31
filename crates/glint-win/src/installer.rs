//! What Windows' installer knows of the packages (`.msi`) that are installed.

use crate::text::wide;
use std::ffi::OsStr;
use std::sync::LazyLock;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::core::{PCWSTR, s, w};

/// `INSTALLSTATE_DEFAULT`: the product is installed for this account.
const INSTALLED: i32 = 5;

type Query = unsafe extern "system" fn(PCWSTR) -> i32;

/// The function, looked up when it is first wanted: linked to, its library would be loaded at every start.
static QUERY: LazyLock<Option<Query>> = LazyLock::new(|| {
    // SAFETY: a system library that stays loaded for the life of the process, and the function has the documented signature
    // `INSTALLSTATE MsiQueryProductStateW(LPCWSTR)`.
    unsafe {
        let library = LoadLibraryExW(w!("msi.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let found = GetProcAddress(library, s!("MsiQueryProductStateW"))?;
        Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, Query>(
            found,
        ))
    }
});

/// Whether the product with this code (`{12345678-…}`) is installed for this account. Blocks on the registry.
#[must_use]
pub fn is_installed(product: &str) -> bool {
    let product = wide(OsStr::new(product));
    let product = PCWSTR(product.as_ptr());
    // SAFETY: the text ends in a zero and outlives the call.
    QUERY.is_some_and(|query| unsafe { query(product) } == INSTALLED)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_product_nobody_has_isnt_installed() {
        assert!(QUERY.is_some(), "Windows has the function");
        assert!(!is_installed("{7B1F0F6E-2C1B-4E39-9A53-0C7D1D0E5A11}"));
        assert!(!is_installed("no code"));
        assert!(!is_installed(""));
    }

    /// Of what is installed on this PC, if anything is.
    #[test]
    fn a_product_that_is_installed_is_known() {
        const PRODUCTS: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
        let Ok(all) = windows_registry::LOCAL_MACHINE.open(PRODUCTS) else {
            return;
        };
        let is_package = |name: &String| {
            let installer = all.open(name).and_then(|key| key.get_u32("WindowsInstaller"));
            name.starts_with('{') && installer.is_ok_and(|by| by == 1)
        };
        let known: Vec<String> = all.keys().into_iter().flatten().filter(is_package).collect();
        assert!(
            known.is_empty() || known.iter().any(|product| is_installed(product)),
            "{known:?}"
        );
    }
}
