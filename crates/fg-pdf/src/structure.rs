//! What programs that read a PDF aloud go by: what is a heading, a table or a picture, and the words for it.

use crate::objects::{DEEPEST, dictionary, every_dictionary};
use lopdf::{Dictionary, Document, Object, ObjectId};
use std::collections::HashSet;

/// Leaves out what belongs to a page that isn't there any more: it can have the text of it.
pub(crate) fn sweep(doc: &mut Document) {
    let Some(root) = root(doc) else {
        return drop(doc);
    };
    let mut seen = HashSet::from([root]);
    stays(doc, root, true, &mut seen, 0);
}

fn root(doc: &Document) -> Option<ObjectId> {
    doc.catalog().ok()?.get(b"StructTreeRoot").ok()?.as_reference().ok()
}

/// Takes all of it out.
pub(crate) fn drop(doc: &mut Document) {
    if let Ok(catalog) = doc.catalog_mut() {
        catalog.remove(b"StructTreeRoot");
        catalog.remove(b"MarkInfo");
    }
    every_dictionary(doc, |one| {
        one.remove(b"StructParents");
        one.remove(b"StructParent");
    });
}

/// Goes through what is in `id`, whose page is there or not, and says whether anything is left of it. What isn't
/// left is taken out.
fn stays(doc: &mut Document, id: ObjectId, is_there: bool, seen: &mut HashSet<ObjectId>, depth: usize) -> bool {
    let Ok(one) = doc.get_dictionary(id) else {
        return false;
    };
    let is_there = page_is_there(doc, one).unwrap_or(is_there);
    let Ok(inside) = one.get(b"K") else {
        return is_there;
    };
    let inside = match doc.dereference(inside) {
        Ok((_, Object::Array(all))) => all.clone(),
        _ => vec![inside.clone()],
    };
    let had = inside.len();
    let kept: Vec<Object> = inside
        .into_iter()
        .filter(|part| match part {
            // A piece of the page itself.
            Object::Integer(_) => is_there,
            Object::Reference(part) if is_element(doc, *part) => {
                let goes_on = depth < DEEPEST && seen.insert(*part);
                goes_on && stays(doc, *part, is_there, seen, depth + 1)
            }
            // A piece of any page, or something that lies on one.
            part => {
                let Some(part) = dictionary(doc, part) else {
                    return false;
                };
                let lies = part.get(b"Obj").and_then(Object::as_reference);
                page_is_there(doc, part).unwrap_or(is_there) && lies.map_or(true, |id| doc.has_object(id))
            }
        })
        .collect();
    let is_left = !kept.is_empty() || (had == 0 && is_there);
    if is_left {
        if let Ok(one) = doc.get_dictionary_mut(id) {
            one.set("K", kept);
        }
    } else {
        doc.objects.remove(&id);
    }
    is_left
}

/// Whether the page that `one` names is there, if it names one.
fn page_is_there(doc: &Document, one: &Dictionary) -> Option<bool> {
    Some(doc.has_object(one.get(b"Pg").ok()?.as_reference().ok()?))
}

fn is_element(doc: &Document, id: ObjectId) -> bool {
    doc.get_dictionary(id)
        .is_ok_and(|one| !one.has_type(b"MCR") && !one.has_type(b"OBJR"))
}
