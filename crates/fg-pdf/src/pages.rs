//! A PDF with some of its pages, in any order and turned.

use crate::document::unsign;
use crate::objects::{DEEPEST, dictionary, inner, list};
use crate::trouble::What;
use crate::{fields, places, structure};
use lopdf::{Dictionary, Document, Object, ObjectId, dictionary};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// A page of the file as the new one has it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page {
    /// Its place in the file, from 0.
    pub at: usize,
    /// How often it is turned a quarter to the right.
    pub turns: u8,
}

/// What a page takes from what it is in, unless it says it itself.
const INHERITED: [&[u8]; 4] = [b"Resources", b"MediaBox", b"CropBox", b"Rotate"];

/// Leaves `wanted` of the pages, in that order.
///
/// # Errors
///
/// When it is none, one twice, or one the file doesn't have.
pub(crate) fn keep(doc: &mut Document, wanted: &[Page]) -> Result<(), What> {
    let all = flat(doc);
    let mut chosen = Vec::with_capacity(wanted.len());
    let mut seen = HashSet::new();
    for page in wanted {
        let id = *all.get(page.at).ok_or(What::NoPages)?;
        if !seen.insert(id) {
            return Err(What::NoPages);
        }
        turn(doc, id, page.turns);
        chosen.push(id);
    }
    if chosen.is_empty() {
        return Err(What::NoPages);
    }
    unsign(doc);
    if chosen != all {
        // They count the pages from the first.
        if let Ok(catalog) = doc.catalog_mut() {
            catalog.remove(b"PageLabels");
        }
    }
    if chosen.len() < all.len() {
        for id in all.iter().filter(|id| !seen.contains(id)) {
            doc.objects.remove(id);
        }
        places::settle(doc);
        places::sweep(doc);
        fields::sweep(doc, &chosen);
        structure::sweep(doc);
        forget(doc);
    }
    hang(doc, &chosen);
    Ok(())
}

/// Takes out what leads to a page that is gone, or was read together with it.
fn forget(doc: &mut Document) {
    let opens = doc.catalog().ok().and_then(|catalog| {
        let first = |place: &[Object]| place.first().and_then(|page| page.as_reference().ok());
        match doc.dereference(catalog.get(b"OpenAction").ok()?).ok()?.1 {
            Object::Array(place) => first(place),
            Object::Dictionary(action) => first(list(doc, action, b"D")),
            _ => None,
        }
    });
    let is_lost = opens.is_some_and(|page| !doc.has_object(page));
    if let Ok(catalog) = doc.catalog_mut() {
        catalog.remove(b"Threads");
        if is_lost {
            catalog.remove(b"OpenAction");
        }
    }
}

/// The pages of the document, each an object of its own that has all it needs itself.
pub(crate) fn flat(doc: &mut Document) -> Vec<ObjectId> {
    let found: Vec<ObjectId> = doc.page_iter().collect();
    let mut seen = HashSet::new();
    let mut pages = Vec::with_capacity(found.len());
    for id in found {
        let mut page = doc.get_dictionary(id).cloned().unwrap_or_default();
        page.set("Type", "Page");
        for key in INHERITED {
            if let Some(value) = inherited(doc, &page, key) {
                page.set(key, value);
            }
        }
        // One page can be in the tree twice.
        let id = if seen.insert(id) { id } else { doc.new_object_id() };
        doc.objects.insert(id, page.into());
        pages.push(id);
    }
    pages
}

fn inherited(doc: &Document, page: &Dictionary, key: &[u8]) -> Option<Object> {
    let mut of = page;
    for _ in 0..DEEPEST {
        if let Ok(value) = of.get(key) {
            return Some(value.clone());
        }
        of = inner(doc, of, b"Parent")?;
    }
    None
}

fn turn(doc: &mut Document, page: ObjectId, turns: u8) {
    if turns.is_multiple_of(4) {
        return;
    }
    let before = doc
        .get_dictionary(page)
        .and_then(|page| page.get_deref(b"Rotate", doc))
        .and_then(Object::as_i64)
        .unwrap_or(0);
    if let Ok(page) = doc.get_dictionary_mut(page) {
        page.set("Rotate", (before + 90 * i64::from(turns)).rem_euclid(360));
    }
}

/// Makes `pages` the document's pages.
pub(crate) fn hang(doc: &mut Document, pages: &[ObjectId]) {
    let kids: Vec<Object> = pages.iter().map(|&id| id.into()).collect();
    let root = doc.add_object(dictionary! {
        "Type" => "Pages",
        "Count" => i64::try_from(kids.len()).unwrap_or(i64::MAX),
        "Kids" => kids,
    });
    for &page in pages {
        if let Ok(page) = doc.get_dictionary_mut(page) {
            page.set("Parent", root);
        }
    }
    if let Ok(catalog) = doc.catalog_mut() {
        catalog.set("Pages", root);
    }
}

/// The objects that lie on `pages`: links, notes and the boxes of a form.
pub(crate) fn on_pages(doc: &Document, pages: &[ObjectId]) -> HashSet<ObjectId> {
    pages
        .iter()
        .filter_map(|&page| dictionary(doc, doc.get_object(page).ok()?))
        .flat_map(|page| list(doc, page, b"Annots"))
        .filter_map(|one| one.as_reference().ok())
        .collect()
}
