//! EPUB books: a ZIP file with a web page for each chapter, and one that says in which order they are read.

use super::super::Error;
use super::super::markdown::Markdown;
use super::super::xml::{Element, Xml};
use super::{About, INSIDE, chapter, is_only, page};
use crate::doctext::formats::{MAX_PART, Zip, open_zip, unescape_url};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::Path;

/// More chapters aren't read.
const MOST_CHAPTERS: usize = 10_000;
/// The ways of locking a file that only fonts are locked with, which isn't a protection of the book.
const FOR_FONTS: [&str; 2] = ["http://www.idpf.org/2008/embedding", "http://ns.adobe.com/pdf/enc#RC"];

/// A file of the book, as its package lists it.
#[derive(Debug, Default, PartialEq, Eq)]
struct Item {
    /// Where it is in the ZIP file.
    part: String,
    kind: String,
    /// It is the cover, or the page with the table of contents.
    properties: Vec<String>,
}

/// What the package of a book says.
#[derive(Debug, Default)]
struct Package {
    title: Vec<String>,
    authors: Vec<String>,
    items: HashMap<String, Item>,
    /// The ids of the chapters, in the order they are read.
    order: Vec<String>,
    /// The id of the cover, and that of the older kind of table of contents.
    cover: Option<String>,
    contents: Option<String>,
}

/// Writes the book at `path` into `markdown`.
///
/// # Errors
///
/// When it can't be read, or isn't an EPUB.
pub(super) fn read(path: &Path, markdown: &mut Markdown) -> Result<(), Error> {
    let mut zip = open_zip(path)?;
    let container = text_of(&mut zip, "META-INF/container.xml").ok_or(Error::NoPackage)?;
    let at = package_at(&container).ok_or(Error::NoPackage)?;
    let package = Package::read(&text_of(&mut zip, &at).ok_or(Error::NoPackage)?, &at);
    let locked = text_of(&mut zip, "META-INF/encryption.xml").map(|xml| locked(&xml));
    let locked = locked.unwrap_or_default();
    let chapters: Vec<_> = package
        .order
        .iter()
        .filter_map(|id| package.items.get(id))
        .take(MOST_CHAPTERS)
        .collect();
    let cover = package.cover(&zip).filter(|part| !locked.contains(*part));
    let about = About {
        title: package.title.first().cloned().unwrap_or_default(),
        authors: package.authors.clone(),
        cover: cover.map(str::to_owned),
        is_protected: chapters.iter().any(|chapter| locked.contains(&chapter.part)),
    };
    about.write(markdown);
    if about.is_protected {
        return Ok(());
    }
    let names = package.names(&mut zip);
    let cover = cover.map(|cover| format!("{INSIDE}{cover}"));
    for item in chapters {
        if markdown.is_full() {
            break;
        }
        let Some(html) = text_of(&mut zip, &item.part) else {
            continue;
        };
        let written = page(&html, true, &mut |address| {
            let part = beside(&item.part, address)?;
            zip.index_for_name(&part).map(|_| format!("{INSIDE}{part}"))
        });
        if !cover.as_ref().is_some_and(|cover| is_only(&written, cover)) {
            chapter(written, names.get(&item.part).map(String::as_str), markdown);
        }
    }
    Ok(())
}

/// The part of the book called `name` as text, if it has one that can be read.
fn text_of(zip: &mut Zip, name: &str) -> Option<String> {
    let mut bytes = Vec::new();
    zip.by_name(name).ok()?.take(MAX_PART).read_to_end(&mut bytes).ok()?;
    let (text, _, _) = encoding_rs::UTF_8.decode(&bytes);
    Some(text.into_owned())
}

/// The part that `address` leads to, as the part `from` says it. None for one that isn't in the book.
fn beside(from: &str, address: &str) -> Option<String> {
    let address = address.split(['#', '?']).next().filter(|address| !address.is_empty())?;
    if address.contains(':') || address.starts_with("//") {
        return None;
    }
    let address = unescape_url(address);
    let folder = from.rsplit_once('/').map_or("", |(folder, _)| folder);
    let mut names: Vec<&str> = Vec::new();
    let all = if address.starts_with('/') { "" } else { folder };
    for name in all.split('/').chain(address.split('/')) {
        match name {
            "" | "." => {}
            ".." => {
                names.pop()?;
            }
            name => names.push(name),
        }
    }
    Some(names.join("/"))
}

/// Calls `each` with every element of `xml` that has one of the `names`, whatever it is in, and with a way to read its text.
fn elements(xml: &str, names: &[&str], mut each: impl FnMut(&Element, &mut Xml)) {
    let mut xml = Xml::new(xml);
    while let Some(element) = xml.enter_any(names) {
        each(&element, &mut xml);
    }
}

/// Where the package is that the `container` names.
fn package_at(container: &str) -> Option<String> {
    let mut found = None;
    elements(container, &["rootfile"], |element, _| {
        found = found.take().or_else(|| element.get("full-path"));
    });
    found
}

