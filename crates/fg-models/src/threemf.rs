//! 3MF: a ZIP file with objects of triangles and with where they stand. It is what programs for printing in 3D save.

use crate::soup::{Color, Soup, Unit};
use crate::trouble::Trouble;
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read};

/// How often an object may stand somewhere, those in others counted each time.
const MOST_PLACES: usize = 200_000;
/// How deep objects can be in others.
const DEEPEST: usize = 32;
/// The most bytes of a part that are read.
const MOST_PART: u64 = 8 << 30;

type Zip = zip::ZipArchive<BufReader<File>>;
/// Where something stands: what the three directions become, and the way to there.
type Place = [[f64; 3]; 4];

const HERE: Place = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.], [0.; 3]];

/// An object: triangles, or others and where they stand in it.
#[derive(Default)]
struct Object {
    corners: Vec<[f64; 3]>,
    triangles: Vec<([u32; 3], Option<Color>)>,
    others: Vec<Item>,
}

/// An object that stands somewhere.
struct Item {
    /// The part of the file it is in, if that is another one.
    part: Option<String>,
    id: u32,
    place: Place,
}

/// What a part of the file holds.
#[derive(Default)]
struct Part {
    unit: Option<Unit>,
    objects: HashMap<u32, Object>,
    items: Vec<Item>,
}

/// Reads the `file`.
///
/// # Errors
///
/// When it isn't one, or is damaged.
pub(crate) fn read(file: File, soup: &mut Soup) -> Result<Option<Unit>, Trouble> {
    let mut zip = Zip::new(BufReader::new(file)).map_err(|_| Trouble::Damaged)?;
    let main = main_part(&mut zip).unwrap_or_else(|| "3D/3dmodel.model".to_owned());
    let main = plain(&main);
    let first = Part::read(&mut zip, &main)?;
    let unit = first.unit;
    let mut book = Book {
        zip,
        parts: HashMap::from([(main.clone(), first)]),
        places: 0,
    };
    // Those that stand on the plate, which are all there is to print.
    let items = book.parts.get_mut(&main).map(|part| std::mem::take(&mut part.items));
    for item in items.unwrap_or_default() {
        book.put(&main, &item, HERE, 0, soup)?;
    }
    Ok(unit)
}

/// The part that the file says it begins with.
fn main_part(zip: &mut Zip) -> Option<String> {
    let mut found = None;
    let part = zip.by_name("_rels/.rels").ok()?.take(1 << 20);
    each(BufReader::new(part), |event| {
        if let Event::Start(element) = event
            && element.local_name().into_inner() == "Relationship"
            && get(element, "Type").is_some_and(|kind| kind.ends_with("/3dmodel"))
        {
            found = get(element, "Target");
        }
        Ok(())
    })
    .ok()?;
    found
}

/// The name of a part as it has it in the ZIP file.
fn plain(name: &str) -> String {
    name.trim_start_matches('/').to_owned()
}

/// Calls `hear` with everything in the XML that comes `from` somewhere.
///
/// # Errors
///
/// When it can't be read, or `hear` says so.
fn each(from: impl std::io::BufRead, mut hear: impl FnMut(&Event) -> Result<(), Trouble>) -> Result<(), Trouble> {
    let mut reader = Reader::from_reader(from);
    let config = reader.config_mut();
    config.expand_empty_elements = true;
    config.check_end_names = false;
    let mut buffer = Vec::new();
    loop {
        match reader.read_event_into(&mut buffer) {
            Ok(Event::Eof) => return Ok(()),
            Ok(event) => hear(&event)?,
            Err(quick_xml::Error::Io(error)) => {
                return Err(std::io::Error::new(error.kind(), error.to_string()).into());
            }
            Err(_) => return Err(Trouble::Damaged),
        }
        buffer.clear();
    }
}

/// The attribute `name` of an element, whatever is before it.
fn get(element: &BytesStart, name: &str) -> Option<String> {
    let mut attributes = element.attributes().flatten();
    let found = attributes.find(|attribute| attribute.key.local_name().into_inner() == name)?;
    Some(found.value.into_owned())
}

fn number<T: std::str::FromStr>(element: &BytesStart, name: &str) -> Option<T> {
    get(element, name)?.trim().parse().ok()
}

/// Where an element says it stands: twelve numbers.
fn place(element: &BytesStart) -> Place {
    let Some(text) = get(element, "transform") else {
        return HERE;
    };
    let mut numbers = text
        .split_ascii_whitespace()
        .map(|word| word.parse().unwrap_or(f64::NAN));
    [(); 4].map(|()| [(); 3].map(|()| numbers.next().unwrap_or(f64::NAN)))
}

/// `#RRGGBB`, and what is behind it is how much shows through.
fn color(text: &str) -> Option<Color> {
    let digits = text.trim().strip_prefix('#')?.get(..6)?;
    let [_, red, green, blue] = u32::from_str_radix(digits, 16).ok()?.to_be_bytes();
    Some([red, green, blue])
}

/// Where `at` comes to with `place`.
fn moved(at: [f64; 3], place: &Place) -> [f64; 3] {
    [0, 1, 2].map(|axis| at[0] * place[0][axis] + at[1] * place[1][axis] + at[2] * place[2][axis] + place[3][axis])
}

