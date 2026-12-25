//! Documents: pandoc reads and writes those made of text, and a PDF comes from Office, from LibreOffice, or from a page
//! that Edge prints.
//!
//! What a document names goes nowhere: pictures from the web and from other PCs are left out, and none of the programs
//! gets a way to the network.

use crate::office::Program;
use crate::{Error, Need, Target, ending};
use glint_core::{actions, tools};
use glint_model::paths::into_text;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;

/// Kinds that bring their pictures along. The others name them, so they are read without a way to other files first.
const WITH_PICTURES: [&str; 4] = ["docx", "odt", "epub", "rtf"];

/// What pandoc does with what a document names: only pictures beside it stay. A page's own scripts, frames and links to
/// other files go too, as a page made of them in one piece would fetch them.
const FILTER: &str = r#"local function elsewhere(url)
  url = url:gsub("%%(%x%x)", function(hex) return string.char(tonumber(hex, 16)) end)
  return url:match("^%s*[/\\][/\\]") or (url:match("^%s*%a[%w+.-]+:") and not url:match("^%s*data:"))
end
local fetching = {}
for name in ("img iframe frame link script style object embed video audio source track base svg input form meta"):gmatch("%a+") do
  fetching[name] = true
end
local function raw(element)
  if not element.format:match("^html") then return end
  local text = element.text:lower()
  for name in text:gmatch("<%s*/?%s*(%w+)") do
    if fetching[name] then return {} end
  end
  if text:find("style%s*=") or text:find("url%s*%(") then return {} end
end
return {{
  Image = function(image)
    if elsewhere(image.src) then return image.caption end
  end,
  RawInline = raw,
  RawBlock = raw,
}}
"#;

/// How pages look that are made of a document that says nothing about it.
const LOOKS: &str = "<style>
@page { size: A4; margin: 20mm; }
body { font: 11pt/1.5 'Segoe UI', sans-serif; max-width: 46em; margin: 0 auto; }
@media screen { body { padding: 2em 1em; } }
h1, h2, h3, h4 { line-height: 1.25; break-after: avoid; }
img { max-width: 100%; }
pre, code { font-family: 'Cascadia Mono', Consolas, monospace; font-size: 0.92em; }
pre { white-space: pre-wrap; }
table { border-collapse: collapse; }
th, td { border: 1px solid #bbb; padding: 0.3em 0.6em; text-align: start; }
</style>
";

/// How a document becomes a PDF.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Printer {
    Office(Program),
    LibreOffice(PathBuf),
    /// As a page, which Edge prints.
    Edge(PathBuf),
}

/// LibreOffice's program, where it is installed.
fn libre_office() -> Option<PathBuf> {
    in_programs(r"LibreOffice\program\soffice.exe")
}

/// Edge, which every Windows here has.
fn edge() -> Option<PathBuf> {
    in_programs(r"Microsoft\Edge\Application\msedge.exe")
}

fn in_programs(rest: &str) -> Option<PathBuf> {
    ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(|folder| Path::new(&folder).join(rest))
        .find(|program| program.is_file())
}

/// What makes a PDF of the document at `path` here.
fn printer(path: &Path) -> Option<Printer> {
    let ext = ending(path);
    if let Some(program) = Program::of(&ext) {
        if program.is_there() {
            return Some(Printer::Office(program));
        }
        if let Some(libre) = libre_office() {
            return Some(Printer::LibreOffice(libre));
        }
    }
    let is_text = crate::family(path) == Some(crate::Family::Text);
    is_text.then(edge).flatten().map(Printer::Edge)
}

/// What it takes to make `target` of the document at `path`.
pub(crate) fn needs(path: &Path, target: Target) -> Option<Need> {
    if target != Target::Pdf {
        return Some(Need::Tool("pandoc"));
    }
    match printer(path) {
        None => Some(Need::Office),
        Some(Printer::Edge(_)) if !matches!(&*ending(path), "html" | "htm") => Some(Need::Tool("pandoc")),
        Some(_) => None,
    }
}

/// Writes the document at `path` as `target` to `made`. `work` is a folder for what comes between. Gives the folder with
/// its pictures where they are files of their own.
///
/// # Errors
///
/// When what it takes isn't there, or a program fails or is stopped.
pub(crate) fn convert(
    path: &Path,
    made: &Path,
    target: Target,
    work: &Path,
    stop: &AtomicBool,
) -> Result<Option<PathBuf>, Error> {
    if target == Target::Pdf {
        return pdf(path, made, work, stop).map(|()| None);
    }
    pandoc(path, made, target, work, stop)
}

