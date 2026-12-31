//! Books: their cover, who wrote them, and their chapters with the pictures in them.
//!
//! One is read from an EPUB, which is a ZIP file of web pages ([`epub`]), or from a file for Amazon's readers ([`mobi`]).
//! Of one with a copy protection only the title and the cover are shown.

mod epub;
mod huffman;
mod index;
mod mobi;

use super::html::{self, Written};
use super::markdown::{Block, Line, Look, Markdown};
use super::{Error, INSIDE};
use crate::said;
use crate::sheet::extension;
use glint_model::disguise::turns_text;
use glint_model::english;
use std::path::Path;

/// The endings of the books for Amazon's readers.
pub(super) const OF_AMAZON: [&str; 4] = ["mobi", "azw", "azw3", "prc"];
/// So many authors are named.
const MOST_AUTHORS: usize = 10;
/// How far into a chapter its heading is looked for, in blocks.
const HEADING_WITHIN: usize = 4;

/// What a book says of itself.
#[derive(Debug, Default, PartialEq, Eq)]
struct About {
    title: String,
    authors: Vec<String>,
    /// The part of its file that is its cover.
    cover: Option<String>,
    is_protected: bool,
}

/// Writes the book at `path` into `markdown`.
///
/// # Errors
///
/// When it can't be read, or isn't a book of the kind that its name says.
pub(super) fn read(path: &Path, markdown: &mut Markdown) -> Result<(), Error> {
    if is_amazons(path) {
        mobi::read(path, markdown)
    } else {
        epub::read(path, markdown)
    }
}

/// Whether the file at `path` is called as the books for Amazon's readers are.
pub(super) fn is_amazons(path: &Path) -> bool {
    OF_AMAZON.contains(&extension(path).as_str())
}

/// The picture that is `part` of the book for Amazon's readers at `path`.
///
/// # Errors
///
/// When the book can't be read, or has no such picture.
pub(super) fn picture(path: &Path, part: &str) -> Result<Vec<u8>, Error> {
    mobi::picture(path, part)
}

/// `text`, which anyone can have written, without what isn't seen in it.
fn as_it_reads(text: &str) -> String {
    let text: String = text.chars().filter(|c| !turns_text(*c) && !c.is_control()).collect();
    text.trim().to_owned()
}

impl About {
    /// Writes the cover, the title and the authors, and what there is to say of a protected book.
    fn write(&self, markdown: &mut Markdown) {
        if let Some(cover) = &self.cover {
            let mut line = Line::default();
            line.push_picture(&format!("{INSIDE}{cover}"), "", None);
            markdown.push(Block::Paragraph(line.finish()));
        }
        markdown.push(Block::Heading(1, plain(&self.title)));
        let authors: Vec<_> = self.authors.iter().map(|author| as_it_reads(author)).collect();
        let mut authors: Vec<_> = authors.into_iter().filter(|author| !author.is_empty()).collect();
        authors.dedup();
        authors.truncate(MOST_AUTHORS);
        markdown.push(Block::Paragraph(plain(&authors.join(", "))));
        if self.is_protected {
            let why = english!("This book has a copy protection. Only its title and its cover can be shown.");
            markdown.push(Block::Quote(vec![Block::Paragraph(plain(&said(why, &[])))]));
        }
    }
}

/// `text` as Markdown that says just that.
fn plain(text: &str) -> String {
    let mut line = Line::default();
    line.push(&as_it_reads(text), Look::PLAIN);
    line.finish()
}

/// Writes a chapter whose web page is `written`. `name` is what the table of contents calls it, which is its heading if it
/// has none.
fn chapter(written: Written, name: Option<&str>, markdown: &mut Markdown) {
    let name = plain(name.unwrap_or_default());
    let has_heading = |block: &Block| matches!(block, Block::Heading(..));
    if !name.is_empty() && !written.blocks.is_empty() && !written.blocks.iter().take(HEADING_WITHIN).any(has_heading) {
        // Without the line in which the book has the name as it likes.
        markdown.push(Block::Heading(2, name));
    }
    for block in written.blocks {
        if markdown.is_full() {
            return;
        }
        markdown.push(block);
    }
}

/// Whether `written` is the picture at `address` and nothing else, as the page of a book that has its cover.
fn is_only(written: &Written, address: &str) -> bool {
    let mut line = Line::default();
    line.push_picture(address, "", None);
    let picture = line.finish();
    let start = picture.split(" alt=").next().unwrap_or(&picture);
    matches!(&*written.blocks, [Block::Paragraph(text)] if text.starts_with(start) && !text.trim_end().contains("> ") && text.matches('<').count() == 1 && text.ends_with('>'))
}

/// Reads the web page `html` of a book, whose pictures are where `place` says. The book's title is above its headings.
fn page(html: &str, is_xml: bool, place: &mut dyn FnMut(&str) -> Option<String>) -> Written {
    if is_xml {
        html::read_xml(html, 1, place)
    } else {
        html::read(html, 1, place)
    }
}

#[cfg(test)]
mod tests;
