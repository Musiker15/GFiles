//! Mails: who wrote to whom and when, what about, what they wrote, and what they sent along.
//!
//! One is read from an `.eml` file, which is a mail as it is sent ([`message`]), or from Outlook's `.msg` file ([`outlook`]).
//! Pictures that a mail has with it are shown. Those on the web aren't fetched: their sender would know from that that the
//! mail was opened.

mod message;
mod outlook;

use super::html;
use super::markdown::{Block, Line, Look, Markdown};
use super::{Attachment, INSIDE};
use crate::archive::clean_name;
use crate::doctext::Error;
use crate::said;
use crate::sheet::extension;
use glint_model::disguise::turns_text;
use glint_model::english;
use glint_model::format::format_full_date;
use std::collections::HashSet;
use std::path::Path;

/// So many people are named, and how many more there are.
const MOST_NAMED: usize = 20;

/// Someone a mail is from or for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Person {
    name: String,
    address: String,
}

impl Person {
    /// Both: anyone can write under any name.
    fn shown(&self) -> String {
        let (name, address) = (as_it_reads(&self.name), as_it_reads(&self.address));
        match (name.is_empty(), address.is_empty()) {
            (false, false) if name != address => format!("{name} <{address}>"),
            (true, _) => address,
            _ => name,
        }
    }
}

/// So many people and files of a mail are read.
const MOST: usize = 2000;

/// `text`, which a sender chose, without what isn't seen in it and has it, or what comes after it, read otherwise.
fn as_it_reads(text: &str) -> String {
    let text: String = text.chars().filter(|c| !turns_text(*c)).collect();
    text.trim().to_owned()
}

/// A piece of what a mail says.
#[derive(Debug, PartialEq, Eq)]
enum Piece {
    Html(String),
    Text(String),
    /// The picture that is this one of the parts.
    Picture(usize),
}

/// Something that is in a mail beside what it says.
#[derive(Debug, Default, PartialEq, Eq)]
struct Part {
    /// What it is found by in its file.
    key: String,
    name: String,
    size: u64,
    /// What the mail calls it where it shows it.
    id: Option<String>,
    /// It is a picture of a kind that is shown.
    is_picture: bool,
    /// Its sender gave it a name.
    is_named: bool,
}

impl Part {
    /// The address of the part in the document.
    fn address(&self) -> String {
        format!("{}/{}", self.key, self.name)
    }
}

/// A mail.
#[derive(Debug, Default, PartialEq, Eq)]
struct Mail {
    subject: String,
    from: Vec<Person>,
    to: Vec<Person>,
    copies: Vec<Person>,
    /// In milliseconds since 1970.
    sent: Option<i64>,
    body: Vec<Piece>,
    /// What it says is there as formatted text alone (RTF), which isn't read.
    is_formatted: bool,
    parts: Vec<Part>,
}

/// Writes the mail at `path` into `markdown`, and gives what was sent along with it.
///
/// # Errors
///
/// When it can't be read, or isn't a mail.
pub(super) fn read(path: &Path, markdown: &mut Markdown) -> Result<Vec<Attachment>, Error> {
    let mail = if extension(path) == "msg" {
        outlook::read(path)?
    } else {
        message::read(path)?
    };
    Ok(mail.write(markdown))
}

/// The bytes of the part at `address` of the mail at `path`.
///
/// # Errors
///
/// When the mail can't be read, or has no such part.
pub(super) fn part(path: &Path, address: &str) -> Result<Vec<u8>, Error> {
    let (key, name) = address.split_once('/').unwrap_or((address, ""));
    // The mail can be another one by now.
    let bytes = if extension(path) == "msg" {
        outlook::part(path, key, name)?
    } else {
        message::part(path, key, name)?
    };
    bytes.ok_or(Error::NoPart)
}

/// What a file is called that is sent along, for one that has no name of its own.
fn name_of(name: &str, or: &str) -> String {
    /// A longer name is cut before its ending.
    const LONGEST: usize = 150;
    const LONGEST_ENDING: usize = 20;
    let mut name = as_it_reads(name).replace(['/', '\\'], "_");
    if name.encode_utf16().count() > LONGEST
        && let Some((stem, ending)) = name.rsplit_once('.')
        && ending.encode_utf16().count() <= LONGEST_ENDING
    {
        let mut room = LONGEST - LONGEST_ENDING;
        let fits = |c: &char| {
            room = room.saturating_sub(c.len_utf16());
            room > 0
        };
        let stem: String = stem.chars().take_while(fits).collect();
        name = format!("{stem}.{ending}");
    }
    clean_name(&name).unwrap_or_else(|| or.to_owned())
}

/// What a kind of picture is called (`image/…`) that is shown.
fn is_shown(kind: &str) -> bool {
    let kinds = [
        "png", "x-png", "jpeg", "jpg", "pjpeg", "gif", "webp", "bmp", "x-ms-bmp", "svg+xml",
    ];
    kinds.iter().any(|one| one.eq_ignore_ascii_case(kind))
}

/// What a mail that is sent along with another one is called as a file.
fn mail_name(subject: &str, ending: &str) -> String {
    let subject: String = subject.trim().chars().take(100).collect();
    let name = if subject.is_empty() {
        said(english!("No subject"), &[])
    } else {
        subject
    };
    name_of(&format!("{name}.{ending}"), &format!("mail.{ending}"))
}