/// Where something is that stands at `inner` in what stands at `outer`.
fn both(inner: &Place, outer: &Place) -> Place {
    let turned = |way: [f64; 3]| {
        let to = moved(way, outer);
        [0, 1, 2].map(|axis| to[axis] - outer[3][axis])
    };
    [
        turned(inner[0]),
        turned(inner[1]),
        turned(inner[2]),
        moved(inner[3], outer),
    ]
}

impl Part {
    /// Reads the part called `name`.
    ///
    /// # Errors
    ///
    /// When there is none, or it is damaged.
    fn read(zip: &mut Zip, name: &str) -> Result<Self, Trouble> {
        let part = zip.by_name(name).map_err(|_| Trouble::Damaged)?;
        let mut this = Self::default();
        let mut now = Now::default();
        each(BufReader::with_capacity(1 << 18, part.take(MOST_PART)), |event| {
            match event {
                Event::Start(element) => this.start(element, &mut now),
                Event::End(element) if element.local_name().into_inner() == "object" => {
                    this.objects.insert(now.id, std::mem::take(&mut now.object));
                }
                _ => {}
            }
            Ok(())
        })?;
        Ok(this)
    }

    fn start(&mut self, element: &BytesStart, now: &mut Now) {
        match element.local_name().into_inner() {
            "model" => {
                self.unit = Some(match get(element, "unit").as_deref() {
                    Some("micron") => Unit::Micron,
                    Some("centimeter") => Unit::Centimeter,
                    Some("inch") => Unit::Inch,
                    Some("foot") => Unit::Foot,
                    Some("meter") => Unit::Meter,
                    _ => Unit::Millimeter,
                });
            }
            "basematerials" | "colorgroup" => now.group = number(element, "id"),
            "base" | "color" => {
                if let Some(group) = now.group {
                    let color = get(element, "displaycolor").or_else(|| get(element, "color"));
                    now.colors
                        .entry(group)
                        .or_default()
                        .push(color.as_deref().and_then(color_of));
                }
            }
            "object" => {
                now.id = number(element, "id").unwrap_or_default();
                now.object = Object::default();
                now.of_object = (number(element, "pid"), number(element, "pindex"));
            }
            "vertex" => {
                let at = ["x", "y", "z"].map(|axis| number(element, axis).unwrap_or(f64::NAN));
                now.object.corners.push(at);
            }
            "triangle" => {
                let corners = ["v1", "v2", "v3"].map(|corner| number(element, corner).unwrap_or(u32::MAX));
                let group = number(element, "pid").or(now.of_object.0);
                let one: Option<usize> = number(element, "p1").or(now.of_object.1);
                let color = group.and_then(|group| now.colors.get(&group)?.get(one.unwrap_or(0)).copied()?);
                now.object.triangles.push((corners, color));
            }
            "component" => now.object.others.extend(item(element)),
            "item" => self.items.extend(item(element)),
            _ => {}
        }
    }
}

/// `color` under a name that isn't one of the values here.
fn color_of(text: &str) -> Option<Color> {
    color(text)
}

/// The object that a component or an item is.
fn item(element: &BytesStart) -> Option<Item> {
    Some(Item {
        part: get(element, "path").map(|path| plain(&path)),
        id: number(element, "objectid")?,
        place: place(element),
    })
}

/// What a part is read with: the object that is being read, and the colors before it.
#[derive(Default)]
struct Now {
    id: u32,
    object: Object,
    /// The group of colors and the color in it that a triangle without one has.
    of_object: (Option<u32>, Option<usize>),
    group: Option<u32>,
    colors: HashMap<u32, Vec<Option<Color>>>,
}

/// The whole file, whose parts are read when an object is in them.
struct Book {
    zip: Zip,
    parts: HashMap<String, Part>,
    places: usize,
}

impl Book {
    /// Puts the object of `item`, which the part `from` names, at its place in `outer`.
    ///
    /// # Errors
    ///
    /// When it isn't there, or there are too many.
    fn put(&mut self, from: &str, item: &Item, outer: Place, deep: usize, soup: &mut Soup) -> Result<(), Trouble> {
        self.places += 1;
        if self.places > MOST_PLACES || deep > DEEPEST {
            return Err(Trouble::TooBig);
        }
        let name = item.part.clone().unwrap_or_else(|| from.to_owned());
        if !self.parts.contains_key(&name) {
            let part = Part::read(&mut self.zip, &name)?;
            self.parts.insert(name.clone(), part);
        }
        let place = both(&item.place, &outer);
        let part = self.parts.get_mut(&name).ok_or(Trouble::Damaged)?;
        let object = part.objects.get_mut(&item.id).ok_or(Trouble::Damaged)?;
        for (corners, color) in &object.triangles {
            let corner = |at: u32| Some(moved(*object.corners.get(usize::try_from(at).ok()?)?, &place));
            let [a, b, c] = corners.map(corner);
            let (Some(a), Some(b), Some(c)) = (a, b, c) else {
                return Err(Trouble::Damaged);
            };
            soup.add([a, b, c], *color);
        }
        // Taken out while it is gone through, so that an object in itself ends there.
        let others = std::mem::take(&mut object.others);
        for other in &others {
            self.put(&name, other, place, deep + 1, soup)?;
        }
        if let Some(object) = self
            .parts
            .get_mut(&name)
            .and_then(|part| part.objects.get_mut(&item.id))
        {
            object.others = others;
        }
        Ok(())
    }
}
