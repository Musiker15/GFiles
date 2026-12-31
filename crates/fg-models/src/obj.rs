//! OBJ: text with a line for each corner and each face, and the colors in a file beside it.

use crate::soup::{Color, Soup, stood_up};
use crate::trouble::Trouble;
use crate::worker::beside;
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;

/// The file with the colors isn't read further than this.
const MOST_COLORS: u64 = 16 << 20;
/// A face has no more corners than this.
const MOST_CORNERS: usize = 100_000;

/// Reads the `file` that is at `path`.
///
/// # Errors
///
/// When it isn't one, as a compiled program's `.obj` isn't.
pub(crate) fn read(path: &Path, file: File, soup: &mut Soup) -> Result<(), Trouble> {
    let mut from = BufReader::with_capacity(1 << 18, file);
    if from.fill_buf()?.iter().take(4096).any(|&byte| byte == 0) {
        return Err(Trouble::NotOne);
    }
    let mut colors = HashMap::new();
    let mut color = None;
    let mut corners: Vec<[f64; 3]> = Vec::new();
    let mut face: Vec<[f64; 3]> = Vec::new();
    let mut line = Vec::new();
    let mut any = false;
    while from.read_until(b'\n', &mut line)? > 0 {
        // A line that goes on in the next one.
        while line.trim_ascii_end().ends_with(b"\\") && line.len() < 1 << 20 {
            line.truncate(line.trim_ascii_end().len() - 1);
            if from.read_until(b'\n', &mut line)? == 0 {
                break;
            }
        }
        let text = String::from_utf8_lossy(&line);
        let (kind, rest) = text.trim().split_once(char::is_whitespace).unwrap_or_default();
        match kind {
            "v" => {
                let mut numbers = rest
                    .split_ascii_whitespace()
                    .map(|word| word.parse().unwrap_or(f64::NAN));
                let mut number = || numbers.next().unwrap_or(f64::NAN);
                corners.push(stood_up([number(), number(), number()]));
                any = true;
            }
            "f" => {
                face.clear();
                for word in rest.split_ascii_whitespace().take(MOST_CORNERS) {
                    let at = word.split('/').next().and_then(|at| at.parse::<i64>().ok());
                    face.push(at.and_then(|at| corner(&corners, at)).ok_or(Trouble::Damaged)?);
                }
                for pair in face.windows(2).skip(1) {
                    soup.add([face[0], pair[0], pair[1]], color);
                }
            }
            "usemtl" => color = colors.get(rest.trim()).copied(),
            // Without it, it is shown without colors.
            "mtllib" => {
                if let Some(file) = beside(path, rest.trim()).and_then(|at| File::open(at).ok()) {
                    colors.extend(colors_of(BufReader::new(file.take(MOST_COLORS))));
                }
            }
            _ => {}
        }
        line.clear();
    }
    if any { Ok(()) } else { Err(Trouble::NotOne) }
}

/// The corner number `at`: the first is one, and below zero it is counted from the last.
fn corner(corners: &[[f64; 3]], at: i64) -> Option<[f64; 3]> {
    let count = i64::try_from(corners.len()).ok()?;
    let at = if at < 0 {
        count.checked_add(at)?
    } else {
        at.checked_sub(1)?
    };
    corners.get(usize::try_from(at).ok()?).copied()
}

/// The colors in a file of them, by their names.
fn colors_of(from: impl BufRead) -> HashMap<String, Color> {
    let mut colors = HashMap::new();
    let mut name = None;
    for line in from.split(b'\n').map_while(Result::ok) {
        let text = String::from_utf8_lossy(&line);
        let (kind, rest) = text.trim().split_once(char::is_whitespace).unwrap_or_default();
        match kind {
            "newmtl" => name = Some(rest.trim().to_owned()),
            "Kd" => {
                let parts: Vec<f64> = rest
                    .split_ascii_whitespace()
                    .map_while(|word| word.parse().ok())
                    .collect();
                if let (Some(name), &[red, green, blue, ..]) = (&name, parts.as_slice()) {
                    colors.insert(name.clone(), [red, green, blue].map(part));
                }
            }
            _ => {}
        }
    }
    colors
}

/// A part of a color between none and all, as the number it has in a picture.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "between 0 and 255"
)]
pub(crate) fn part(part: f64) -> u8 {
    (part.clamp(0., 1.) * 255.).round() as u8
}
