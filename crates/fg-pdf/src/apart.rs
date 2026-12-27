//! A PDF whose trailer says itself how the file is locked, made into one that has it as an object. Both are right, and
//! some programs write the first. lopdf 0.48 knows only the second: it calls the first damaged, or the password wrong.

use lopdf::{Dictionary, Document, Object, ObjectId};

/// What the trailer calls it.
const KEY: &[u8] = b"/Encrypt";
/// What is before the place of the last table of objects.
const START: &[u8] = b"startxref";

/// `bytes` with an update after them that has it as an object. None when there is nothing to do, or it can't be done.
pub(crate) fn lock_apart(bytes: &[u8]) -> Option<Vec<u8>> {
    if !says_it_itself(bytes) {
        return None;
    }
    // Nothing in it can be read yet, but its trailer can.
    let mut trailer = Document::load_mem(bytes).ok()?.trailer;
    let lock = trailer.remove(b"Encrypt")?;
    lock.as_dict().ok()?;
    let place = last_table(bytes)?;
    let count = trailer.get(b"Size").and_then(Object::as_i64).ok()?;
    let own: ObjectId = (u32::try_from(count).ok()?, 0);
    let mut update = Dictionary::new();
    update.set("Size", count.checked_add(1)?);
    for key in [&b"Root"[..], b"Info", b"ID"] {
        if let Ok(value) = trailer.get(key) {
            update.set(key, value.clone());
        }
    }
    update.set("Encrypt", own);
    update.set("Prev", place);
    let mut all = bytes.to_vec();
    all.push(b'\n');
    let at = all.len();
    all.extend(format!("{} 0 obj\n", own.0).bytes());
    write(&lock, &mut all)?;
    all.extend(b"\nendobj\n");
    let table = all.len();
    all.extend(format!("xref\n{} 1\n{at:010} 00000 n \ntrailer\n", own.0).bytes());
    write(&Object::Dictionary(update), &mut all)?;
    all.extend(format!("\nstartxref\n{table}\n%%EOF\n").bytes());
    Some(all)
}

/// Whether a dictionary follows the word, and not where one is.
fn says_it_itself(bytes: &[u8]) -> bool {
    let words = bytes.windows(KEY.len()).enumerate().filter(|(_, word)| *word == KEY);
    let after = words.filter_map(|(at, _)| bytes.get(at + KEY.len()..));
    after
        .into_iter()
        .any(|after| after.trim_ascii_start().starts_with(b"<<"))
}

/// Where the last table of objects is.
fn last_table(bytes: &[u8]) -> Option<i64> {
    let at = bytes.windows(START.len()).rposition(|word| word == START)?;
    let after = bytes.get(at + START.len()..)?.trim_ascii_start();
    let digits = after.iter().take_while(|byte| byte.is_ascii_digit()).count();
    std::str::from_utf8(after.get(..digits)?).ok()?.parse().ok()
}

/// Writes `object` as a PDF has it. None for a stream, which can't be within another object.
pub(crate) fn write(object: &Object, to: &mut Vec<u8>) -> Option<()> {
    match object {
        Object::Null => to.extend(b"null"),
        Object::Boolean(is) => to.extend(is.to_string().bytes()),
        Object::Integer(number) => to.extend(number.to_string().bytes()),
        Object::Real(number) => to.extend(number.to_string().bytes()),
        Object::Name(name) => write_name(name, to),
        Object::String(text, _) => write_text(text, to),
        Object::Reference((number, generation)) => to.extend(format!("{number} {generation} R").bytes()),
        Object::Array(items) => {
            to.push(b'[');
            for item in items {
                write(item, to)?;
                to.push(b' ');
            }
            to.push(b']');
        }
        Object::Dictionary(entries) => {
            to.extend(b"<<");
            for (key, value) in entries {
                write_name(key, to);
                to.push(b' ');
                write(value, to)?;
            }
            to.extend(b">>");
        }
        Object::Stream(_) => return None,
    }
    Some(())
}

fn write_name(name: &[u8], to: &mut Vec<u8>) {
    to.push(b'/');
    for &byte in name {
        if byte.is_ascii_alphanumeric() {
            to.push(byte);
        } else {
            to.extend(format!("#{byte:02X}").bytes());
        }
    }
}

/// In digits, where nothing has a meaning of its own.
fn write_text(text: &[u8], to: &mut Vec<u8>) {
    to.push(b'<');
    to.extend(text.iter().flat_map(|byte| format!("{byte:02X}").into_bytes()));
    to.push(b'>');
}
