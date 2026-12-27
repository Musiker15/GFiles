//! What every tool here does with the objects of a PDF: follow them, change them wherever they are, and leave out what
//! nothing needs any more.

use lopdf::{Dictionary, Document, Object, ObjectId};
use std::collections::{HashMap, HashSet};

/// How deep trees in a PDF are followed. Real ones have a few levels; one made to do harm could have any number.
pub(crate) const DEEPEST: usize = 64;

/// The dictionary `object` is or refers to. That of a stream too.
pub(crate) fn dictionary<'a>(doc: &'a Document, object: &'a Object) -> Option<&'a Dictionary> {
    match doc.dereference(object).ok()?.1 {
        Object::Dictionary(dictionary) => Some(dictionary),
        Object::Stream(stream) => Some(&stream.dict),
        _ => None,
    }
}

/// The dictionary under `key`.
pub(crate) fn inner<'a>(doc: &'a Document, of: &'a Dictionary, key: &[u8]) -> Option<&'a Dictionary> {
    dictionary(doc, of.get(key).ok()?)
}

/// The list under `key`, empty where there is none.
pub(crate) fn list<'a>(doc: &'a Document, of: &'a Dictionary, key: &[u8]) -> &'a [Object] {
    of.get(key)
        .ok()
        .and_then(|object| doc.dereference(object).ok())
        .and_then(|(_, object)| object.as_array().ok())
        .map_or(&[], Vec::as_slice)
}

/// The objects that the list under `key` refers to.
pub(crate) fn references(doc: &Document, of: &Dictionary, key: &[u8]) -> Vec<ObjectId> {
    list(doc, of, key)
        .iter()
        .filter_map(|object| object.as_reference().ok())
        .collect()
}

/// Calls `change` with every dictionary in `object`, itself first. What it refers to isn't followed.
pub(crate) fn each_dictionary(object: &mut Object, change: &mut impl FnMut(&mut Dictionary)) {
    let dictionary = match object {
        Object::Array(all) => return all.iter_mut().for_each(|one| each_dictionary(one, change)),
        Object::Dictionary(dictionary) => dictionary,
        Object::Stream(stream) => &mut stream.dict,
        _ => return,
    };
    change(dictionary);
    for (_, value) in dictionary.iter_mut() {
        each_dictionary(value, change);
    }
}

/// Calls `change` with every dictionary of the document.
pub(crate) fn every_dictionary(doc: &mut Document, mut change: impl FnMut(&mut Dictionary)) {
    for object in doc.objects.values_mut() {
        each_dictionary(object, &mut change);
    }
}

/// Puts what `change` says in the place of every reference in `object`, where it says something.
fn each_reference(object: &mut Object, change: &impl Fn(ObjectId) -> Option<Object>) {
    match object {
        Object::Reference(id) => {
            if let Some(other) = change(*id) {
                *object = other;
            }
        }
        Object::Array(all) => all.iter_mut().for_each(|one| each_reference(one, change)),
        Object::Dictionary(all) => all.iter_mut().for_each(|(_, one)| each_reference(one, change)),
        Object::Stream(stream) => stream.dict.iter_mut().for_each(|(_, one)| each_reference(one, change)),
        _ => {}
    }
}

/// [`each_reference`] of the whole document.
fn every_reference(doc: &mut Document, change: &impl Fn(ObjectId) -> Option<Object>) {
    doc.trailer.iter_mut().for_each(|(_, one)| each_reference(one, change));
    doc.objects.values_mut().for_each(|one| each_reference(one, change));
}

/// Refers to another object instead of each that `same` names.
pub(crate) fn redirect(doc: &mut Document, same: &HashMap<ObjectId, ObjectId>) {
    every_reference(doc, &|id| same.get(&id).map(|&other| Object::Reference(other)));
}

/// Leaves out every object that nothing refers to, and every reference to one that isn't there. What a removed page
/// showed is gone from the file with that, and no object that gets a number later is taken for one of before.
pub(crate) fn tidy(doc: &mut Document) {
    // What the file was written with says nothing about the one that will be written.
    let kept = ["Root", "Info", "ID"].map(|key| (key, doc.trailer.remove(key.as_bytes())));
    doc.trailer = Dictionary::new();
    for (key, value) in kept {
        if let Some(value) = value {
            doc.trailer.set(key, value);
        }
    }
    doc.linearization = None;
    let there: HashSet<ObjectId> = doc.objects.keys().copied().collect();
    every_reference(doc, &|id| (!there.contains(&id)).then_some(Object::Null));
    doc.prune_objects();
}

/// Numbers the objects from `first` on, and says which number is free after them.
pub(crate) fn number_from(doc: &mut Document, first: u32) -> u32 {
    let numbers: HashMap<ObjectId, ObjectId> = doc
        .objects
        .keys()
        .zip(first..)
        .map(|(&old, new)| (old, (new, 0)))
        .collect();
    redirect(doc, &numbers);
    let old = std::mem::take(&mut doc.objects);
    let next = first.saturating_add(u32::try_from(old.len()).unwrap_or(u32::MAX));
    doc.objects = old
        .into_iter()
        .filter_map(|(id, object)| Some((*numbers.get(&id)?, object)))
        .collect();
    doc.max_id = next.saturating_sub(1);
    next
}

/// Text as a PDF has it outside its pages.
pub(crate) fn text(words: &str) -> Object {
    if words.bytes().all(|byte| (b' '..=b'~').contains(&byte)) {
        return Object::string_literal(words);
    }
    let units = std::iter::once(0xFEFF).chain(words.encode_utf16());
    Object::string_literal(units.flat_map(u16::to_be_bytes).collect::<Vec<u8>>())
}
