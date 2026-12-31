//! HTML as the blocks of a document: what a mail says, and a table that a notebook worked out.
//!
//! What is written is kept, with its headings, lists, tables, quotes and links. Nothing in it is run or fetched, and what
//! it hides isn't shown. It is read tag by tag, since mails close them as they like.

use super::markdown::{Block, Line, Look, Marker, Says, heading, table};
use html5ever::tokenizer::states::RawKind;
use html5ever::tokenizer::{
    BufferQueue, CharacterTokens, EndTag, StartTag, Tag, TagToken, Token, TokenSink, TokenSinkResult, Tokenizer,
    TokenizerOpts,
};
use std::mem::take;

/// Quotes deeper than this are as deep as this.
const MOST_QUOTED: usize = 8;
/// Text in one piece longer than this is taken apart where a box ends.
const LONG: usize = 2000;
/// Cells of a table that one is as wide as, at most.
const WIDEST: usize = 50;
/// A picture this small only tells its sender that the mail was opened, or makes room.
const TINY: u32 = 2;

/// What was read of some HTML.
#[derive(Debug, Default)]
pub(super) struct Written {
    pub(super) blocks: Vec<Block>,
    /// It has pictures that aren't shown.
    pub(super) left_out: bool,
}

/// Reads `html`. A picture is shown if `place` gives an address in the document for its own one. Headings are `below` as
/// many others.
pub(super) fn read(html: &str, below: usize, place: &mut dyn FnMut(&str) -> Option<String>) -> Written {
    read_as(html, false, below, place)
}

/// Reads `html` that is XML too, as in a book: there a tag that ends itself (`<title/>`) holds nothing, whichever it is.
pub(super) fn read_xml(html: &str, below: usize, place: &mut dyn FnMut(&str) -> Option<String>) -> Written {
    read_as(html, true, below, place)
}

fn read_as(html: &str, is_xml: bool, below: usize, place: &mut dyn FnMut(&str) -> Option<String>) -> Written {
    let mut input = BufferQueue::default();
    input.push_back(html.into());
    let writer = Writer {
        is_xml,
        ..Writer::new(below, place)
    };
    let mut tokenizer = Tokenizer::new(writer, TokenizerOpts::default());
    let _ = tokenizer.feed(&mut input);
    tokenizer.end();
    tokenizer.sink.finish()
}

/// Whether a link to `address` is one that is followed: into the web, or to someone's mail.
fn is_outside(address: &str) -> bool {
    ["http://", "https://", "mailto:"]
        .iter()
        .any(|scheme| begins(address, scheme))
}

fn begins(address: &str, with: &str) -> bool {
    let start = address.get(..with.len());
    start.is_some_and(|start| start.eq_ignore_ascii_case(with))
}

/// Whether `name` is a tag that nothing is in, and that has no end.
fn is_empty(name: &str) -> bool {
    matches!(
        name,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "wbr"
    )
}

/// Whether blocks can be in a tag called `name`.
fn holds_blocks(name: &str) -> bool {
    matches!(
        name,
        "div" | "td" | "th" | "tr" | "tbody" | "thead" | "tfoot" | "table" | "ul" | "ol" | "menu" | "blockquote"
    ) || (is_block(name) && name != "p")
}

/// Which of the tags in `open` a tag called `name` ends by beginning, as in a browser: a paragraph ends where the next
/// block begins, and a cell where the next one does.
fn closed_by(open: &[String], name: &str) -> Option<usize> {
    let within = |outer: &[&str]| {
        let last = open.iter().rposition(|open| outer.contains(&open.as_str()));
        last.map_or(0, |last| last + 1)
    };
    let first = |from: usize, ends: &[&str]| {
        let at = open
            .get(from..)?
            .iter()
            .position(|open| ends.contains(&open.as_str()))?;
        Some(from + at)
    };
    match name {
        "td" | "th" => first(within(&["table", "tr"]), &["td", "th"]),
        "tr" => first(within(&["table"]), &["tr", "td", "th"]),
        "tbody" | "thead" | "tfoot" => first(within(&["table"]), &["tbody", "thead", "tfoot", "tr", "td", "th"]),
        "li" => first(within(&["ul", "ol", "menu"]), &["li", "p"]),
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "hr" | "pre" | "p" => first(within(&["td", "th", "table"]), &["p"]),
        _ if holds_blocks(name) => first(within(&["td", "th", "table"]), &["p"]),
        _ => None,
    }
}