impl Mail {
    fn write(self, markdown: &mut Markdown) -> Vec<Attachment> {
        let mut subject = Line::default();
        subject.push(&self.subject, Look::PLAIN);
        let subject = subject.finish();
        markdown.push(Block::Heading(
            1,
            if subject.is_empty() {
                said(english!("No subject"), &[])
            } else {
                subject
            },
        ));
        markdown.push(Block::Paragraph(self.head()));
        markdown.push(Block::Rule);

        let mut shown = HashSet::new();
        let mut left_out = false;
        let mut blocks = Vec::new();
        for piece in &self.body {
            match piece {
                Piece::Html(text) => {
                    let mut place = |address: &str| self.place(address, &mut shown);
                    let written = html::read(text, 1, &mut place);
                    left_out |= written.left_out;
                    blocks.extend(written.blocks);
                }
                Piece::Text(text) => blocks.extend(plain(text)),
                Piece::Picture(at) => {
                    if let Some(part) = self.parts.get(*at) {
                        // A photo that someone sent is there to be kept too.
                        if !part.is_named {
                            shown.insert(*at);
                        }
                        let mut line = Line::default();
                        line.push_picture(&format!("{INSIDE}{}", part.address()), &part.name, None);
                        blocks.push(Block::Paragraph(line.finish()));
                    }
                }
            }
        }
        let pictures =
            english!("Pictures from the internet aren't loaded: they would tell the sender that you opened this mail.");
        let formatted =
            english!("The text of this mail is only there as formatted text (RTF), which Glint doesn't read.");
        for (is_so, says) in [(left_out, pictures), (self.is_formatted, formatted)] {
            if is_so {
                let mut line = Line::default();
                let italic = Look {
                    italic: true,
                    ..Look::PLAIN
                };
                line.push(&said(says, &[]), italic);
                markdown.push(Block::Paragraph(line.finish()));
            }
        }
        for block in blocks {
            if markdown.is_full() {
                break;
            }
            markdown.push(block);
        }
        if markdown.is_full() {
            // What of them is in the part that was left out isn't known.
            shown.clear();
        }
        let parts = self.parts.into_iter().enumerate();
        let along = parts.filter(|(at, _)| !shown.contains(at));
        along
            .map(|(_, part)| Attachment {
                address: part.address(),
                name: part.name,
                size: part.size,
            })
            .collect()
    }

    /// Who wrote it to whom, and when.
    fn head(&self) -> String {
        let mut line = Line::default();
        let bold = Look {
            bold: true,
            ..Look::PLAIN
        };
        let mut row = |label: String, text: &str| {
            if !text.is_empty() {
                line.push_end();
                line.push(&label, bold);
                line.push(" ", Look::PLAIN);
                line.push(text, Look::PLAIN);
            }
        };
        row(said(english!("From:"), &[]), &named(&self.from));
        row(said(english!("To:"), &[]), &named(&self.to));
        row(said(english!("Cc:"), &[]), &named(&self.copies));
        let sent = self.sent.map(format_full_date).unwrap_or_default();
        row(said(english!("Date:"), &[]), &sent);
        line.finish()
    }

    /// The address in the document of a picture that the mail has with it, and that is `shown` from now on.
    fn place(&self, address: &str, shown: &mut HashSet<usize>) -> Option<String> {
        /// A picture written in the mail's text itself isn't shown from this size on, as there is only so much room.
        const MOST_WRITTEN: usize = 64 * 1024;
        let begins = |with: &str| {
            address
                .get(..with.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(with))
        };
        if begins("data:image/") {
            return (address.len() <= MOST_WRITTEN).then(|| address.to_owned());
        }
        let id = address.get(4..).filter(|_| begins("cid:"))?;
        let id = String::from_utf8(glint_model::paths::percent_decode(id)).unwrap_or_else(|_| id.to_owned());
        let is_it = |part: &Part| part.is_picture && part.id.as_deref() == Some(id.as_str());
        let at = self.parts.iter().position(is_it)?;
        shown.insert(at);
        Some(format!("{INSIDE}{}", self.parts[at].address()))
    }
}

fn named(people: &[Person]) -> String {
    let mut names: Vec<_> = people.iter().take(MOST_NAMED).map(Person::shown).collect();
    names.retain(|name| !name.is_empty());
    let mut names = names.join(", ");
    let more = people.len().saturating_sub(MOST_NAMED);
    if more > 0 {
        names.push(' ');
        names.push_str(&said(english!("and {n} more"), &[("n", &more.to_string())]));
    }
    names
}

/// A text without any marks as paragraphs, with links where it has addresses of the web.
fn plain(text: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut line = Line::default();
    for row in text.lines() {
        if row.trim().is_empty() || line.len() > 4000 {
            blocks.push(Block::Paragraph(std::mem::take(&mut line).finish()));
        }
        line.push_end();
        push_linked(row, &mut line);
    }
    blocks.push(Block::Paragraph(line.finish()));
    blocks
}

fn push_linked(mut rest: &str, line: &mut Line) {
    let begins = |text: &str| {
        let at = |scheme| text.find(scheme);
        [at("https://"), at("http://")].into_iter().flatten().min()
    };
    while let Some(start) = begins(rest) {
        let (before, address) = rest.split_at(start);
        let over = |c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"');
        let length = address.find(over).unwrap_or(address.len());
        // What ends a sentence isn't in the address.
        let address = address
            .split_at(length)
            .0
            .trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '\'']);
        line.push(before, Look::PLAIN);
        let opened = line.begin_link();
        line.push(address, Look::PLAIN);
        line.end_link(opened, address);
        rest = rest.split_at(start + address.len()).1;
    }
    line.push(rest, Look::PLAIN);
}

#[cfg(test)]
mod tests;