/// Prints the document at `path` to the PDF `made`.
///
/// # Errors
///
/// When no program for it is there, or it fails or is stopped.
fn pdf(path: &Path, made: &Path, work: &Path, stop: &AtomicBool) -> Result<(), Error> {
    match printer(path).ok_or(Error::NoProgram)? {
        Printer::Office(program) => program.pdf(path, made, stop),
        Printer::LibreOffice(program) => by_libre_office(&program, path, made, work, stop),
        Printer::Edge(program) => {
            if matches!(&*ending(path), "html" | "htm") {
                return print(&program, path, made, work, stop);
            }
            let page = work.join("fg-page.html");
            pandoc(path, &page, Target::Html, work, stop)?;
            let printed = print(&program, &page, made, work, stop);
            fs::remove_file(&page)?;
            printed
        }
    }
}

/// How pandoc calls what it reads.
fn read_as(ext: &str) -> &'static str {
    match ext {
        "docx" => "docx",
        "odt" => "odt",
        "epub" => "epub",
        "rtf" => "rtf",
        // Plain text is made a page first.
        "html" | "htm" | "txt" | "text" => "html",
        "rst" => "rst",
        "org" => "org",
        "tex" => "latex",
        "ipynb" => "ipynb",
        _ => "markdown",
    }
}

const fn written_as(target: Target) -> &'static str {
    match target {
        Target::Docx => "docx",
        Target::Odt => "odt",
        Target::Markdown => "markdown",
        Target::Rtf => "rtf",
        Target::Epub => "epub3",
        Target::Txt => "plain",
        _ => "html5",
    }
}

/// pandoc, whose way to the network ends at this PC.
///
/// # Errors
///
/// When it isn't there.
fn pandoc_command() -> Result<Command, tools::Error> {
    let mut command = tools::command("pandoc")?;
    for name in ["http_proxy", "https_proxy", "HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY"] {
        // The port that throws everything away.
        command.env(name, "http://127.0.0.1:9");
    }
    command.env_remove("NO_PROXY").env_remove("no_proxy");
    Ok(command)
}

/// What the folder for the pictures of the document at `path` is called. A name that is free beside it: what is made
/// says where its pictures are, so the folder must not get another name on its way there.
fn pictures_of(path: &Path) -> std::ffi::OsString {
    let own = |count: usize| {
        let mut name = path.file_name().unwrap_or_default().to_os_string();
        name.push(" media");
        if count > 1 {
            name.push(format!(" {count}"));
        }
        name
    };
    let mut count = 1;
    while path.with_file_name(own(count)).exists() {
        count += 1;
    }
    own(count)
}

/// Has pandoc make `target` of the document at `path`. The folder its pictures are in, when it needs one.
///
/// # Errors
///
/// When it isn't there, fails or is stopped, or a file can't be written.
fn pandoc(path: &Path, made: &Path, target: Target, work: &Path, stop: &AtomicBool) -> Result<Option<PathBuf>, Error> {
    let ext = ending(path);
    let beside = path.parent().unwrap_or_else(|| Path::new("."));
    let between = work.join("fg-between");
    fs::create_dir_all(&between)?;
    let pictures = pictures_of(path);
    let done: Result<(), Error> = (|| {
        let filter = between.join("elsewhere.lua");
        fs::write(&filter, FILTER)?;
        let mut source = path.to_path_buf();
        let mut from = read_as(&ext);
        if matches!(&*ext, "txt" | "text") {
            source = between.join("text.html");
            fs::write(
                &source,
                page_of(&glint_core::textenc::decode(&fs::read(path)?, false).text),
            )?;
        }
        if !WITH_PICTURES.contains(&&*ext) {
            // It may name any file, and some of these kinds take others in: that is not for it to say.
            let tree = between.join("tree.json");
            let mut command = pandoc_command()?;
            command
                .args(["--sandbox", "-f", from, "-t", "json", "-o"])
                .arg(&tree)
                .arg(&source);
            actions::run_tool(command, "pandoc", stop, |_| {})?;
            (source, from) = (tree, "json");
        }
        let mut command = pandoc_command()?;
        command.args(["-f", from, "-t", written_as(target), "--standalone"]);
        command.arg("--lua-filter").arg(&filter);
        command.arg("--resource-path").arg(beside);
        if target == Target::Html {
            let looks = between.join("looks.html");
            fs::write(&looks, LOOKS)?;
            command
                .args(["--embed-resources", "-V", "document-css=false", "-H"])
                .arg(looks);
        }
        if matches!(target, Target::Html | Target::Epub) {
            // Neither goes without a title.
            let name = into_text(path.file_stem().unwrap_or_default());
            let key = if target == Target::Html { "pagetitle" } else { "title" };
            command.arg("--metadata").arg(format!("{key}={name}"));
        }
        if matches!(target, Target::Markdown | Target::Txt) {
            command.args(["--wrap", "none"]);
        }
        if target == Target::Markdown && WITH_PICTURES.contains(&&*ext) {
            // Its place is written as it is given here, so from the folder both are made in.
            command.current_dir(work).arg("--extract-media").arg(&pictures);
        }
        // Written there, so that a name that begins with a minus is none of its options.
        command.arg("-o").arg(made).arg(source);
        Ok(actions::run_tool(command, "pandoc", stop, |_| {})?)
    })();
    fs::remove_dir_all(&between)?;
    let pictures = work.join(pictures);
    done.map(|()| pictures.is_dir().then_some(pictures))
}