/// What a line will be.
#[derive(Clone, Debug, Default)]
enum Kind {
    #[default]
    Paragraph,
    Heading(usize),
    Item(usize, Marker),
}

/// What the blocks being read are in.
enum Holder {
    /// A quote, and the blocks before it.
    Quote(Vec<Block>),
    /// A quote too deep to be one.
    Plain,
    Table(Table),
}

struct Table {
    before: Vec<Block>,
    rows: Vec<Vec<Vec<Block>>>,
    in_cell: bool,
    /// How many columns the cell is wide.
    width: usize,
    /// The lists the table is in.
    lists: Vec<Option<usize>>,
}

struct Writer<'a> {
    /// A tag that ends itself holds nothing.
    is_xml: bool,
    below: usize,
    place: &'a mut dyn FnMut(&str) -> Option<String>,
    blocks: Vec<Block>,
    line: Line,
    kind: Kind,
    holders: Vec<Holder>,
    /// The lists it is in, each with the number of its next item if it has numbers.
    lists: Vec<Option<usize>>,
    /// The tags open that say how text looks.
    looks: Vec<(String, Says)>,
    /// The tag whose content isn't shown, and those open in it. Empty while everything is.
    skipped: Vec<String>,
    /// In how many tags it is that keep their text's lines.
    kept: usize,
    /// Where the link leads that is open, and where it begins in the line.
    link: Option<(String, usize)>,
    left_out: bool,
}

impl<'a> Writer<'a> {
    fn new(below: usize, place: &'a mut dyn FnMut(&str) -> Option<String>) -> Self {
        Self {
            is_xml: false,
            below,
            place,
            blocks: Vec::new(),
            line: Line::default(),
            kind: Kind::Paragraph,
            holders: Vec::new(),
            lists: Vec::new(),
            looks: Vec::new(),
            skipped: Vec::new(),
            kept: 0,
            link: None,
            left_out: false,
        }
    }

    fn finish(mut self) -> Written {
        self.end_block();
        while let Some(holder) = self.holders.pop() {
            self.end_holder(holder);
        }
        Written {
            blocks: self.blocks,
            left_out: self.left_out,
        }
    }

    fn look(&self) -> Look {
        let says = self
            .looks
            .iter()
            .rev()
            .fold(Says::default(), |says, (_, more)| says.or(*more));
        says.look(matches!(self.kind, Kind::Heading(_)))
    }

    /// What was written is a block of its own. A link goes on in the next one.
    fn end_block(&mut self) {
        if let Some((address, start)) = &self.link {
            self.line.end_link(*start, address);
        }
        let text = take(&mut self.line).finish();
        if !text.is_empty() {
            let block = match &mut self.kind {
                Kind::Paragraph => Block::Paragraph(text),
                Kind::Heading(level) => Block::Heading(*level, heading(vec![Block::Paragraph(text)])),
                // What comes after its first block goes on with it.
                Kind::Item(depth, marker) => Block::Item(*depth, std::mem::replace(marker, Marker::Nothing), text),
            };
            self.blocks.push(block);
        }
        if let Some((_, start)) = &mut self.link {
            *start = self.line.begin_link();
        }
    }

    /// Ends the block, and begins one of the kind that is in no other tag.
    fn begin(&mut self, kind: Kind) {
        self.end_block();
        self.kind = kind;
    }

    /// The kind of text that isn't in a tag that says which.
    fn usual(&self) -> Kind {
        match self.lists.len() {
            0 => Kind::Paragraph,
            depth => Kind::Item(depth - 1, Marker::Nothing),
        }
    }

