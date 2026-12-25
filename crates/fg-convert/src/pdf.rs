//! A PDF of pictures, one a page: just enough of the format for that.

use glint_model::num::nearest_f32;
use std::fmt::Write as _;
use std::io::{self, Write};

/// The longer side of a page, in points: A4's.
const LONGER: f32 = 842.;

/// A picture for a page.
pub(crate) struct Page {
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// In three colors.
    pub(crate) jpeg: Vec<u8>,
}

/// A PDF that is being written.
pub(crate) struct Pdf<W> {
    out: W,
    /// How much is written.
    at: usize,
    /// Where each object begins. The first two are written last: they name the pages.
    objects: Vec<usize>,
    pages: Vec<usize>,
}

impl<W: Write> Pdf<W> {
    /// Begins one in `out`.
    ///
    /// # Errors
    ///
    /// When it can't be written.
    pub(crate) fn new(out: W) -> io::Result<Self> {
        let mut pdf = Self {
            out,
            at: 0,
            objects: vec![0, 0],
            pages: Vec::new(),
        };
        pdf.put(b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n")?;
        Ok(pdf)
    }

    /// Writes `bytes`, and counts them.
    ///
    /// # Errors
    ///
    /// When it can't be written.
    fn put(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.at += bytes.len();
        self.out.write_all(bytes)
    }

    /// Writes an object, with `stream` in it. Its number.
    ///
    /// # Errors
    ///
    /// When it can't be written.
    fn object(&mut self, words: &str, stream: Option<&[u8]>) -> io::Result<usize> {
        self.objects.push(self.at);
        let number = self.objects.len();
        self.write_object(number, words, stream)?;
        Ok(number)
    }

    /// Writes the object `number`: what it says, and what it holds.
    ///
    /// # Errors
    ///
    /// When it can't be written.
    fn write_object(&mut self, number: usize, words: &str, stream: Option<&[u8]>) -> io::Result<()> {
        self.put(format!("{number} 0 obj\n<<{words}").as_bytes())?;
        if let Some(stream) = stream {
            self.put(format!("/Length {}>>\nstream\n", stream.len()).as_bytes())?;
            self.put(stream)?;
            return self.put(b"\nendstream\nendobj\n");
        }
        self.put(b">>\nendobj\n")
    }

    /// Adds a page the shape of the picture, which fills it.
    ///
    /// # Errors
    ///
    /// When it can't be written.
    pub(crate) fn page(&mut self, page: &Page) -> io::Result<()> {
        let (width, height) = (nearest_f32(page.width), nearest_f32(page.height));
        let scale = LONGER / width.max(height).max(1.);
        let (wide, high) = (width * scale, height * scale);
        let picture = self.object(
            &format!(
                "/Type/XObject/Subtype/Image/Width {}/Height {}/ColorSpace/DeviceRGB/BitsPerComponent 8/Filter/DCTDecode",
                page.width, page.height
            ),
            Some(&page.jpeg),
        )?;
        let drawn = self.object("", Some(format!("q {wide:.2} 0 0 {high:.2} 0 0 cm /P Do Q").as_bytes()))?;
        let number = self.object(
            &format!(
                "/Type/Page/Parent 2 0 R/MediaBox[0 0 {wide:.2} {high:.2}]/Contents {drawn} 0 R/Resources<</XObject<</P \
                 {picture} 0 R>>>>"
            ),
            None,
        )?;
        self.pages.push(number);
        Ok(())
    }

    /// Writes what names the pages. Without it the file is none.
    ///
    /// # Errors
    ///
    /// When it can't be written.
    pub(crate) fn end(mut self) -> io::Result<()> {
        self.objects[0] = self.at;
        self.write_object(1, "/Type/Catalog/Pages 2 0 R", None)?;
        self.objects[1] = self.at;
        let mut kids = String::new();
        for page in &self.pages {
            let _ = write!(kids, "{page} 0 R ");
        }
        let count = self.pages.len();
        self.write_object(2, &format!("/Type/Pages/Count {count}/Kids[{kids}]"), None)?;
        let table = self.at;
        let size = self.objects.len() + 1;
        let mut end = format!("xref\n0 {size}\n0000000000 65535 f \n");
        for object in &self.objects {
            let _ = write!(end, "{object:010} 00000 n \n");
        }
        let _ = write!(end, "trailer\n<</Size {size}/Root 1 0 R>>\nstartxref\n{table}\n%%EOF\n");
        self.put(end.as_bytes())?;
        self.out.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_at_the_end_says_where_each_object_is() {
        let mut out = Vec::new();
        let mut pdf = Pdf::new(&mut out).expect("it begins");
        for (width, height) in [(300, 200), (100, 400)] {
            let jpeg = vec![0xff, 0xd8, 0xff, 0xd9];
            pdf.page(&Page { width, height, jpeg }).expect("a page");
        }
        pdf.end().expect("it ends");
        let text = String::from_utf8_lossy(&out).into_owned();
        let find = |needle: &str| {
            let needle = needle.as_bytes();
            out.windows(needle.len()).position(|part| part == needle)
        };
        let table = find("xref\n0 9\n").expect("a table of 8 objects");
        assert!(text.ends_with(&format!("startxref\n{table}\n%%EOF\n")));
        for number in 1..=8 {
            let at = find(&format!("{number} 0 obj")).expect("the object");
            assert!(text.contains(&format!("{at:010} 00000 n ")), "object {number}");
        }
        assert!(text.contains("/Count 2/Kids[5 0 R 8 0 R ]"), "{text}");
        assert!(text.contains("/MediaBox[0 0 842.00 561.33]"), "{text}");
        assert!(text.contains("/MediaBox[0 0 210.50 842.00]"), "{text}");
    }
}
