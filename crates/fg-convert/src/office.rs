//! PDFs by Word, Excel and PowerPoint, driven without a window the way a script would. Macros don't run, and a document
//! with a password fails instead of asking for it.

use crate::Error;
use glint_model::paths::into_text;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::RPC_E_CALL_REJECTED;
use windows::Win32::System::Com::{
    CLSCTX_LOCAL_SERVER, CLSIDFromProgID, CoCreateInstance, DISPATCH_FLAGS, DISPATCH_METHOD, DISPATCH_PROPERTYGET,
    DISPATCH_PROPERTYPUT, DISPPARAMS, EXCEPINFO, IDispatch,
};
use windows::Win32::System::Ole::DISPID_PROPERTYPUT;
use windows::Win32::System::Variant::VARIANT;
use windows::core::{GUID, HSTRING, PCWSTR};

/// How long a document may take.
const MOST: Duration = Duration::from_secs(180);
/// A password no document has: with one given, Office fails where it would ask.
const NO_PASSWORD: &str = "\u{1}";
/// `msoAutomationSecurityForceDisable`: macros don't run and nothing asks about them.
const NO_MACROS: i32 = 3;

/// One of Office's programs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Program {
    Word,
    Excel,
    PowerPoint,
}

impl Program {
    /// The one that opens files with this ending.
    pub(crate) fn of(ext: &str) -> Option<Self> {
        match ext {
            "doc" | "docx" | "docm" | "dot" | "dotx" | "dotm" | "rtf" | "odt" => Some(Self::Word),
            "xls" | "xlsx" | "xlsm" | "xlsb" | "ods" => Some(Self::Excel),
            "ppt" | "pptx" | "pptm" | "pps" | "ppsx" | "odp" => Some(Self::PowerPoint),
            _ => None,
        }
    }

    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Word => "Word",
            Self::Excel => "Excel",
            Self::PowerPoint => "PowerPoint",
        }
    }

    /// The program's class.
    ///
    /// # Errors
    ///
    /// When the program isn't there.
    fn id(self) -> windows::core::Result<GUID> {
        let name = HSTRING::from(format!("{}.Application", self.name()));
        // SAFETY: the name is a string that lives through the call.
        unsafe { CLSIDFromProgID(&name) }
    }

    /// Whether it is installed.
    pub(crate) fn is_there(self) -> bool {
        self.id().is_ok()
    }

    /// Writes the document at `path` as a PDF to `made`.
    ///
    /// # Errors
    ///
    /// When the program says no, or doesn't answer for so long that it is left alone.
    pub(crate) fn pdf(self, path: &Path, made: &Path, stop: &AtomicBool) -> Result<(), Error> {
        let (path, made) = (path.to_path_buf(), made.to_path_buf());
        let (done, answer) = mpsc::channel();
        // On a thread of its own, which a program that hangs can keep.
        std::thread::Builder::new().name("office".into()).spawn(move || {
            glint_win::com::sta();
            let result = self.write(&path, &made).map_err(|error| error.message());
            // Nobody waits any more: what came late goes, with the folder it was for.
            if done.send(result).is_err() {
                let _ = std::fs::remove_file(&made);
                for folder in made.ancestors().skip(1).take(2) {
                    let _ = std::fs::remove_dir(folder);
                }
            }
        })?;
        let started = Instant::now();
        loop {
            match answer.recv_timeout(Duration::from_millis(100)) {
                Ok(result) => {
                    return result.map_err(|error| Error::Office {
                        program: self.name(),
                        error,
                    });
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(Error::NoAnswer(self.name())),
                Err(mpsc::RecvTimeoutError::Timeout) if stop.load(Ordering::SeqCst) => {
                    return Err(glint_core::actions::ToolError::Cancelled.into());
                }
                Err(mpsc::RecvTimeoutError::Timeout) if started.elapsed() > MOST => {
                    return Err(Error::NoAnswer(self.name()));
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
    }

    /// Has the program write the document at `path` as the PDF `made`.
    ///
    /// # Errors
    ///
    /// What the program or Windows says.
    fn write(self, path: &Path, made: &Path) -> windows::core::Result<()> {
        let id = self.id()?;
        // SAFETY: it is a class of its own, asked for the interface every one of Office's programs has.
        let app = Object(unsafe { CoCreateInstance(&raw const id, None, CLSCTX_LOCAL_SERVER) }?);
        let named = into_text(path);
        let (path, made) = (text(path), text(made));
        match self {
            Self::Word => {
                let quits = Quits::new(&app, "Documents", true);
                app.set("AutomationSecurity", NO_MACROS.into())?;
                app.set("DisplayAlerts", 0.into())?;
                // FileName, ConfirmConversions, ReadOnly, AddToRecentFiles, PasswordDocument, PasswordTemplate, Revert,
                // WritePasswordDocument, WritePasswordTemplate
                let open = [
                    path,
                    no(),
                    yes(),
                    no(),
                    NO_PASSWORD.into(),
                    NO_PASSWORD.into(),
                    no(),
                    NO_PASSWORD.into(),
                    NO_PASSWORD.into(),
                ];
                let document = app.object("Documents")?.open("Open", &open)?;
                // 17: PDF.
                let written = document.call("ExportAsFixedFormat", &[made, 17.into()]);
                let closed = document.call("Close", &[0.into()]);
                drop(quits);
                written.and(closed).map(drop)
            }
            Self::Excel => {
                let quits = Quits::new(&app, "Workbooks", true);
                app.set("AutomationSecurity", NO_MACROS.into())?;
                app.set("DisplayAlerts", no())?;
                // Filename, UpdateLinks, ReadOnly, Format, Password, WriteResPassword, IgnoreReadOnlyRecommended
                let open = [
                    path,
                    0.into(),
                    yes(),
                    5.into(),
                    NO_PASSWORD.into(),
                    NO_PASSWORD.into(),
                    yes(),
                ];
                let book = app.object("Workbooks")?.open("Open", &open)?;
                let written = book.call("ExportAsFixedFormat", &[0.into(), made]);
                let closed = book.call("Close", &[no()]);
                drop(quits);
                written.and(closed).map(drop)
            }
            Self::PowerPoint => {
                // There is only ever one PowerPoint: it may be the one the person works in.
                let shows = app.object("Presentations")?;
                let alone = shows.number("Count")? == 0 && app.number("Visible")? == 0;
                let mut quits = Quits::new(&app, "Presentations", alone);
                quits.then = ["AutomationSecurity", "DisplayAlerts"]
                    .into_iter()
                    .filter_map(|name| Some((name, app.number(name).ok()?)))
                    .collect();
                app.set("AutomationSecurity", NO_MACROS.into())?;
                app.set("DisplayAlerts", 1.into())?;
                // FileName, ReadOnly, Untitled, WithWindow. The password goes with the name, between colons.
                let named = VARIANT::from(format!("{named}::{NO_PASSWORD}::{NO_PASSWORD}").as_str());
                let show = shows.open("Open", &[named, (-1).into(), 0.into(), 0.into()])?;
                // 32: PDF.
                let written = show.call("SaveAs", &[made, 32.into()]);
                let closed = show.call("Close", &[]);
                drop(quits);
                written.and(closed).map(drop)
            }
        }
    }
}

fn text(path: &Path) -> VARIANT {
    VARIANT::from(into_text(path).as_str())
}

fn yes() -> VARIANT {
    VARIANT::from(true)
}

fn no() -> VARIANT {
    VARIANT::from(false)
}

/// Ends the program when it goes, if it was started for this and nobody has opened anything in it meanwhile. What was
/// changed in it is put back.
struct Quits<'a> {
    app: &'a Object,
    documents: &'static str,
    ours: bool,
    then: Vec<(&'static str, i32)>,
}

impl<'a> Quits<'a> {
    const fn new(app: &'a Object, documents: &'static str, ours: bool) -> Self {
        Self {
            app,
            documents,
            ours,
            then: Vec::new(),
        }
    }
}

impl Drop for Quits<'_> {
    fn drop(&mut self) {
        for (name, value) in &self.then {
            let _ = self.app.set(name, (*value).into());
        }
        let open = self.app.object(self.documents).and_then(|all| all.number("Count"));
        if self.ours && open.is_ok_and(|count| count == 0) {
            let _ = self.app.call("Quit", &[]);
        }
    }
}

/// An object of a program that is driven by names.
struct Object(IDispatch);

impl Object {
    /// Asks for `name`, in the way `kind` says.
    ///
    /// # Errors
    ///
    /// What the program says.
    fn invoke(&self, name: &str, kind: DISPATCH_FLAGS, with: &[VARIANT]) -> windows::core::Result<VARIANT> {
        let wide = HSTRING::from(name);
        let names = [PCWSTR(wide.as_ptr())];
        let mut id = 0;
        // SAFETY: one name goes in and one number comes out.
        unsafe { self.0.GetIDsOfNames(&GUID::zeroed(), names.as_ptr(), 1, 0, &raw mut id) }?;
        // They are taken from the last to the first.
        let mut with: Vec<VARIANT> = with.iter().rev().cloned().collect();
        let mut put = DISPID_PROPERTYPUT;
        let is_put = kind == DISPATCH_PROPERTYPUT;
        let given = DISPPARAMS {
            rgvarg: with.as_mut_ptr(),
            cArgs: u32::try_from(with.len()).unwrap_or(0),
            rgdispidNamedArgs: if is_put { &raw mut put } else { std::ptr::null_mut() },
            cNamedArgs: u32::from(is_put),
        };
        let started = Instant::now();
        loop {
            let mut result = VARIANT::default();
            let mut what = EXCEPINFO::default();
            // SAFETY: everything pointed to lives until the call is over, and the counts are those of the lists.
            let called = unsafe {
                self.0.Invoke(
                    id,
                    &GUID::zeroed(),
                    0,
                    kind,
                    &raw const given,
                    Some(&raw mut result),
                    Some(&raw mut what),
                    None,
                )
            };
            match called {
                Ok(()) => return Ok(result),
                // It is busy, with starting for example.
                Err(error) if error.code() == RPC_E_CALL_REJECTED && started.elapsed() < Duration::from_secs(20) => {
                    std::thread::sleep(Duration::from_millis(200));
                }
                Err(error) => {
                    let words = std::mem::ManuallyDrop::into_inner(what.bstrDescription);
                    drop(std::mem::ManuallyDrop::into_inner(what.bstrSource));
                    drop(std::mem::ManuallyDrop::into_inner(what.bstrHelpFile));
                    let words: String = char::decode_utf16(words.iter().copied())
                        .filter_map(Result::ok)
                        .collect();
                    let words = words.trim();
                    return Err(if words.is_empty() {
                        error
                    } else {
                        windows::core::Error::new(error.code(), words)
                    });
                }
            }
        }
    }

    /// Calls the method `name`.
    ///
    /// # Errors
    ///
    /// What the program says.
    fn call(&self, name: &str, with: &[VARIANT]) -> windows::core::Result<VARIANT> {
        self.invoke(name, DISPATCH_METHOD, with)
    }

    /// Calls what gives an object back.
    ///
    /// # Errors
    ///
    /// What the program says, or when it gives no object.
    fn open(&self, name: &str, with: &[VARIANT]) -> windows::core::Result<Self> {
        Ok(Self(IDispatch::try_from(&self.call(name, with)?)?))
    }

    /// The object that `name` is.
    ///
    /// # Errors
    ///
    /// What the program says, or when it gives no object.
    fn object(&self, name: &str) -> windows::core::Result<Self> {
        Ok(Self(IDispatch::try_from(&self.invoke(
            name,
            DISPATCH_PROPERTYGET,
            &[],
        )?)?))
    }

    /// The number that `name` is.
    ///
    /// # Errors
    ///
    /// What the program says, or when it gives no number.
    fn number(&self, name: &str) -> windows::core::Result<i32> {
        i32::try_from(&self.invoke(name, DISPATCH_PROPERTYGET, &[])?)
    }

    /// Sets `name` to `value`.
    ///
    /// # Errors
    ///
    /// What the program says.
    fn set(&self, name: &str, value: VARIANT) -> windows::core::Result<()> {
        self.invoke(name, DISPATCH_PROPERTYPUT, &[value]).map(drop)
    }
}