    /// Ends the block. What comes next is of the usual kind, unless it is the first of its item.
    fn begin_usual(&mut self) {
        self.end_block();
        let is_new = matches!(&self.kind, Kind::Item(depth, marker) if *marker != Marker::Nothing && depth + 1 == self.lists.len());
        if !is_new {
            self.kind = self.usual();
        }
    }

    /// A box begins or ends: what is next is on another line.
    fn end_box(&mut self) {
        if self.line.len() > LONG {
            self.end_block();
        } else {
            self.line.push_end();
        }
    }

    fn text(&mut self, text: &str) {
        let look = self.look();
        if self.kept == 0 {
            return self.line.push(text, look);
        }
        for (nth, line) in text.split('\n').enumerate() {
            if nth > 0 {
                self.line.push_break();
            }
            let line = line.trim_end_matches('\r');
            let words = line.trim_start_matches(' ');
            let indent = "\u{A0}".repeat(line.len() - words.len());
            self.line.push(&format!("{indent}{words}"), look);
        }
    }

    fn end_holder(&mut self, holder: Holder) {
        match holder {
            Holder::Plain => {}
            Holder::Quote(before) => {
                let quoted = std::mem::replace(&mut self.blocks, before);
                if !quoted.is_empty() {
                    self.blocks.push(Block::Quote(quoted));
                }
            }
            Holder::Table(mut of) => {
                self.end_cell_of(&mut of);
                self.blocks = of.before;
                self.blocks.extend(table(of.rows));
                self.lists = of.lists;
                self.kind = self.usual();
            }
        }
    }

    /// Ends the quotes that are in the table's cell, if it is in a table, and gives the table to go on with.
    fn table(&mut self) -> Option<Table> {
        if !self.holders.iter().any(|holder| matches!(holder, Holder::Table(_))) {
            return None;
        }
        self.end_block();
        loop {
            match self.holders.pop()? {
                Holder::Table(table) => return Some(table),
                holder => self.end_holder(holder),
            }
        }
    }

    /// The cell that is open ends.
    fn end_cell_of(&mut self, table: &mut Table) {
        let blocks = take(&mut self.blocks);
        self.lists.clear();
        self.kind = Kind::Paragraph;
        if !take(&mut table.in_cell) {
            // What is in a table but in none of its cells is before it, as in a browser.
            table.before.extend(blocks);
            return;
        }
        if table.rows.is_empty() {
            table.rows.push(Vec::new());
        }
        if let Some(row) = table.rows.last_mut() {
            row.push(blocks);
            row.extend((1..table.width).map(|_| Vec::new()));
        }
    }

