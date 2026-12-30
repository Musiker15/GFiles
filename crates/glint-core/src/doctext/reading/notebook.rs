//! Jupyter's notebooks: texts as they read, code, and what came of it.

use super::INSIDE;
use super::html;
use super::markdown::{Block, Line, Look, Markdown};
use crate::doctext::Error;
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::BufReader;
use std::path::Path;

/// Only so much of what one piece of code wrote is shown.
const MOST_WRITTEN: usize = 16 * 1024;

/// A text, which a notebook has in one piece or line by line.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
enum Text {
    One(String),
    Lines(Vec<String>),
    /// Something else, as data that is JSON.
    Other(serde::de::IgnoredAny),
}

impl Default for Text {
    fn default() -> Self {
        Self::One(String::new())
    }
}

impl Text {
    fn joined(&self) -> String {
        match self {
            Self::One(text) => text.clone(),
            Self::Lines(lines) => lines.concat(),
            Self::Other(_) => String::new(),
        }
    }
}

/// What something is in each of the kinds there are of it, by their MIME types.
type Bundle = BTreeMap<String, Text>;

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Output {
    #[serde(rename = "output_type")]
    kind: String,
    text: Text,
    data: Bundle,
    ename: String,
    evalue: String,
    traceback: Text,
    /// Those of before 2015 have it here.
    png: Option<Text>,
    jpeg: Option<Text>,
    svg: Option<Text>,
    html: Option<Text>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Cell {
    #[serde(rename = "cell_type")]
    kind: String,
    source: Text,
    /// The code in those of before 2015.
    input: Text,
    level: usize,
    outputs: Vec<Output>,
    attachments: BTreeMap<String, Bundle>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Sheet {
    cells: Vec<Cell>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Notebook {
    cells: Vec<Cell>,
    worksheets: Vec<Sheet>,
    metadata: Value,
}

impl Notebook {
    /// # Errors
    ///
    /// When the file can't be read, or isn't a notebook.
    fn open(path: &Path) -> Result<Self, Error> {
        let file = BufReader::new(std::fs::File::open(path)?);
        Ok(serde_json::from_reader(file)?)
    }

    fn cells(&self) -> impl Iterator<Item = &Cell> {
        self.cells
            .iter()
            .chain(self.worksheets.iter().flat_map(|sheet| &sheet.cells))
    }

    /// The language its code is in, as code is marked with it.
    fn language(&self) -> String {
        let name = ["/language_info/name", "/kernelspec/language"]
            .into_iter()
            .find_map(|place| self.metadata.pointer(place)?.as_str());
        // It is written into the Markdown.
        let is_name = |name: &&str| {
            name.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '#' | '-'))
        };
        name.filter(is_name).unwrap_or("python").to_ascii_lowercase()
    }
}

impl Output {
    /// What came of the code, by its kinds.
    fn text_of(&self, kind: &str) -> Option<String> {
        let old = match kind {
            "image/png" => self.png.as_ref(),
            "image/jpeg" => self.jpeg.as_ref(),
            "image/svg+xml" => self.svg.as_ref(),
            "text/html" => self.html.as_ref(),
            _ => None,
        };
        let text = self.data.get(kind).or(old)?.joined();
        (!text.trim().is_empty()).then_some(text)
    }
}

/// The kinds of pictures that are shown, the ones to choose first before the others, and what files of them end in.
const PICTURES: [(&str, &str); 5] = [
    ("image/png", "png"),
    ("image/jpeg", "jpg"),
    ("image/gif", "gif"),
    ("image/webp", "webp"),
    ("image/svg+xml", "svg"),
];

/// Writes the notebook at `path` into `markdown`.
///
/// # Errors
///
/// When it can't be read, or isn't a notebook.
pub(super) fn read(path: &Path, markdown: &mut Markdown) -> Result<(), Error> {
    let notebook = Notebook::open(path)?;
    let language = notebook.language();
    for (at, cell) in notebook.cells().enumerate() {
        if markdown.is_full() {
            break;
        }
        let source = cell.source.joined();
        match cell.kind.as_str() {
            "markdown" => {
                let mut source = source;
                if !cell.attachments.is_empty() {
                    source = source.replace("(attachment:", &format!("({INSIDE}{at}/"));
                }
                markdown.push(Block::Written(source));
            }
            "heading" => {
                let mut line = Line::default();
                line.push(&source, Look::PLAIN);
                markdown.push(Block::Heading(cell.level.max(1), line.finish()));
            }
            "code" => {
                let code = if source.is_empty() { cell.input.joined() } else { source };
                markdown.push(Block::Code(language.clone(), code));
                for (nth, output) in cell.outputs.iter().enumerate() {
                    write(output, &format!("{at}/{nth}"), markdown);
                }
            }
            _ => markdown.push(Block::Code(String::new(), source)),
        }
    }
    Ok(())
}

/// Writes what came of some code. `place` is where it is in the notebook.
fn write(output: &Output, place: &str, markdown: &mut Markdown) {
    if output.kind == "stream" {
        return markdown.push(Block::Code(String::new(), written(&output.text.joined())));
    }
    if !output.ename.is_empty() {
        let mut said = written(&output.traceback.joined());
        if said.trim().is_empty() {
            said = format!("{}: {}", output.ename, output.evalue);
        }
        return markdown.push(Block::Code(String::new(), said));
    }
    if let Some((_, ending)) = PICTURES.iter().find(|(kind, _)| output.text_of(kind).is_some()) {
        let mut line = Line::default();
        line.push_picture(&format!("{INSIDE}{place}.{ending}"), "", None);
        return markdown.push(Block::Paragraph(line.finish()));
    }
    if let Some(text) = output.text_of("text/markdown").or_else(|| output.text_of("text/latex")) {
        return markdown.push(Block::Written(text));
    }
    if let Some(text) = output.text_of("text/html") {
        let blocks = html::read(&text, 0, &mut |_| None).blocks;
        // One that a script draws has nothing to read in it.
        if !blocks.is_empty() {
            return blocks.into_iter().for_each(|block| markdown.push(block));
        }
    }
    let text = output.text_of("text/plain").unwrap_or_else(|| output.text.joined());
    markdown.push(Block::Code(String::new(), written(&text)));
}

/// What a program wrote, as it is to be seen in the end: without the signs for colors, and of a line that was written
/// again and again only the last.
fn written(text: &str) -> String {
    let mut plain = String::with_capacity(text.len().min(MOST_WRITTEN));
    let mut signs = text.chars();
    while let Some(sign) = signs.next() {
        if sign != '\u{1B}' {
            plain.push(sign);
            continue;
        }
        if signs.next() == Some('[') {
            // Up to the letter that says what it does.
            signs.find(|sign| ('@'..='~').contains(sign));
        }
    }
    let lines = plain.split('\n').map(|line| {
        let line = line.trim_end_matches('\r');
        line.rsplit('\r').next().unwrap_or_default()
    });
    let mut text = lines.collect::<Vec<_>>().join("\n");
    if text.len() > MOST_WRITTEN {
        text.truncate(text.floor_char_boundary(MOST_WRITTEN));
        text.push('…');
    }
    text
}

/// The picture at `address` in the notebook at `path`.
///
/// # Errors
///
/// When the notebook can't be read, or has no such picture.
pub(super) fn picture(path: &Path, address: &str) -> Result<Vec<u8>, Error> {
    let notebook = Notebook::open(path)?;
    let found = (|| {
        let (cell, name) = address.split_once('/')?;
        let cell = notebook.cells().nth(cell.parse().ok()?)?;
        if let Some(attached) = cell.attachments.get(name) {
            return Some(attached.values().next()?.joined()).map(|text| (text, false));
        }
        let (nth, ending) = name.split_once('.')?;
        let output = cell.outputs.get(nth.parse::<usize>().ok()?)?;
        let (kind, _) = PICTURES.iter().find(|(_, one)| *one == ending)?;
        Some((output.text_of(kind)?, ending == "svg"))
    })();
    let (text, is_text) = found.ok_or(Error::NoPart)?;
    if is_text {
        return Ok(text.into_bytes());
    }
    let text: String = text.split_ascii_whitespace().collect();
    base64::Engine::decode(&base64::engine::general_purpose::STANDARD, text).map_err(|_| Error::NoPart)
}

#[cfg(test)]
mod tests;