/// The parts that `encryption` says are locked, but for the fonts.
fn locked(encryption: &str) -> HashSet<String> {
    let mut parts = HashSet::new();
    let mut is_for_fonts = false;
    let names = ["EncryptedData", "EncryptionMethod", "CipherReference"];
    elements(encryption, &names, |element, _| match element.name() {
        "EncryptedData" => is_for_fonts = false,
        "EncryptionMethod" => {
            is_for_fonts |= element
                .get("Algorithm")
                .is_some_and(|way| FOR_FONTS.contains(&way.as_str()));
        }
        "CipherReference" if !is_for_fonts => parts.extend(element.get("URI").and_then(|part| beside("", &part))),
        _ => {}
    });
    parts
}

impl Package {
    /// Reads the package `opf`, which is the part `at`.
    fn read(opf: &str, at: &str) -> Self {
        let mut package = Self::default();
        let mut guide = None;
        let names = ["title", "creator", "meta", "item", "spine", "itemref", "reference"];
        elements(opf, &names, |element, inner| match element.name() {
            "title" => package.title.push(inner.text()),
            "creator" => package.authors.push(inner.text()),
            "meta" if element.get("name").as_deref() == Some("cover") => package.cover = element.get("content"),
            "item" => {
                let part = element.get("href").and_then(|address| beside(at, &address));
                if let (Some(id), Some(part)) = (element.get("id"), part) {
                    let properties = element.get("properties").unwrap_or_default();
                    package.items.insert(
                        id,
                        Item {
                            part,
                            kind: element.get("media-type").unwrap_or_default(),
                            properties: properties.split_whitespace().map(str::to_owned).collect(),
                        },
                    );
                }
            }
            "spine" => package.contents = element.get("toc"),
            "itemref" => package.order.extend(element.get("idref")),
            "reference" if element.get("type").as_deref() == Some("cover") => {
                guide = element.get("href").and_then(|address| beside(at, &address));
            }
            _ => {}
        });
        // The guide leads to a page most of the time, but some lead to the picture.
        if package.cover.is_none() {
            let found = package
                .items
                .iter()
                .find(|(_, item)| Some(&item.part) == guide.as_ref());
            package.cover = found.map(|(id, _)| id.clone());
        }
        package
    }

    fn with(&self, property: &str) -> Option<&Item> {
        let has = |item: &&Item| item.properties.iter().any(|one| one == property);
        self.items.values().find(has)
    }

    /// The part that is the cover.
    fn cover(&self, zip: &Zip) -> Option<&str> {
        let named = || self.cover.as_ref().and_then(|id| self.items.get(id));
        let is_picture = |item: &&Item| item.kind.starts_with("image/") && zip.index_for_name(&item.part).is_some();
        let cover = self
            .with("cover-image")
            .filter(is_picture)
            .or_else(|| named().filter(is_picture));
        cover.map(|item| &*item.part)
    }

    /// What the table of contents calls each part: the first of its names for one that has several.
    fn names(&self, zip: &mut Zip) -> HashMap<String, String> {
        let old = || self.contents.as_ref().and_then(|id| self.items.get(id));
        let mut names = HashMap::new();
        let mut add = |from: &str, address: Option<String>, name: String| {
            if let Some(part) = address.and_then(|address| beside(from, &address))
                && !name.trim().is_empty()
            {
                names.entry(part).or_insert(name);
            }
        };
        if let Some(new) = self.with("nav")
            && let Some(page) = text_of(zip, &new.part)
        {
            elements(&page, &["a"], |element, inner| {
                add(&new.part, element.get("href"), inner.text());
            });
        } else if let Some(old) = old()
            && let Some(page) = text_of(zip, &old.part)
        {
            let mut name = String::new();
            elements(&page, &["text", "content"], |element, inner| match element.name() {
                "text" => name = inner.text(),
                "content" => add(&old.part, element.get("src"), std::mem::take(&mut name)),
                _ => {}
            });
        }
        names
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_leads_to_a_part_beside_and_never_out_of_the_book() {
        let to = |address| beside("OPS/text/one.xhtml", address);
        assert_eq!(to("../images/a%20b.png").as_deref(), Some("OPS/images/a b.png"));
        assert_eq!(to("two.xhtml#here").as_deref(), Some("OPS/text/two.xhtml"));
        assert_eq!(to("/cover.jpg").as_deref(), Some("cover.jpg"));
        for outside in [
            "../../../a.png",
            "https://a.example/b.png",
            "//a/b",
            "data:image/png,",
            "#here",
            "",
        ] {
            assert_eq!(to(outside), None, "{outside}");
        }
    }

    #[test]
    fn fonts_alone_can_be_locked_in_a_book_that_isnt_protected() {
        let xml = |way: &str, part: &str| {
            format!(
                r#"<enc:EncryptedData><enc:EncryptionMethod Algorithm="{way}"/><enc:CipherData>
                <enc:CipherReference URI="{part}"/></enc:CipherData></enc:EncryptedData>"#
            )
        };
        let both = format!(
            "<encryption>{}{}</encryption>",
            xml(FOR_FONTS[0], "OPS/a.otf"),
            xml("http://www.w3.org/2001/04/xmlenc#aes128-cbc", "OPS/one.xhtml")
        );
        assert_eq!(locked(&both), HashSet::from(["OPS/one.xhtml".to_owned()]));
        assert_eq!(locked("<encryption/>"), HashSet::new());
    }
}
