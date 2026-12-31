//! STL: triangles alone, fifty bytes each or as text.

use crate::soup::Soup;
use crate::trouble::Trouble;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};

/// What is before the triangles: something to say, and how many there are.
const HEAD: usize = 84;
const EACH: usize = 50;

/// Reads the `file`.
///
/// # Errors
///
/// When it isn't one, or is cut off.
pub(crate) fn read(mut file: File, soup: &mut Soup) -> Result<(), Trouble> {
    let length = file.metadata()?.len();
    if length == 0 {
        return Err(Trouble::Empty);
    }
    let mut head = Vec::with_capacity(HEAD);
    (&mut file).take(HEAD as u64).read_to_end(&mut head)?;
    // A subtitle for television, which has the same ending.
    if head.get(3..6).is_some_and(|kind| kind == b"STL") {
        return Err(Trouble::NotOne);
    }
    let count = head
        .get(HEAD - 4..)
        .and_then(|count| Some(u32::from_le_bytes(count.try_into().ok()?)));
    let says_solid = head.trim_ascii_start().starts_with(b"solid");
    match count.map(|count| (count, HEAD as u64 + u64::from(count) * EACH as u64)) {
        // Some programs write "solid" in front of these too, so what counts is the length.
        Some((count, whole)) if whole == length || (!says_solid && count > 0 && whole < length) => {
            binary(BufReader::with_capacity(EACH * 4096, file), count, soup)
        }
        _ if says_solid => {
            file.seek(SeekFrom::Start(0))?;
            text(BufReader::with_capacity(1 << 18, file), soup)
        }
        _ => Err(Trouble::Damaged),
    }
}

/// # Errors
///
/// When it is cut off.
fn binary(mut from: impl Read, count: u32, soup: &mut Soup) -> Result<(), Trouble> {
    let mut one = [0; EACH];
    for _ in 0..count {
        from.read_exact(&mut one)?;
        // The first three numbers say which way it looks, which the corners say too.
        let mut numbers = one[12..48].chunks_exact(4).map(|bytes| {
            let bytes = bytes.try_into().unwrap_or_default();
            f64::from(f32::from_le_bytes(bytes))
        });
        let mut corner = || [(); 3].map(|()| numbers.next().unwrap_or(f64::NAN));
        soup.add([corner(), corner(), corner()], None);
    }
    Ok(())
}

/// # Errors
///
/// When it can't be read, or ends in the middle.
fn text(mut from: impl BufRead, soup: &mut Soup) -> Result<(), Trouble> {
    let mut line = Vec::new();
    let mut corners: Vec<[f64; 3]> = Vec::with_capacity(3);
    let mut is_whole = false;
    while from.read_until(b'\n', &mut line)? > 0 {
        let words = String::from_utf8_lossy(&line).to_ascii_lowercase();
        let mut words = words.split_ascii_whitespace();
        match words.next() {
            Some("outer") => corners.clear(),
            Some("vertex") => {
                let mut number = || words.next().and_then(|word| word.parse().ok());
                let (Some(x), Some(y), Some(z)) = (number(), number(), number()) else {
                    return Err(Trouble::Damaged);
                };
                corners.push([x, y, z]);
            }
            Some("endloop") => {
                for pair in corners.windows(2).skip(1) {
                    soup.add([corners[0], pair[0], pair[1]], None);
                }
            }
            Some("endsolid") => is_whole = true,
            _ => {}
        }
        line.clear();
    }
    // What ends in the middle isn't all there.
    if is_whole { Ok(()) } else { Err(Trouble::Damaged) }
}
