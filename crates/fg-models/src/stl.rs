//! STL: triangles alone, fifty bytes each or as text.

use crate::soup::Soup;
use crate::trouble::Trouble;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};

/// What is before the triangles: something to say, and how many there are.
const HEAD: usize = 84;
const EACH: usize = 50;
/// So much is looked at to tell which kind it is.
const LOOKED_AT: usize = 1024;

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
    let mut head = Vec::with_capacity(LOOKED_AT);
    (&mut file).take(LOOKED_AT as u64).read_to_end(&mut head)?;
    let count = head
        .get(HEAD - 4..HEAD)
        .and_then(|count| Some(u32::from_le_bytes(count.try_into().ok()?)));
    let whole = count.map(|count| HEAD as u64 + u64::from(count) * EACH as u64);
    let is_text = is_text(&head);
    let kind = head.get(..7).unwrap_or_default();
    match count {
        // Some programs write "solid" in front of these too, so what counts is the length.
        Some(count) if whole == Some(length) => binary(file, count, soup),
        // A subtitle for television, or a list of certificates, which have the same ending.
        _ if matches!(kind, [_, _, _, b'S', b'T', b'L', b'0'..=b'9'] | [0x30, 0x80..=0x84, ..]) => Err(Trouble::NotOne),
        // Some have more after the triangles.
        Some(count) if !is_text && count > 0 && whole < Some(length) => binary(file, count, soup),
        _ if is_text => {
            file.seek(SeekFrom::Start(0))?;
            text(BufReader::with_capacity(1 << 18, file), soup)
        }
        _ => Err(Trouble::Damaged),
    }
}

/// Whether a file that begins with `head` is one of text: it says so, and then has what such a file has.
fn is_text(head: &[u8]) -> bool {
    let words = head.trim_ascii_start().to_ascii_lowercase();
    let has = |word: &[u8]| words.windows(word.len()).any(|here| here == word);
    // A long name can be before the first of them, but no zeros.
    words.starts_with(b"solid") && (has(b"facet") || has(b"endsolid") || !words.contains(&0))
}

/// # Errors
///
/// When it is cut off.
fn binary(mut file: File, count: u32, soup: &mut Soup) -> Result<(), Trouble> {
    file.seek(SeekFrom::Start(HEAD as u64))?;
    let mut from = BufReader::with_capacity(EACH * 4096, file);
    let mut one = [0; EACH];
    for _ in 0..count {
        from.read_exact(&mut one)?;
        // The first three numbers say which way it looks, which the corners say too.
        let mut numbers = one
            .as_chunks()
            .0
            .iter()
            .skip(3)
            .map(|&bytes| f64::from(f32::from_le_bytes(bytes)));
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
