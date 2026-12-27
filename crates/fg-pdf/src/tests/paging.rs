//! Pages in another order, turned, or taken out.

use super::{bookmark, bytes, field, has, outline, page, paper, read, says, top, typed};
use crate::pages::{Page, keep};
use crate::trouble::What;
use lopdf::{Document, Object, dictionary};

fn as_is(all: &[usize]) -> Vec<Page> {
    all.iter().map(|&at| Page { at, turns: 0 }).collect()
}

fn kept(mut doc: Document, pages: &[usize]) -> Document {
    keep(&mut doc, &as_is(pages)).unwrap();
    read(&bytes(doc))
}

#[test]
fn pages_come_in_the_order_asked_for() {
    let doc = kept(paper(&["one", "two", "three"]), &[2, 0, 1]);
    assert_eq!(says(&doc), ["three", "one", "two"]);
}

#[test]
fn a_page_keeps_what_it_had_from_its_group() {
    let doc = kept(paper(&["one", "two"]), &[1]);
    let page = doc.get_dictionary(page(&doc, 0)).unwrap();
    assert_eq!(page.get(b"MediaBox").unwrap().as_array().unwrap().len(), 4);
    assert!(page.has(b"Resources"));
}

#[test]
fn a_turned_page_is_turned_from_where_it_was() {
    let mut doc = paper(&["one", "two"]);
    let first = page(&doc, 0);
    doc.get_dictionary_mut(first).unwrap().set("Rotate", 270);
    let turned = [Page { at: 0, turns: 2 }, Page { at: 1, turns: 3 }];
    keep(&mut doc, &turned).unwrap();
    let doc = read(&bytes(doc));
    let turns = |at| {
        doc.get_dictionary(page(&doc, at))
            .unwrap()
            .get(b"Rotate")
            .unwrap()
            .as_i64()
            .unwrap()
    };
    assert_eq!([turns(0), turns(1)], [90, 270]);
}

#[test]
fn nothing_of_a_page_that_was_taken_out_is_left_in_the_file() {
    let mut doc = paper(&["open", "secret", "end"]);
    let secret = page(&doc, 1);
    let first = page(&doc, 0);
    bookmark(&mut doc, vec![("Start", top(first)), ("About the secret", top(secret))]);
    field(&mut doc, secret, "name", "typed on the secret page");
    field(&mut doc, first, "other", "stays");
    // Read aloud: a heading on each page, with its words.
    let (root, one, two) = (doc.new_object_id(), doc.new_object_id(), doc.new_object_id());
    for (id, page, words) in [(one, first, "aloud"), (two, secret, "secret aloud")] {
        let part = dictionary! {
            "S" => "H1", "P" => root, "Pg" => page, "K" => 0, "ActualText" => Object::string_literal(words)
        };
        doc.objects.insert(id, part.into());
    }
    let numbers = dictionary! { "Nums" => vec![0.into(), vec![one.into()].into(), 1.into(), vec![two.into()].into()] };
    let tree = dictionary! { "Type" => "StructTreeRoot", "K" => vec![one.into(), two.into()], "ParentTree" => numbers };
    doc.objects.insert(root, tree.into());
    // A name for a place on it, and one to begin with.
    let places = dictionary! { "Names" => vec![Object::string_literal("secret place"), top(secret)] };
    let catalog = doc.catalog_mut().unwrap();
    catalog.set("StructTreeRoot", root);
    catalog.set("Names", dictionary! { "Dests" => places });
    catalog.set("OpenAction", top(secret));

    let doc = kept(doc, &[0, 2]);
    assert_eq!(says(&doc), ["open", "end"]);
    assert_eq!(outline(&doc), "Start 0");
    assert_eq!(typed(&doc), [("other".into(), "stays".into())]);
    assert!(has(&doc, "aloud"), "what is read aloud of the others stays");
    assert!(!has(&doc, "secret"));
    assert!(!doc.catalog().unwrap().has(b"OpenAction"));
}

#[test]
fn a_bookmark_stays_for_those_under_it() {
    let mut doc = paper(&["one", "two"]);
    let (first, second) = (page(&doc, 0), page(&doc, 1));
    let mut marks = bookmark(&mut doc, vec![("Part", top(first)), ("Chapter", top(second))]);
    let under = marks.pop().unwrap();
    marks[0].under.push(under);
    crate::places::hang(&mut doc, &marks);
    assert_eq!(outline(&doc), "Part 0 [Chapter 1]");
    assert_eq!(outline(&kept(doc, &[1])), "Part - [Chapter 0]");
}

#[test]
fn links_by_name_still_lead_to_their_page() {
    let mut doc = paper(&["one", "two", "three"]);
    let third = page(&doc, 2);
    let places = dictionary! { "Names" => vec![Object::string_literal("end"), top(third)] };
    doc.catalog_mut()
        .unwrap()
        .set("Names", dictionary! { "Dests" => places });
    bookmark(
        &mut doc,
        vec![
            ("The end", Object::string_literal("end")),
            ("Nowhere", Object::string_literal("gone")),
        ],
    );
    assert_eq!(outline(&kept(doc, &[0, 2])), "The end 1, Nowhere -");
}

#[test]
fn one_page_can_be_in_the_file_twice() {
    let mut doc = paper(&["one"]);
    let only = page(&doc, 0);
    crate::pages::hang(&mut doc, &[only, only]);
    let mut doc = read(&bytes(doc));
    keep(&mut doc, &[Page { at: 0, turns: 0 }, Page { at: 1, turns: 1 }]).unwrap();
    let doc = read(&bytes(doc));
    assert_eq!(says(&doc), ["one", "one"]);
    assert!(!doc.get_dictionary(page(&doc, 0)).unwrap().has(b"Rotate"));
}

#[test]
fn pages_that_arent_there_are_refused() {
    for wrong in [&[][..], &[2], &[0, 0]] {
        assert_eq!(
            keep(&mut paper(&["one", "two"]), &as_is(wrong)),
            Err(What::NoPages),
            "{wrong:?}"
        );
    }
}

#[test]
fn a_group_in_itself_ends() {
    let mut doc = paper(&["one"]);
    let only = page(&doc, 0);
    let loops = doc.new_object_id();
    doc.objects
        .insert(loops, dictionary! { "Type" => "Pages", "Parent" => loops }.into());
    doc.get_dictionary_mut(only).unwrap().set("Parent", loops);
    keep(&mut doc, &as_is(&[0])).unwrap();
}
