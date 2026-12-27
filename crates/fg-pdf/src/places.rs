//! Where bookmarks and links lead.

use crate::objects::{DEEPEST, dictionary, each_dictionary, inner, list};
use lopdf::{Dictionary, Document, Object, ObjectId};
use std::collections::{HashMap, HashSet};

/// What a tree of names holds, as the file has it: in the order of the names.
pub(crate) fn names(doc: &Document, tree: &Dictionary) -> Vec<(Vec<u8>, Object)> {
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    walk(doc, tree, &mut seen, 0, &mut found);
    found
}

fn walk(
    doc: &Document,
    node: &Dictionary,
    seen: &mut HashSet<ObjectId>,
    depth: usize,
    found: &mut Vec<(Vec<u8>, Object)>,
) {
    for [name, value] in list(doc, node, b"Names").as_chunks().0 {
        if let Ok((_, Object::String(name, _))) = doc.dereference(name) {
            found.push((name.clone(), value.clone()));
        }
    }
    if depth == DEEPEST {
        return;
    }
    for kid in list(doc, node, b"Kids") {
        if kid.as_reference().is_ok_and(|id| seen.insert(id))
            && let Some(kid) = dictionary(doc, kid)
        {
            walk(doc, kid, seen, depth + 1, found);
        }
    }
}

/// The places that have names.
fn named(doc: &Document) -> HashMap<Vec<u8>, Object> {
    let Ok(catalog) = doc.catalog() else {
        return HashMap::new();
    };
    let old = inner(doc, catalog, b"Dests").into_iter().flat_map(Dictionary::iter);
    let old = old.map(|(name, place)| (name.clone(), place.clone()));
    let new = inner(doc, catalog, b"Names").and_then(|names| inner(doc, names, b"Dests"));
    old.chain(new.map(|tree| names(doc, tree)).unwrap_or_default())
        .filter_map(|(name, place)| {
            let place = doc.dereference(&place).ok()?.1;
            let place = match place {
                Object::Dictionary(with) => doc.dereference(with.get(b"D").ok()?).ok()?.1,
                place => place,
            };
            place.as_array().is_ok().then(|| (name, place.clone()))
        })
        .collect()
}

/// Has every link and bookmark say itself where it leads, and leaves out the names of places: two files can have the
/// same ones, and those of a page that is taken out would still be in the file.
pub(crate) fn settle(doc: &mut Document) {
    let named = named(doc);
    // A name can be an object of its own.
    let loose: HashMap<ObjectId, Vec<u8>> = doc
        .objects
        .iter()
        .filter_map(|(&id, object)| match object {
            Object::String(name, _) | Object::Name(name) => Some((id, name.clone())),
            _ => None,
        })
        .collect();
    let settled = |place: &Object| -> Option<Option<Object>> {
        let name = match place {
            Object::String(name, _) | Object::Name(name) => name,
            Object::Reference(id) => loose.get(id)?,
            _ => return None,
        };
        Some(named.get(name).cloned())
    };
    for object in doc.objects.values_mut() {
        each_dictionary(object, &mut |one| {
            let jumps = one
                .get(b"S")
                .is_ok_and(|kind| kind.as_name().is_ok_and(|kind| kind == b"GoTo"));
            for key in [&b"Dest"[..], b"D"] {
                if key == b"D" && !jumps {
                    continue;
                }
                match one.get(key).ok().and_then(&settled) {
                    Some(Some(place)) => one.set(key, place),
                    Some(None) => {
                        one.remove(key);
                    }
                    None => {}
                }
            }
        });
    }
    let rest = doc
        .catalog()
        .ok()
        .and_then(|catalog| inner(doc, catalog, b"Names"))
        .cloned();
    if let Ok(catalog) = doc.catalog_mut() {
        catalog.remove(b"Dests");
        if let Some(mut rest) = rest {
            rest.remove(b"Dests");
            catalog.set("Names", rest);
        }
    }
}

/// The page a bookmark or an action leads to, whether it is there or not.
pub(crate) fn target(doc: &Document, one: &Dictionary) -> Option<ObjectId> {
    let of = |key: &[u8]| list(doc, one, key).first().and_then(|page| page.as_reference().ok());
    of(b"Dest").or_else(|| of(b"D")).or_else(|| {
        let action = inner(doc, one, b"A")?;
        list(doc, action, b"D").first()?.as_reference().ok()
    })
}

