//! The fields of a form.

use crate::objects::{DEEPEST, inner, references};
use crate::pages::on_pages;
use lopdf::{Dictionary, Document, Object, ObjectId, dictionary};
use std::collections::{HashMap, HashSet};

/// The document's form, as a copy.
fn form(doc: &Document) -> Option<Dictionary> {
    inner(doc, doc.catalog().ok()?, b"AcroForm").cloned()
}

/// Leaves out the fields that are on none of `pages`, with what was typed into them.
pub(crate) fn sweep(doc: &mut Document, pages: &[ObjectId]) {
    let Some(mut form) = form(doc) else {
        return;
    };
    let there = on_pages(doc, pages);
    let fields = references(doc, &form, b"Fields");
    let kept = kept_of(doc, fields, &there, 0);
    form.set("Fields", all(&kept));
    let calculated = references(doc, &form, b"CO");
    form.set(
        "CO",
        all(&calculated
            .into_iter()
            .filter(|&id| doc.has_object(id))
            .collect::<Vec<_>>()),
    );
    // The same form once more in another way, with every page and every value.
    form.remove(b"XFA");
    if let Ok(catalog) = doc.catalog_mut() {
        if kept.is_empty() {
            catalog.remove(b"AcroForm");
        } else {
            catalog.set("AcroForm", form);
        }
    }
}

fn all(ids: &[ObjectId]) -> Vec<Object> {
    ids.iter().map(|&id| id.into()).collect()
}

fn kept_of(doc: &mut Document, fields: Vec<ObjectId>, there: &HashSet<ObjectId>, depth: usize) -> Vec<ObjectId> {
    let mut kept = Vec::new();
    for id in fields {
        let Ok(field) = doc.get_dictionary(id) else {
            continue;
        };
        let under = references(doc, field, b"Kids");
        let is_box = field.has_type(b"Annot") || field.has(b"Subtype") || field.has(b"Rect");
        let stays = if under.is_empty() || depth == DEEPEST {
            !is_box || there.contains(&id)
        } else {
            let under = kept_of(doc, under, there, depth + 1);
            if let Ok(field) = doc.get_dictionary_mut(id) {
                field.set("Kids", all(&under));
            }
            !under.is_empty()
        };
        if stays {
            kept.push(id);
        } else {
            doc.objects.remove(&id);
        }
    }
    kept
}

/// The forms of several documents as one.
#[derive(Default)]
pub(crate) struct Together {
    fields: Vec<Object>,
    names: HashSet<Vec<u8>>,
    /// What the fields write with, by kind and name.
    resources: HashMap<Vec<u8>, Dictionary>,
    draws_itself: bool,
}

impl Together {
    /// Adds the form of `doc`. Fields that have the name of one that is there already get another one: with the same,
    /// typing into one would write into both.
    pub(crate) fn add(&mut self, doc: &mut Document) {
        let Some(form) = form(doc) else {
            return;
        };
        let mut taken = self.names.clone();
        for id in references(doc, &form, b"Fields") {
            let Ok(field) = doc.get_dictionary_mut(id) else {
                continue;
            };
            for key in [&b"DA"[..], b"Q"] {
                if let (false, Ok(value)) = (field.has(key), form.get(key)) {
                    field.set(key, value.clone());
                }
            }
            if let Ok(Object::String(name, _)) = field.get(b"T") {
                let name = free(name, &self.names);
                taken.insert(name.clone());
                field.set("T", Object::string_literal(name));
            }
            self.fields.push(id.into());
        }
        self.names = taken;
        self.draws_itself |= form.get(b"NeedAppearances").and_then(Object::as_bool).unwrap_or(false);
        let resources = inner(doc, &form, b"DR").cloned().unwrap_or_default();
        for (kind, _) in &resources {
            let Some(these) = inner(doc, &resources, kind) else {
                continue;
            };
            let known = self.resources.entry(kind.clone()).or_default();
            for (name, one) in these {
                if !known.has(name) {
                    known.set(name.clone(), one.clone());
                }
            }
        }
    }

    /// The one form, if there is any.
    pub(crate) fn form(self) -> Option<Dictionary> {
        if self.fields.is_empty() {
            return None;
        }
        let mut resources = Dictionary::new();
        let mut kinds: Vec<_> = self.resources.into_iter().collect();
        kinds.sort_by(|one, other| one.0.cmp(&other.0));
        for (kind, these) in kinds {
            resources.set(kind, these);
        }
        Some(dictionary! {
            "Fields" => self.fields,
            "NeedAppearances" => self.draws_itself,
            "DR" => resources,
        })
    }
}

/// `name`, or it with a number that none of `names` has.
fn free(name: &[u8], names: &HashSet<Vec<u8>>) -> Vec<u8> {
    if !names.contains(name) {
        return name.to_vec();
    }
    let is_wide = name.starts_with(&[0xFE, 0xFF]);
    // One more than there are is free at the latest.
    (2..=names.len() + 2)
        .map(|number| {
            let end = format!("_{number}").into_bytes();
            let end = end
                .into_iter()
                .flat_map(|byte| if is_wide { vec![0, byte] } else { vec![byte] });
            name.iter().copied().chain(end).collect()
        })
        .find(|name| !names.contains(name))
        .unwrap_or_default()
}
