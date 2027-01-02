//! The file of an icon that GFiles draws for a folder.

use crate::shell::png_of;
use crate::thumbs::Pixels;

/// The file of an icon with these `pictures` in it, each a square of 256 pixels at the most. They are PNGs, which Windows
/// reads at every size since Vista. `None` when one of them can't be in it.
#[must_use]
pub(super) fn icon_file(pictures: &[Pixels]) -> Option<Vec<u8>> {
    /// The bytes of the file's head, and of what it says of each picture.
    const HEAD: usize = 6;
    const EACH: usize = 16;
    if pictures.is_empty() {
        return None;
    }
    let pngs = pictures.iter().map(|picture| {
        let (pixels, _) = picture.bgra.as_chunks();
        let rgba: Vec<u8> = pixels.iter().flat_map(|&[b, g, r, a]| [r, g, b, a]).collect();
        png_of(picture.width, picture.height, &rgba, png::Compression::High)
    });
    let pngs: Vec<Vec<u8>> = pngs.collect::<Option<_>>()?;
    let mut file = Vec::new();
    // Nothing, then that these are icons and not pointers, then how many.
    for word in [0, 1, u16::try_from(pngs.len()).ok()?] {
        file.extend(word.to_le_bytes());
    }
    let mut at = HEAD + EACH * pngs.len();
    for (picture, png) in pictures.iter().zip(&pngs) {
        // A side of 256 is written as 0.
        let side = |pixels: u32| (1..=256).contains(&pixels).then(|| pixels.to_le_bytes()[0]);
        file.extend([side(picture.width)?, side(picture.height)?, 0, 0]);
        // One plane, and 32 bits to a pixel.
        file.extend([1, 0, 32, 0]);
        for number in [png.len(), at] {
            file.extend(u32::try_from(number).ok()?.to_le_bytes());
        }
        at += png.len();
    }
    file.extend(pngs.into_iter().flatten());
    Some(file)
}

#[cfg(test)]
mod tests {
    use super::super::super::file::{self, Which};
    use super::*;
    use std::io::Cursor;

    /// As GFiles reads the icons of programs, and as Windows itself does.
    #[test]
    fn an_icon_is_read_again_at_every_size() {
        let square = |side: u32, bgra: [u8; 4]| Pixels {
            width: side,
            height: side,
            bgra: bgra.repeat(usize::try_from(side * side).expect("it is small")),
        };
        let colors = [(16, [0, 0, 255, 255]), (48, [0, 255, 0, 128]), (256, [255, 0, 0, 255])];
        let bytes = icon_file(&colors.map(|(side, bgra)| square(side, bgra))).expect("an icon");
        for (side, bgra) in colors {
            let read = file::read(Cursor::new(&bytes), Which::Place(0), side).ok().flatten();
            assert_eq!(read, Some(square(side, bgra)), "{side}");
        }
        assert_eq!(icon_file(&[square(257, [0; 4])]), None, "no icon has one so large");
        assert_eq!(icon_file(&[]), None, "it would show nothing");
    }
}
