//! A mail as it is sent (RFC 5322 and MIME).

use super::{MOST, Mail, Part, Person, Piece, is_shown, mail_name, name_of};
use crate::doctext::Error;
use mail_parser::{AddressList, MessageParser, MessagePart, PartKind};
use std::path::Path;

/// Reads the mail at `path`.
///
/// # Errors
///
/// When its file can't be read.
pub(super) fn read(path: &Path) -> Result<Mail, Error> {
    let bytes = bytes_of(path)?;
    let Some(message) = MessageParser::default().parse(&bytes[..]) else {
        return Err(Error::NoMail);
    };
    let mut mail = Mail {
        subject: message.subject().unwrap_or_default().to_owned(),
        from: people(message.from().or_else(|| message.sender())),
        to: people(message.to()),
        copies: people(message.cc()),
        // A date that is no date is none.
        sent: message
            .date()
            .filter(mail_parser::DateTime::is_valid)
            .map(|date| date.to_timestamp().saturating_mul(1000)),
        ..Mail::default()
    };
    let shown: Vec<_> = message.html_body().collect();
    let says = |part: &MessagePart<'_>| shown.iter().any(|one| one.id() == part.id()) && part.is_text();
    let root = message.root();
    for part in root.parts() {
        // The other version of what it says is left out.
        let is_said = part.is_text() && (part.in_text_body() || part.in_html_body());
        if part.is_multipart() || is_said {
            continue;
        }
        if mail.parts.len() == MOST {
            break;
        }
        mail.parts.push(described(&part));
    }
    for part in &shown {
        if says(part) {
            let text = part.text().unwrap_or_default().into_owned();
            mail.body.push(match part.kind() {
                PartKind::Html => Piece::Html(text),
                _ => Piece::Text(text),
            });
        } else if let Some(at) = mail.parts.iter().position(|one| one.key == key_of(part)) {
            // A picture that no text shows is shown where it is.
            if mail.parts[at].is_picture && mail.parts[at].id.is_none() {
                mail.body.push(Piece::Picture(at));
            }
        }
    }
    Ok(mail)
}

/// What is in the file at `path`, without the mark of UTF-8 that some programs begin a text with. It would be taken for the
/// beginning of the first line, which nobody would know then.
///
/// # Errors
///
/// When it can't be read.
fn bytes_of(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut bytes = std::fs::read(path)?;
    if bytes.starts_with(b"\xEF\xBB\xBF") {
        bytes.drain(..3);
    }
    Ok(bytes)
}

/// The bytes of the part with this `key` of the mail at `path`, if it is called `name`.
///
/// # Errors
///
/// When its file can't be read.
pub(super) fn part(path: &Path, key: &str, name: &str) -> Result<Option<Vec<u8>>, Error> {
    let bytes = bytes_of(path)?;
    let message = MessageParser::default().parse(&bytes[..]).ok_or(Error::NoMail)?;
    let found = message
        .root()
        .parts()
        .find(|part| key_of(part) == key && described(part).name == name);
    Ok(found.map(|part| match part.nested() {
        Some(mail) => mail.raw().to_vec(),
        None => part.decoded().into_owned(),
    }))
}

fn key_of(part: &MessagePart<'_>) -> String {
    part.id().to_string()
}

fn described(part: &MessagePart<'_>) -> Part {
    let kind = part.content_type();
    let kind = kind.map(|kind| {
        let (of, one) = (kind.ctype().to_ascii_lowercase(), kind.subtype().unwrap_or_default());
        (of, one.to_ascii_lowercase())
    });
    let (of, one) = kind.unwrap_or_default();
    let (name, size) = if let Some(mail) = part.nested() {
        let name = part.attachment_name().map(|name| name_of(name, "mail.eml"));
        let name = name.unwrap_or_else(|| mail_name(mail.subject().unwrap_or_default(), "eml"));
        (name, mail.raw().len())
    } else {
        let unnamed = match (of.as_str(), one.as_str()) {
            ("image", "svg+xml") => "image.svg".to_owned(),
            ("image", "jpeg") => "image.jpg".to_owned(),
            ("image" | "audio" | "video", one) => name_of(&format!("{of}.{one}"), "file"),
            ("text", "calendar") => "invite.ics".to_owned(),
            ("text", "html") => "text.html".to_owned(),
            ("text", _) => "text.txt".to_owned(),
            _ => "file".to_owned(),
        };
        let name = part.attachment_name().unwrap_or_default();
        (name_of(name, &unnamed), part.decoded_len())
    };
    Part {
        key: key_of(part),
        name,
        size: size as u64,
        id: part.content_id().map(str::to_owned),
        is_picture: of == "image" && is_shown(&one),
        is_named: part.attachment_name().is_some(),
    }
}

fn people(of: Option<AddressList<'_>>) -> Vec<Person> {
    let mailboxes = of.into_iter().flat_map(|list| list.mailboxes());
    mailboxes
        .map(|one| Person {
            name: one.name().unwrap_or_default().to_owned(),
            address: one.address().unwrap_or_default().to_owned(),
        })
        .collect()
}