/// Text as a page: an empty line begins a paragraph, and lines stay lines.
fn page_of(text: &str) -> String {
    let mut page = String::from("<meta charset=\"utf-8\">\n<p>");
    for line in text.lines() {
        if line.trim().is_empty() {
            page.push_str("</p>\n<p>");
            continue;
        }
        for letter in line.chars() {
            match letter {
                '&' => page.push_str("&amp;"),
                '<' => page.push_str("&lt;"),
                '>' => page.push_str("&gt;"),
                other => page.push(other),
            }
        }
        page.push_str("<br>\n");
    }
    page.push_str("</p>\n");
    page
}

/// Prints the page at `path` to the PDF `made`, by an Edge that knows nobody and reaches nothing.
///
/// # Errors
///
/// When it fails or is stopped, or a file can't be written.
fn print(edge: &Path, path: &Path, made: &Path, work: &Path, stop: &AtomicBool) -> Result<(), Error> {
    let profile = work.join("fg-edge");
    let mut command = Command::new(edge);
    command.args([
        "--headless",
        "--disable-gpu",
        "--no-first-run",
        "--disable-extensions",
        "--disable-sync",
        "--disable-background-networking",
        "--host-resolver-rules=MAP * ~NOTFOUND",
        "--proxy-server=127.0.0.1:9",
        "--no-pdf-header-footer",
    ]);
    let mut own = std::ffi::OsString::from("--user-data-dir=");
    own.push(&profile);
    let mut out = std::ffi::OsString::from("--print-to-pdf=");
    out.push(made);
    command.arg(own).arg(out).arg(path);
    let done = actions::run_tool(command, "Edge", stop, |_| {});
    // Edge lets go of its files a moment after it ends. What stays goes with the folder around it.
    let _ = fs::remove_dir_all(&profile);
    done?;
    if made.is_file() {
        Ok(())
    } else {
        Err(Error::NoAnswer("Edge"))
    }
}

/// Has LibreOffice make a PDF of the document at `path`.
///
/// # Errors
///
/// When it fails or is stopped.
fn by_libre_office(program: &Path, path: &Path, made: &Path, work: &Path, stop: &AtomicBool) -> Result<(), Error> {
    // A profile of its own: with that of a LibreOffice that is open, nothing happens at all.
    let profile = work.join("fg-libre");
    let address = into_text(&profile).replace('\\', "/").replace(' ', "%20");
    let out = work.join("fg-libre-out");
    let mut command = Command::new(program);
    command
        .arg(format!("-env:UserInstallation=file:///{address}"))
        .args(["--headless", "--norestore", "--convert-to", "pdf", "--outdir"])
        .arg(&out)
        .arg(path);
    actions::run_tool(command, "LibreOffice", stop, |_| {})?;
    let there = out.join(path.with_extension("pdf").file_name().unwrap_or_default());
    fs::rename(there, made).map_err(|_| Error::NoAnswer("LibreOffice"))?;
    let _ = fs::remove_dir_all(&profile);
    fs::remove_dir_all(&out)?;
    Ok(())
}
