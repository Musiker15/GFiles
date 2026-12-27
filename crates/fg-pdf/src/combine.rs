//! Several PDFs as one.

use crate::document::unsign;
use crate::fields::Together;
use crate::objects::{inner, list, number_from, text, tidy};
use crate::places::{self, Mark};
use crate::{pages, structure};
use lopdf::{Dictionary, Document, Object, ObjectId, dictionary};
use std::collections::HashSet;

/// What the whole of a PDF has, of all of them.
struct Whole {
    doc: Document,
    /// The next number for an object.
    free: u32,
    pages: Vec<ObjectId>,
    marks: Vec<Mark>,
    forms: Together,
    attached: Vec<(Vec<u8>, Object)>,
    layers: Layers,
}

/// Parts of pages that can be hidden.
#[derive(Default)]
struct Layers {
    all: Vec<Object>,
    hidden: Vec<Object>,
    order: Vec<Object>,
}

/// One PDF with the pages of `docs`, in their order. Each has a bookmark with its name, and its own under that.
pub(crate) fn combine(docs: impl IntoIterator<Item = (String, Document)>) -> Document {
    let mut whole = Whole {
        doc: Document::with_version("1.7"),
        free: 1,
        pages: Vec::new(),
        marks: Vec::new(),
        forms: Together::default(),
        attached: Vec::new(),
        layers: Layers::default(),
    };
    for (name, doc) in docs {
        whole.add(&name, doc);
    }
    whole.finish()
}

impl Whole {
    fn add(&mut self, name: &str, mut doc: Document) {
        let pages = pages::flat(&mut doc);
        pages::hang(&mut doc, &pages);
        unsign(&mut doc);
        places::settle(&mut doc);
        // It counts from the first page of each.
        structure::drop(&mut doc);
        tidy(&mut doc);
        self.free = number_from(&mut doc, self.free);
        if doc.version > self.doc.version {
            self.doc.version.clone_from(&doc.version);
        }
        let first = self.pages.len();
        self.pages.extend(doc.page_iter());
        self.forms.add(&mut doc);
        self.layers.add(&doc);
        if let Some(names) = doc.catalog().ok().and_then(|catalog| inner(&doc, catalog, b"Names"))
            && let Some(attached) = inner(&doc, names, b"EmbeddedFiles")
        {
            self.attached.extend(places::names(&doc, attached));
        }
        let marks = places::marks(&doc);
        self.doc.objects.append(&mut doc.objects);
        self.doc.max_id = self.free - 1;
        if let Some(&page) = self.pages.get(first) {
            let id = self.doc.add_object(dictionary! {
                "Title" => text(name),
                "Dest" => vec![page.into(), "Fit".into()],
            });
            self.free = self.doc.max_id + 1;
            self.marks.push(Mark { id, under: marks });
        }
    }

    fn finish(self) -> Document {
        let Self {
            mut doc,
            pages,
            marks,
            forms,
            attached,
            layers,
            ..
        } = self;
        let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "PageMode" => "UseOutlines" });
        doc.trailer.set("Root", catalog);
        pages::hang(&mut doc, &pages);
        places::hang(&mut doc, &marks);
        if let Ok(catalog) = doc.catalog_mut() {
            if let Some(form) = forms.form() {
                catalog.set("AcroForm", form);
            }
            if let Some(layers) = layers.whole() {
                catalog.set("OCProperties", layers);
            }
            if let Some(names) = attachments(attached) {
                catalog.set("Names", names);
            }
        }
        doc
    }
}

/// The files that were in the files. Two with one name get a number each in front of it, in their order.
fn attachments(attached: Vec<(Vec<u8>, Object)>) -> Option<Dictionary> {
    if attached.is_empty() {
        return None;
    }
    // A tree of names is in their order.
    let named = attached.into_iter().enumerate().flat_map(|(at, (name, file))| {
        let name = [format!("{at:06} ").into_bytes(), name].concat();
        [Object::string_literal(name), file]
    });
    let files = dictionary! { "Names" => named.collect::<Vec<_>>() };
    Some(dictionary! { "EmbeddedFiles" => files })
}

impl Layers {
    fn add(&mut self, doc: &Document) {
        let Some(layers) = doc
            .catalog()
            .ok()
            .and_then(|catalog| inner(doc, catalog, b"OCProperties"))
        else {
            return;
        };
        let all = list(doc, layers, b"OCGs");
        self.all.extend_from_slice(all);
        let Some(shown) = inner(doc, layers, b"D") else {
            return;
        };
        let starts_hidden = shown
            .get(b"BaseState")
            .and_then(Object::as_name)
            .is_ok_and(|state| state == b"OFF");
        if starts_hidden {
            let on: HashSet<_> = list(doc, shown, b"ON")
                .iter()
                .filter_map(|one| one.as_reference().ok())
                .collect();
            let off = |one: &&Object| one.as_reference().is_ok_and(|id| !on.contains(&id));
            self.hidden.extend(all.iter().filter(off).cloned());
        } else {
            self.hidden.extend_from_slice(list(doc, shown, b"OFF"));
        }
        self.order.extend_from_slice(list(doc, shown, b"Order"));
    }

    fn whole(self) -> Option<Dictionary> {
        (!self.all.is_empty()).then(|| {
            let shown = dictionary! { "OFF" => self.hidden, "Order" => self.order };
            dictionary! { "OCGs" => self.all, "D" => shown }
        })
    }
}
