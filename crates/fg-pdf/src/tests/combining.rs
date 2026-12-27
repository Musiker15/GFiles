//! Several PDFs as one.

use super::{bookmark, bytes, field, has, outline, page, paper, read, says, top, typed};
use crate::combine::combine;
use lopdf::{Document, Object, dictionary};

fn together(docs: Vec<(&str, Document)>) -> Document {
    // As they come: from files.
    let docs = docs
        .into_iter()
        .map(|(name, doc)| (name.to_string(), read(&bytes(doc))));
    read(&bytes(combine(docs)))
}

#[test]
fn all_pages_are_there_in_the_order_of_the_files() {
    let doc = together(vec![
        ("a", paper(&["one", "two"])),
        ("b", paper(&["three"])),
        ("a", paper(&["one"])),
    ]);
    assert_eq!(says(&doc), ["one", "two", "three", "one"]);
}

#[test]
fn each_file_has_a_bookmark_with_its_own_under_it() {
    let mut second = paper(&["two", "three"]);
    let last = page(&second, 1);
    bookmark(&mut second, vec![("Chapter", top(last))]);
    let doc = together(vec![("First", paper(&["one"])), ("Second", second)]);
    assert_eq!(outline(&doc), "First 0, Second 1 [Chapter 2]");
}

#[test]
fn places_with_the_same_name_dont_get_mixed_up() {
    let named = |words: &str| {
        let mut doc = paper(&[words]);
        let place = top(page(&doc, 0));
        doc.catalog_mut()
            .unwrap()
            .set("Dests", dictionary! { "start" => place });
        bookmark(&mut doc, vec![("Go", Object::Name(b"start".to_vec()))]);
        doc
    };
    let doc = together(vec![("a", named("one")), ("b", named("two"))]);
    assert_eq!(outline(&doc), "a 0 [Go 0], b 1 [Go 1]");
}

#[test]
fn what_was_typed_into_forms_stays_with_each() {
    let form = |value: &str| {
        let mut doc = paper(&["form"]);
        let only = page(&doc, 0);
        field(&mut doc, only, "name", value);
        doc
    };
    let doc = together(vec![("a", form("Ann")), ("b", form("Bob")), ("c", form("Cem"))]);
    let expected = [("name", "Ann"), ("name_2", "Bob"), ("name_3", "Cem")];
    assert_eq!(
        typed(&doc),
        expected.map(|(name, value)| (name.to_string(), value.to_string()))
    );
    // The way they write was said once for the whole form.
    let form = doc.catalog().unwrap().get(b"AcroForm").unwrap().as_dict().unwrap();
    for id in crate::objects::references(&doc, form, b"Fields") {
        assert!(doc.get_dictionary(id).unwrap().has(b"DA"));
    }
}

#[test]
fn a_hidden_layer_stays_hidden() {
    let layered = |state: &str| {
        let mut doc = paper(&["layers"]);
        let layer = doc.add_object(dictionary! { "Type" => "OCG", "Name" => Object::string_literal("notes") });
        let shown = if state == "OFF" {
            dictionary! { "OFF" => vec![layer.into()] }
        } else {
            dictionary! { "BaseState" => "OFF" }
        };
        let layers = dictionary! { "OCGs" => vec![layer.into()], "D" => shown };
        doc.catalog_mut().unwrap().set("OCProperties", layers);
        doc
    };
    let doc = together(vec![("a", layered("OFF")), ("b", layered("all"))]);
    let layers = doc.catalog().unwrap().get(b"OCProperties").unwrap().as_dict().unwrap();
    let hidden = layers.get(b"D").unwrap().as_dict().unwrap().get(b"OFF").unwrap();
    assert_eq!(hidden, layers.get(b"OCGs").unwrap());
    assert_eq!(hidden.as_array().unwrap().len(), 2);
}

#[test]
fn files_in_the_files_are_kept() {
    let with = |words: &str| {
        let mut doc = paper(&["one"]);
        let file = doc.add_object(dictionary! { "Type" => "Filespec", "F" => Object::string_literal(words) });
        let files = dictionary! { "Names" => vec![Object::string_literal("data"), file.into()] };
        doc.catalog_mut()
            .unwrap()
            .set("Names", dictionary! { "EmbeddedFiles" => files });
        doc
    };
    let doc = together(vec![("a", with("first.csv")), ("b", with("second.csv"))]);
    assert!(has(&doc, "first.csv") && has(&doc, "second.csv"));
}

#[test]
fn a_reference_to_nothing_leads_to_nothing_of_another_file() {
    // Its number is free here, and one of the other file's after both are numbered.
    let mut first = paper(&["one"]);
    let only = page(&first, 0);
    first.get_dictionary_mut(only).unwrap().set("Lost", (4, 0));
    let free = first.objects.remove(&(4, 0)).unwrap();
    first.objects.insert((90, 0), free);
    let doc = combine([("a".to_string(), first), ("b".to_string(), paper(&["two"]))]);
    let page = doc.get_dictionary(page(&doc, 0)).unwrap();
    assert!(page.get(b"Lost").unwrap().is_null());
}