    fn start(&mut self, tag: &Tag) -> TokenSinkResult<()> {
        let name = &*tag.name;
        if let Some(at) = closed_by(&self.skipped, name) {
            self.skipped.truncate(at);
        }
        let raw = match name {
            "script" => Some(RawKind::ScriptData),
            "style" | "iframe" | "noembed" | "noframes" => Some(RawKind::Rawtext),
            "title" | "textarea" => Some(RawKind::Rcdata),
            _ => None,
        };
        let is_skipped = !self.skipped.is_empty() || matches!(name, "template" | "svg" | "select") || is_hidden(tag);
        if raw.is_some() || (is_skipped && !tag.self_closing && !is_empty(name)) {
            self.skipped.push(name.to_owned());
        }
        if let Some(raw) = raw {
            return TokenSinkResult::RawData(raw);
        }
        if is_skipped {
            if name == "image" && self.skipped.first().is_some_and(|outer| outer == "svg") {
                self.drawn_picture(tag);
            }
            return TokenSinkResult::Continue;
        }
        match name {
            "br" => self.line.push_break(),
            "hr" => {
                self.end_block();
                self.blocks.push(Block::Rule);
            }
            "img" => self.picture(tag),
            "a" => self.begin_link(tag),
            "div" => self.end_box(),
            "pre" => {
                self.end_block();
                self.kept += 1;
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let level = name.as_bytes().get(1).map_or(1, |digit| usize::from(digit - b'0'));
                self.begin(Kind::Heading((level + self.below).min(6)));
            }
            "ul" | "ol" | "menu" => {
                self.end_block();
                let first = attribute(tag, "start").and_then(|start| start.trim().parse().ok());
                self.lists.push((name == "ol").then(|| first.unwrap_or(1)));
                self.kind = self.usual();
            }
            "li" => self.begin_item(),
            "blockquote" => {
                self.end_block();
                let quotes = self.holders.iter().filter(|one| matches!(one, Holder::Quote(_)));
                self.holders.push(if quotes.count() < MOST_QUOTED {
                    Holder::Quote(take(&mut self.blocks))
                } else {
                    Holder::Plain
                });
            }
            "table" => {
                self.end_block();
                self.holders.push(Holder::Table(Table {
                    before: take(&mut self.blocks),
                    rows: Vec::new(),
                    in_cell: false,
                    width: 1,
                    lists: take(&mut self.lists),
                }));
                self.kind = Kind::Paragraph;
            }
            "tr" => {
                if let Some(mut table) = self.table() {
                    self.end_cell_of(&mut table);
                    table.rows.push(Vec::new());
                    self.holders.push(Holder::Table(table));
                }
            }
            "td" | "th" => {
                if let Some(mut table) = self.table() {
                    self.end_cell_of(&mut table);
                    table.in_cell = true;
                    let width = attribute(tag, "colspan").and_then(|width| width.trim().parse().ok());
                    table.width = width.unwrap_or(1).clamp(1, WIDEST);
                    self.holders.push(Holder::Table(table));
                }
            }
            _ if is_block(name) => self.begin_usual(),
            _ => {
                if let Some(says) = says(name).filter(|_| !tag.self_closing) {
                    self.looks.push((name.to_owned(), says));
                }
            }
        }
        TokenSinkResult::Continue
    }

    fn end(&mut self, name: &str) {
        if !self.skipped.is_empty() {
            if let Some(at) = self.skipped.iter().rposition(|open| open == name) {
                self.skipped.truncate(at);
                return;
            }
            if !holds_blocks(name) {
                return;
            }
            // What the hidden tag is in ends, and so does that.
            self.skipped.clear();
        }
        match name {
            // As browsers take it.
            "br" => self.line.push_break(),
            "a" => self.end_link(),
            "div" => self.end_box(),
            "pre" => {
                self.end_block();
                self.kept = self.kept.saturating_sub(1);
            }
            "ul" | "ol" | "menu" => {
                self.end_block();
                self.lists.pop();
                self.kind = self.usual();
            }
            "blockquote" => {
                self.end_block();
                if !matches!(self.holders.last(), None | Some(Holder::Table(_)))
                    && let Some(quote) = self.holders.pop()
                {
                    self.end_holder(quote);
                }
            }
            "td" | "th" | "tr" => {
                if let Some(mut table) = self.table() {
                    self.end_cell_of(&mut table);
                    self.holders.push(Holder::Table(table));
                }
            }
            "table" => {
                if let Some(table) = self.table() {
                    self.end_holder(Holder::Table(table));
                }
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => self.begin(self.usual()),
            _ if is_block(name) => self.begin_usual(),
            _ => {
                if let Some(at) = self.looks.iter().rposition(|(open, _)| open == name) {
                    self.looks.remove(at);
                }
            }
        }
    }

    fn begin_item(&mut self) {
        // One in no list is in one of its own.
        if self.lists.is_empty() {
            self.lists.push(None);
        }
        let depth = self.lists.len() - 1;
        let marker = match self.lists.last_mut() {
            Some(Some(next)) => {
                let number = *next;
                *next = next.saturating_add(1);
                Marker::Number(number, format!("{number}."))
            }
            _ => Marker::Bullet,
        };
        self.begin(Kind::Item(depth, marker));
    }

    fn begin_link(&mut self, tag: &Tag) {
        self.end_link();
        let address: String = attribute(tag, "href")
            .unwrap_or_default()
            .trim()
            .chars()
            .filter(|c| !matches!(c, '\t' | '\r' | '\n'))
            .collect();
        if is_outside(&address) {
            self.link = Some((address, self.line.begin_link()));
        }
    }

    fn end_link(&mut self) {
        if let Some((address, start)) = self.link.take() {
            self.line.end_link(start, &address);
        }
    }

    /// A picture in a drawing, which is how many books have their cover and pictures that fill a page. The rest of the
    /// drawing isn't shown.
    fn drawn_picture(&mut self, tag: &Tag) {
        let is_shown = |one: &String| matches!(&**one, "svg" | "g" | "a" | "switch" | "image");
        let address = attribute(tag, "href").or_else(|| attribute(tag, "xlink:href"));
        let Some(address) = address.map(str::trim).filter(|_| self.skipped.iter().all(is_shown)) else {
            return;
        };
        if let Some(place) = (self.place)(address) {
            self.line.push_picture(&place, "", None);
        } else {
            self.left_out |= is_elsewhere(address);
        }
    }

    fn picture(&mut self, tag: &Tag) {
        let name = attribute(tag, "alt").unwrap_or_default().trim();
        let side = |side| attribute(tag, side).and_then(|side| side.trim().trim_end_matches("px").parse::<u32>().ok());
        let (width, height) = (side("width"), side("height"));
        // Old books for Amazon's readers say by its number which picture it is.
        let address = attribute(tag, "src").or_else(|| attribute(tag, "recindex"));
        if let Some(place) = address.and_then(|address| (self.place)(address.trim())) {
            self.line.push_picture(&place, name, width.filter(|width| *width > 0));
        } else if width.is_none_or(|width| width > TINY) && height.is_none_or(|height| height > TINY) {
            let address = attribute(tag, "src").unwrap_or_default().trim_start();
            self.left_out |= is_elsewhere(address);
            if !name.is_empty() {
                let look = Look {
                    italic: true,
                    ..self.look()
                };
                self.line.push(name, look);
            }
        }
    }
}

/// Whether the picture at `address` would have to be fetched from the net.
fn is_elsewhere(address: &str) -> bool {
    ["http://", "https://", "//"].iter().any(|start| begins(address, start))
}

impl TokenSink for Writer<'_> {
    type Handle = ();

