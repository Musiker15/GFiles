//! The process that reads a model: this program, started again with one word. It has the right to write nothing.

use crate::soup::{Facts, Model, Soup, Unit};
use crate::trouble::Trouble;
use crate::{gltf, obj, stl, threemf};
use glint_win::security::lower_integrity;
use serde::{Deserialize, Serialize};
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{self, BufRead, BufWriter, Write};
use std::os::windows::ffi::OsStringExt;
use std::path::{Component, Path, PathBuf};

/// The word this program is started with to be it.
pub(crate) const WORD: &str = "--model-worker";
/// The stack it reads with: things can be in things.
const STACK: usize = 32 << 20;

/// What it says before the triangles.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) enum Said {
    /// What is known of the model, how many triangles follow, and whether a color for each does.
    Model {
        facts: Facts,
        triangles: usize,
        has_colors: bool,
    },
    Trouble(Trouble),
}

/// Runs as that process, if this program was started as one: its exit code.
#[must_use]
pub fn worker() -> Option<i32> {
    (std::env::args_os().nth(1).as_deref() == Some(OsStr::new(WORD))).then(|| {
        if lower_integrity().is_err() {
            return 3;
        }
        let thread = std::thread::Builder::new().stack_size(STACK);
        let done = thread.spawn(|| serve(io::stdin().lock(), BufWriter::with_capacity(1 << 18, io::stdout())));
        match done.map(std::thread::JoinHandle::join) {
            Ok(Ok(Ok(()))) => 0,
            _ => 1,
        }
    })
}

/// Reads the model whose path comes `from` the other side, and gives it `to` it.
///
/// # Errors
///
/// When the other side is gone.
fn serve(mut from: impl BufRead, mut to: impl Write) -> io::Result<()> {
    let mut line = String::new();
    from.read_line(&mut line)?;
    // A path can be no valid text.
    let units: Vec<u16> = serde_json::from_str(&line)?;
    let model = match model(&PathBuf::from(OsString::from_wide(&units))) {
        Ok(model) => model,
        Err(trouble) => return say(&mut to, &Said::Trouble(trouble)),
    };
    let said = Said::Model {
        facts: model.facts,
        triangles: model.triangles.len(),
        has_colors: !model.colors.is_empty(),
    };
    say(&mut to, &said)?;
    for number in model.triangles.iter().flatten().flatten() {
        to.write_all(&number.to_le_bytes())?;
    }
    for color in &model.colors {
        let [red, green, blue] = color.unwrap_or_default();
        to.write_all(&[u8::from(color.is_some()), red, green, blue])?;
    }
    to.flush()
}

/// # Errors
///
/// When `to` is gone.
fn say(to: &mut impl Write, said: &Said) -> io::Result<()> {
    serde_json::to_writer(&mut *to, said)?;
    to.write_all(b"\n")?;
    to.flush()
}

/// Reads the model at `path`, here.
///
/// # Errors
///
/// When it isn't one, or can't be shown.
pub(crate) fn model(path: &Path) -> Result<Model, Trouble> {
    let ending = path.extension().unwrap_or_default().to_ascii_lowercase();
    let file = File::open(path)?;
    let mut soup = Soup::default();
    let unit = match ending.to_str() {
        Some("stl") => stl::read(file, &mut soup).map(|()| None)?,
        Some("obj") => obj::read(path, file, &mut soup).map(|()| None)?,
        Some("3mf") => threemf::read(file, &mut soup)?,
        Some("glb" | "gltf") => gltf::read(path, file, &mut soup).map(|()| Some(Unit::Meter))?,
        _ => return Err(Trouble::NotOne),
    };
    soup.finish(unit)
}

/// The file called `name` in the folder of the one at `path`, or in one below it. None for a name that leads anywhere else.
pub(crate) fn beside(path: &Path, name: &str) -> Option<PathBuf> {
    // A colon is also how a stream of a file is named, and a device can be anywhere.
    if name.is_empty() || name.contains(':') {
        return None;
    }
    let name = Path::new(name);
    let stays = |part: Component| matches!(part, Component::Normal(_) | Component::CurDir);
    name.components().all(stays).then(|| path.with_file_name("").join(name))
}

#[cfg(test)]
mod tests;
