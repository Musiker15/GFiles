//! PDFs made here, and what comes of them.

mod combining;
mod locking;
mod paging;
mod shrinking;
mod talking;

use crate::document::{open, write};
use crate::objects::list;
use crate::places::{Mark, marks, target};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary};

/// A PDF whose pages say `words`, one each. The size of the paper and the font are said once for all of them.
fn paper(words: &[&str]) -> Document {
    let mut doc = Document::with_version("1.4");
    let root = doc.new_object_id();
    let kids: Vec<Object> = words
        .iter()
        .map(|words| {
            let content = Stream::new(
                Dictionary::new(),
                format!("BT /F1 24 Tf 72 700 Td ({words}) Tj ET").into_bytes(),
            );
            let content = doc.add_object(content);
            doc.add_object(dictionary! { "Type" => "Page", "Parent" => root, "Contents" => content })
                .into()
        })
        .collect();
    let font = doc.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" });
    let pages = dictionary! {
        "Type" => "Pages",
        "Count" => i64::try_from(kids.len()).unwrap(),
        "Kids" => kids,
        "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
        "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } },
    };
    doc.objects.insert(root, pages.into());
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => root });
    doc.trailer.set("Root", catalog);
    doc
}

fn bytes(doc: Document) -> Vec<u8> {
    write(doc, None).unwrap()
}

/// Reads what was written, as any program would.
fn read(bytes: &[u8]) -> Document {
    open(bytes, None).unwrap().doc
}

fn page(doc: &Document, at: usize) -> ObjectId {
    doc.page_iter().nth(at).unwrap()
}

/// What the pages say, by their drawing.
fn says(doc: &Document) -> Vec<String> {
    doc.page_iter()
        .map(|page| {
            let content = String::from_utf8(doc.get_page_content(page)).unwrap();
            let (_, words) = content.split_once('(').unwrap();
            words.split_once(')').unwrap().0.to_string()
        })
        .collect()
}

/// Whether `words` are anywhere in the file, in what is packed too.
fn has(doc: &Document, words: &str) -> bool {
    doc.objects.values().any(|object| {
        let content = object
            .as_stream()
            .ok()
            .map(|stream| stream.get_plain_content().unwrap());
        let content = content.unwrap_or_default();
        content.windows(words.len()).any(|part| part == words.as_bytes()) || format!("{object:?}").contains(words)
    })
}

/// Adds a bookmark for each of these: its words, and where it leads.
fn bookmark(doc: &mut Document, marks: Vec<(&str, Object)>) -> Vec<Mark> {
    let marks: Vec<Mark> = marks
        .into_iter()
        .map(|(words, place)| {
            let one = dictionary! { "Title" => Object::string_literal(words), "Dest" => place };
            Mark {
                id: doc.add_object(one),
                under: Vec::new(),
            }
        })
        .collect();
    crate::places::hang(doc, &marks);
    marks
}

/// The page's top, as a place.
fn top(page: ObjectId) -> Object {
    vec![page.into(), "Fit".into()].into()
}

/// The bookmarks as text: each with the number of the page it leads to, and those under it in brackets.
fn outline(doc: &Document) -> String {
    fn of(doc: &Document, marks: &[Mark]) -> String {
        let all: Vec<_> = marks
            .iter()
            .map(|mark| {
                let one = doc.get_dictionary(mark.id).unwrap();
                let title = one.get(b"Title").unwrap().as_str().unwrap();
                let to = target(doc, one).and_then(|to| doc.page_iter().position(|page| page == to));
                let to = to.map_or_else(|| "-".into(), |to| to.to_string());
                let under = of(doc, &mark.under);
                let under = if under.is_empty() { under } else { format!(" [{under}]") };
                format!("{} {to}{under}", String::from_utf8_lossy(title))
            })
            .collect();
        all.join(", ")
    }
    of(doc, &marks(doc))
}

/// Puts a box to type in on `page`, with `value` in it.
fn field(doc: &mut Document, page: ObjectId, name: &str, value: &str) -> ObjectId {
    let id = doc.add_object(dictionary! {
        "Type" => "Annot",
        "Subtype" => "Widget",
        "FT" => "Tx",
        "T" => Object::string_literal(name),
        "V" => Object::string_literal(value),
        "Rect" => vec![72.into(), 600.into(), 272.into(), 620.into()],
        "P" => page,
    });
    let mut on = list(doc, doc.get_dictionary(page).unwrap(), b"Annots").to_vec();
    on.push(id.into());
    doc.get_dictionary_mut(page).unwrap().set("Annots", on);
    let form = doc.catalog().unwrap().get(b"AcroForm").ok().cloned();
    let mut form = form.map_or_else(Dictionary::new, |form| form.as_dict().unwrap().clone());
    let mut fields = list(doc, &form, b"Fields").to_vec();
    fields.push(id.into());
    form.set("Fields", fields);
    form.set("DA", Object::string_literal("/F1 12 Tf 0 g"));
    doc.catalog_mut().unwrap().set("AcroForm", form);
    id
}

/// The names and values of the fields.
fn typed(doc: &Document) -> Vec<(String, String)> {
    let Ok(form) = doc.catalog().unwrap().get(b"AcroForm") else {
        return Vec::new();
    };
    let form = doc.dereference(form).unwrap().1.as_dict().unwrap();
    let word = |field: &Dictionary, key: &[u8]| String::from_utf8(field.get(key).unwrap().as_str().unwrap().to_vec());
    crate::objects::references(doc, form, b"Fields")
        .into_iter()
        .map(|id| {
            let field = doc.get_dictionary(id).unwrap();
            (word(field, b"T").unwrap(), word(field, b"V").unwrap())
        })
        .collect()
}