    fn process_token(&mut self, token: Token, _: u64) -> TokenSinkResult<()> {
        match token {
            CharacterTokens(text) if self.skipped.is_empty() => self.text(&text),
            TagToken(tag) if tag.kind == StartTag && self.is_xml && tag.self_closing && !is_empty(&tag.name) => {
                // A cell with nothing in it is one all the same.
                if matches!(&*tag.name, "td" | "th") {
                    let _ = self.start(&tag);
                    self.end(&tag.name);
                } else if &*tag.name == "image" {
                    let _ = self.start(&tag);
                }
            }
            TagToken(tag) if tag.kind == StartTag => return self.start(&tag),
            TagToken(tag) if tag.kind == EndTag => self.end(&tag.name),
            _ => {}
        }
        TokenSinkResult::Continue
    }
}

fn attribute<'a>(tag: &'a Tag, name: &str) -> Option<&'a str> {
    let one = tag.attrs.iter().find(|one| &*one.name.local == name)?;
    Some(&one.value)
}

/// Whether what is in `tag` isn't to be seen, as the line that some mails have only for the list of mails.
fn is_hidden(tag: &Tag) -> bool {
    let holds_more = matches!(
        &*tag.name,
        "div" | "span" | "p" | "td" | "tr" | "table" | "section" | "a"
    );
    let has_style = || {
        let style = attribute(tag, "style").unwrap_or_default();
        let style: String = style.chars().filter(|c| !c.is_whitespace()).collect();
        style.to_ascii_lowercase().contains("display:none")
    };
    holds_more && (attribute(tag, "hidden").is_some() || has_style())
}

/// Whether `name` is a tag whose text is a block of its own.
fn is_block(name: &str) -> bool {
    matches!(
        name,
        "p" | "address"
            | "article"
            | "aside"
            | "body"
            | "caption"
            | "center"
            | "dd"
            | "details"
            | "dl"
            | "dt"
            | "fieldset"
            | "figcaption"
            | "figure"
            | "footer"
            | "form"
            | "header"
            | "li"
            | "main"
            | "nav"
            | "section"
            | "summary"
    )
}