/// A bookmark and those under it.
pub(crate) struct Mark {
    pub(crate) id: ObjectId,
    pub(crate) under: Vec<Mark>,
}

/// The bookmarks of the document.
pub(crate) fn marks(doc: &Document) -> Vec<Mark> {
    let root = doc.catalog().ok().and_then(|catalog| inner(doc, catalog, b"Outlines"));
    root.map(|root| marks_under(doc, root, &mut HashSet::new(), 0))
        .unwrap_or_default()
}

fn marks_under(doc: &Document, of: &Dictionary, seen: &mut HashSet<ObjectId>, depth: usize) -> Vec<Mark> {
    let mut all = Vec::new();
    let mut next = of.get(b"First").and_then(Object::as_reference).ok();
    while let Some(id) = next
        && depth < DEEPEST
        && seen.insert(id)
        && let Ok(one) = doc.get_dictionary(id)
    {
        all.push(Mark {
            id,
            under: marks_under(doc, one, seen, depth + 1),
        });
        next = one.get(b"Next").and_then(Object::as_reference).ok();
    }
    all
}

/// Leaves out the bookmarks that lead to a page that isn't there any more, but not those with others under them that
/// stay.
pub(crate) fn sweep(doc: &mut Document) {
    let marks = marks(doc);
    let kept = kept_of(doc, marks);
    hang(doc, &kept);
}

fn kept_of(doc: &mut Document, marks: Vec<Mark>) -> Vec<Mark> {
    let mut kept = Vec::new();
    for mark in marks {
        let under = kept_of(doc, mark.under);
        let leads = doc.get_dictionary(mark.id).ok().and_then(|one| target(doc, one));
        let is_lost = leads.is_some_and(|page| !doc.has_object(page));
        if is_lost && under.is_empty() {
            doc.objects.remove(&mark.id);
            continue;
        }
        if is_lost && let Ok(one) = doc.get_dictionary_mut(mark.id) {
            one.remove(b"Dest");
            one.remove(b"A");
        }
        kept.push(Mark { id: mark.id, under });
    }
    kept
}

/// Makes `marks` the document's bookmarks.
pub(crate) fn hang(doc: &mut Document, marks: &[Mark]) {
    let root = (!marks.is_empty()).then(|| {
        let mut root = Dictionary::new();
        root.set("Type", "Outlines");
        let id = doc.add_object(root);
        link(doc, id, marks);
        id
    });
    if let Ok(catalog) = doc.catalog_mut() {
        match root {
            Some(id) => catalog.set("Outlines", id),
            None => {
                catalog.remove(b"Outlines");
            }
        }
    }
}

/// Has `marks` and `over` refer to each other, and says how many lines they are while `over` is open.
fn link(doc: &mut Document, over: ObjectId, marks: &[Mark]) -> i64 {
    let mut lines = 0;
    for (at, mark) in marks.iter().enumerate() {
        let is_open = doc
            .get_dictionary(mark.id)
            .and_then(|one| one.get(b"Count"))
            .and_then(Object::as_i64)
            .is_ok_and(|count| count > 0);
        let inside = link(doc, mark.id, &mark.under);
        lines += 1 + if is_open { inside } else { 0 };
        let before = at.checked_sub(1).and_then(|at| marks.get(at));
        let Ok(one) = doc.get_dictionary_mut(mark.id) else {
            continue;
        };
        one.set("Parent", over);
        for (key, other) in [("Prev", before), ("Next", marks.get(at + 1))] {
            match other {
                Some(other) => one.set(key, other.id),
                None => {
                    one.remove(key.as_bytes());
                }
            }
        }
        if mark.under.is_empty() {
            one.remove(b"Count");
        } else {
            one.set("Count", if is_open { inside } else { -inside });
        }
    }
    if let Ok(one) = doc.get_dictionary_mut(over) {
        for (key, end) in [("First", marks.first()), ("Last", marks.last())] {
            match end {
                Some(end) => one.set(key, end.id),
                None => {
                    one.remove(key.as_bytes());
                }
            }
        }
        if one.has_type(b"Outlines") {
            one.set("Count", lines);
        }
    }
    lines
}