/// What the tag `name` says of how its text looks.
fn says(name: &str) -> Option<Says> {
    let plain = Says::default();
    let yes = Some(true);
    Some(match name {
        "b" | "strong" => Says { bold: yes, ..plain },
        "i" | "em" | "cite" => Says { italic: yes, ..plain },
        "u" | "ins" => Says {
            underlined: yes,
            ..plain
        },
        "s" | "strike" | "del" => Says { struck: yes, ..plain },
        "sup" => Says {
            height: Some(super::markdown::Height::Above),
            ..plain
        },
        "sub" => Says {
            height: Some(super::markdown::Height::Below),
            ..plain
        },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::super::markdown::Markdown;
    use super::*;
    use proptest::prelude::*;

    /// The Markdown of `html`, whose pictures called `cid:` are there.
    fn markdown(html: &str) -> String {
        let place = |address: &str| address.strip_prefix("cid:").map(|id| format!("part:{id}"));
        let mut markdown = Markdown::new(1 << 20);
        for block in read(html, 0, &mut { place }).blocks {
            markdown.push(block);
        }
        markdown.finish().text
    }

    #[test]
    fn what_is_written_is_kept_and_what_runs_or_hides_isnt() {
        for (html, reads) in [
            (
                "<p>One <b>bold</b> and <i>two</i></p><p>Next</p>",
                "One <b>bold</b> and <i>two</i>\n\nNext",
            ),
            ("<h2>Title <br>here</h2>text", "## Title here\n\ntext"),
            (
                "a<script>alert('<p>x')</script>b<style>p{}</style><title>t</title>c",
                "abc",
            ),
            ("<div style='Display : none'>secret <div>too</div></div>shown", "shown"),
            // Never closed, but for a browser.
            ("<p style='display:none'>secret<p>Pay<p>Bye", "Pay\n\nBye"),
            ("<p hidden>secret<div>shown</div>", "shown"),
            ("<div><span hidden>secret</div>shown", "shown"),
            ("<table><tr><td hidden>x<td>Shown</table><p>rest</p>", "Shown\n\nrest"),
            ("<table><tr hidden><td>x<tr><td>Shown</table>rest", "Shown\n\nrest"),
            ("<table hidden><tr><td>x<table><tr><td>y</table>z</table>rest", "rest"),
            ("<ul><li>a<p hidden>x<li>b</ul>", "- a\n- b"),
            // A sheet of styles that is hidden is still no tags.
            ("<div hidden><style>a > b {} </div></style>x</div>shown", "shown"),
            (
                "<object data=x>instead <param name=a><p>rest</p></object>",
                "instead\n\nrest",
            ),
            (
                "<div>one</div><div>two</div><div><br></div><div>three</div>",
                "one<br>two<br><br>three",
            ),
            ("a &amp; b &lt;c&gt; *d*", "a \\& b \\<c\\> \\*d\\*"),
            ("<ul><li>a<li>b<ul><li>c</ul></ul>d", "- a\n- b\n  - c\n\nd"),
            (
                "<ol start=3><li>a</li><li><p>b</p><p>c</p></li></ol>",
                "3. a\n4. b\n\n   c",
            ),
            (
                "<blockquote>a<blockquote>b</blockquote></blockquote>c",
                "> a\n>\n> > b\n\nc",
            ),
            ("<pre>a\n  b</pre>", "a<br>\u{A0}\u{A0}b"),
            ("a<hr>b", "a\n\n---\n\nb"),
            ("H<sub>2</sub>O", "H₂O"),
            // Never closed.
            ("<b>a<p>b", "<b>a</b>\n\n<b>b</b>"),
        ] {
            let read = markdown(html).replace("\n> \n", "\n>\n");
            assert_eq!(read, reads, "{html}");
        }
    }

    #[test]
    fn a_link_leads_only_out_and_goes_on_over_blocks() {
        for (html, reads) in [
            (
                "<a href=' https://a.example/x?a=1&amp;b=2 '>go</a>",
                "[go](https://a.example/x?a=1&amp;b=2)",
            ),
            ("<a href='java\nscript:alert(1)'>go</a>", "go"),
            (
                "<a href='file:///C:/x.exe'>go</a> <a href='\\\\server\\x'>on</a>",
                "go on",
            ),
            (
                "<a href='https://a.example'><p>a</p><p>b</p></a>",
                "[a](https://a.example)\n\n[b](https://a.example)",
            ),
            ("<a href='https://a.example'></a>x", "x"),
            (
                "<a href='https://a.example'>a<a href='https://b.example'>b</a>",
                "[a](https://a.example)[b](https://b.example)",
            ),
        ] {
            assert_eq!(markdown(html), reads, "{html}");
        }
    }

    #[test]
    fn a_table_to_be_read_is_one_and_one_that_lays_out_isnt() {
        let read = "<table><tr><th>a<th>b</tr><tr><td>1</td><td>2<br>3</td></tr></table>after";
        assert_eq!(markdown(read), "| a | b |\n| --- | --- |\n| 1 | 2<br>3 |\n\nafter");
        let lays_out =
            "<table><tr><td><h1>Shop</h1><p>Hello</p><table><tr><td>x</td></tr></table></td><td>side</td></tr></table>";
        assert_eq!(markdown(lays_out), "# Shop\n\nHello\n\nx\n\nside");
        let wide = "<table><tr><td colspan=2>all</td></tr><tr><td>1</td><td>2</td></tr></table>";
        assert_eq!(markdown(wide), "| all |  |\n| --- | --- |\n| 1 | 2 |");
    }

    #[test]
    fn pictures_from_elsewhere_are_left_out_and_said_unless_they_only_spy() {
        let left_out = |html| read(html, 0, &mut |_| None).left_out;
        assert!(left_out("<img src='https://a.example/x.png' width=600>"));
        assert!(!left_out("<img src='https://a.example/x.gif' width=1 height='1'>"));
        assert!(left_out("<img src='//a.example/x.png'>"));
        assert!(left_out("<svg><image href='https://a.example/x.png'/></svg>"));
        // Nobody is asked for these.
        assert!(!left_out("<img src='cid:gone'>") && !left_out("<img src='data:image/png;base64,AAAA'>"));
        assert_eq!(
            markdown("<img src='https://a.example/x.png' alt='A cat'>"),
            "<i>A cat</i>"
        );
        assert_eq!(
            markdown("<img src='cid:7' alt='A cat' width='90px'>"),
            r#"<img src="part:7" alt="A cat" width="90">"#
        );
    }

    #[test]
    fn of_a_drawing_only_its_pictures_are_shown() {
        let shown = r#"<img src="part:7""#;
        for drawing in [
            "<svg><image xlink:href='cid:7'/></svg>",
            "<svg><g><title>A</title><image href='cid:7'></image></g><text>none</text></svg>",
        ] {
            let read = markdown(drawing);
            assert!(read.contains(shown) && !read.contains("none"), "{drawing}: {read}");
        }
        for drawing in [
            "<svg><defs><image href='cid:7'/></defs></svg>",
            "<template><svg><image href='cid:7'/></svg></template>",
            "<svg><image href='https://a.example/x.png'/></svg>",
        ] {
            assert_eq!(markdown(drawing), "", "{drawing}");
        }
    }

    #[test]
    fn a_page_nested_without_end_is_read() {
        let deep = 20_000;
        for tag in [
            "blockquote",
            "table><tr><td",
            "ul><li",
            "div",
            "b",
            "a href='https://a.example'",
            "span",
        ] {
            let html = format!("{}end", format!("<{tag}>").repeat(deep));
            assert!(markdown(&html).contains("end"), "{tag}");
        }
    }

    proptest! {
        #[test]
        fn nothing_makes_it_panic(html in "(<|</|>|a|b|td|tr|table|blockquote|li|ul|pre|div|h1| |x|&lt;|\n|=|'|href='https://a.example'){0,60}") {
            markdown(&html);
        }
    }
}
