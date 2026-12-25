//! Files made into another kind on this PC: pictures, sound, videos and documents. Nothing is sent anywhere, and what
//! runs for it gets no way to the network.
//!
//! Pictures are read and written here ([`pictures`]), sound and videos by FFmpeg ([`media`]), documents by pandoc, and
//! PDFs of them by Office, LibreOffice or Edge ([`documents`]). Each file is made in a hidden folder and moved to its
//! place once it is whole (`glint_core::actions`), and nothing that is there already is written over.

#![cfg_attr(test, expect(clippy::missing_panics_doc, reason = "tests panic when they fail"))]

mod documents;
mod facts;
mod media;
mod office;
mod pdf;
mod pictures;
mod serve;

use glint_core::actions::{self, Batch, Job, Output, Progress, Report, ToolError};
use glint_core::{media_tools, tools};
use glint_model::english;
use glint_model::i18n;
use glint_model::paths::into_text;
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// Why a file wasn't converted, said in the interface's language.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The picture's own data is broken, or no codec here reads it.
    #[error("{}", said(english!("The picture can't be read: {error}"), &[("error", .0)]))]
    Unreadable(String),
    /// It has more pixels than fit in the memory given to one.
    #[error("{}", said(english!("The picture is too big to convert"), &[]))]
    TooBig,
    /// Its new kind can't hold it.
    #[error("{}", said(english!("The picture can't be written: {error}"), &[("error", .0)]))]
    Unwritable(String),
    /// Nothing on this PC makes this kind out of that one.
    #[error("{}", said(english!("No program for this is installed: Office or LibreOffice makes a PDF of it"), &[]))]
    NoProgram,
    /// Office answered with an error. Holds its words.
    #[error("{}", said(english!("{program} couldn't do it: {error}"), &[("program", .program), ("error", .error)]))]
    Office {
        /// Word, Excel or PowerPoint.
        program: &'static str,
        /// What it said.
        error: String,
    },
    /// It took so long that it was ended.
    #[error("{}", said(english!("{program} didn't answer"), &[("program", .0)]))]
    NoAnswer(&'static str),
    /// FFmpeg couldn't read or make it.
    #[error(transparent)]
    Media(#[from] media_tools::Error),
    /// The tool isn't installed.
    #[error(transparent)]
    Tool(#[from] tools::Error),
    /// The tool ran and failed, or was stopped.
    #[error(transparent)]
    Run(#[from] ToolError),
    /// A file couldn't be read or written.
    #[error(transparent)]
    Io(#[from] io::Error),
}

fn said(text: &'static str, with: &[(&str, &str)]) -> String {
    i18n::t(i18n::current(), text, with).into_owned()
}

/// What a file is, for what it can become.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    /// A picture.
    Picture,
    /// Music or a recording.
    Sound,
    /// A video.
    Video,
    /// Text with a form: a letter, a page, a book.
    Text,
    /// A document only Office or LibreOffice reads.
    Office,
}

/// What a file can be made into.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    /// A photo in little space.
    Jpeg,
    /// A picture without loss.
    Png,
    /// A picture for the web in less space, by FFmpeg.
    WebP,
    /// The smallest picture, by FFmpeg.
    Avif,
    /// A picture for print, without loss.
    Tiff,
    /// A bare picture.
    Bmp,
    /// A picture of 256 colors, or a video without sound that plays by itself.
    Gif,
    /// An icon, in the sizes Windows asks for.
    Ico,
    /// Pages.
    Pdf,
    /// Sound every player knows.
    Mp3,
    /// AAC sound.
    M4a,
    /// Sound in the least space.
    Opus,
    /// Vorbis sound.
    Ogg,
    /// Sound without loss.
    Flac,
    /// Bare sound.
    Wav,
    /// An H.264 video, which plays everywhere.
    Mp4,
    /// An H.265 video, in about half the space.
    Hevc,
    /// A VP9 video for the web.
    WebM,
    /// The same video and sound in another container.
    Mkv,
    /// Word's.
    Docx,
    /// LibreOffice's.
    Odt,
    /// A page for a browser, in one file.
    Html,
    /// Text with marks.
    Markdown,
    /// What every word processor reads.
    Rtf,
    /// An e-book.
    Epub,
    /// Text alone.
    Txt,
}

use Target as T;

impl Target {
    /// All of them, as they are offered.
    pub const ALL: [Self; 26] = [
        T::Jpeg,
        T::Png,
        T::WebP,
        T::Avif,
        T::Tiff,
        T::Bmp,
        T::Mp4,
        T::Hevc,
        T::WebM,
        T::Mkv,
        T::Gif,
        T::Ico,
        T::Mp3,
        T::M4a,
        T::Opus,
        T::Ogg,
        T::Flac,
        T::Wav,
        T::Pdf,
        T::Docx,
        T::Odt,
        T::Html,
        T::Markdown,
        T::Rtf,
        T::Epub,
        T::Txt,
    ];

    /// The ending of what is made.
    #[must_use]
    pub const fn ext(self) -> &'static str {
        match self {
            T::Jpeg => "jpg",
            T::Png => "png",
            T::WebP => "webp",
            T::Avif => "avif",
            T::Tiff => "tif",
            T::Bmp => "bmp",
            T::Gif => "gif",
            T::Ico => "ico",
            T::Pdf => "pdf",
            T::Mp3 => "mp3",
            T::M4a => "m4a",
            T::Opus => "opus",
            T::Ogg => "ogg",
            T::Flac => "flac",
            T::Wav => "wav",
            T::Mp4 | T::Hevc => "mp4",
            T::WebM => "webm",
            T::Mkv => "mkv",
            T::Docx => "docx",
            T::Odt => "odt",
            T::Html => "html",
            T::Markdown => "md",
            T::Rtf => "rtf",
            T::Epub => "epub",
            T::Txt => "txt",
        }
    }

    /// What it is called. A name, the same in every language.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            T::Jpeg => "JPEG",
            T::Png => "PNG",
            T::WebP => "WebP",
            T::Avif => "AVIF",
            T::Tiff => "TIFF",
            T::Bmp => "BMP",
            T::Gif => "GIF",
            T::Ico => "ICO",
            T::Pdf => "PDF",
            T::Mp3 => "MP3",
            T::M4a => "M4A (AAC)",
            T::Opus => "Opus",
            T::Ogg => "Ogg Vorbis",
            T::Flac => "FLAC",
            T::Wav => "WAV",
            T::Mp4 => "MP4 (H.264)",
            T::Hevc => "MP4 (H.265)",
            T::WebM => "WebM (VP9)",
            T::Mkv => "MKV",
            T::Docx => "Word (DOCX)",
            T::Odt => "OpenDocument (ODT)",
            T::Html => "HTML",
            T::Markdown => "Markdown",
            T::Rtf => "RTF",
            T::Epub => "EPUB",
            T::Txt => "TXT",
        }
    }

    const fn is_sound(self) -> bool {
        matches!(self, T::Mp3 | T::M4a | T::Opus | T::Ogg | T::Flac | T::Wav)
    }

    const fn is_picture(self) -> bool {
        matches!(self, T::Jpeg | T::Png | T::WebP | T::Avif | T::Tiff | T::Bmp | T::Ico)
    }

    /// Whether files of `family` can become it.
    #[must_use]
    pub const fn fits(self, family: Family) -> bool {
        match family {
            Family::Picture => self.is_picture() || matches!(self, T::Gif | T::Pdf),
            Family::Sound => self.is_sound(),
            Family::Video => self.is_sound() || matches!(self, T::Mp4 | T::Hevc | T::WebM | T::Mkv | T::Gif),
            Family::Text => matches!(
                self,
                T::Pdf | T::Docx | T::Odt | T::Html | T::Markdown | T::Rtf | T::Epub | T::Txt
            ),
            Family::Office => matches!(self, T::Pdf),
        }
    }

    /// Whether how well it is made can be chosen for files of `family`.
    #[must_use]
    pub const fn has_quality(self, family: Family) -> bool {
        match self {
            T::Jpeg | T::WebP | T::Avif | T::Mp3 | T::M4a | T::Opus | T::Ogg | T::Mp4 | T::Hevc | T::WebM => true,
            T::Pdf => matches!(family, Family::Picture),
            _ => false,
        }
    }

    /// Whether it can be made smaller in pixels.
    #[must_use]
    pub const fn has_size(self, family: Family) -> bool {
        match family {
            Family::Picture => !matches!(self, T::Ico),
            Family::Video => matches!(self, T::Mp4 | T::Hevc | T::WebM | T::Gif),
            _ => false,
        }
    }

    /// Whether a picture of this kind can say when, where and with what it was taken.
    #[must_use]
    pub const fn keeps_facts(self) -> bool {
        matches!(self, T::Jpeg | T::Png | T::WebP)
    }
}

const PICTURES: &str = "jpg jpeg jpe jfif png gif bmp dib tif tiff webp ico tga ppm pgm pbm pnm qoi hdr ff svg svgz \
     avif heic heif hif jxl jxr wdp dng cr2 cr3 nef nrw arw srf sr2 raf orf rw2 pef";
const SOUNDS: &str = "mp3 m4a m4b aac flac wav ogg oga opus wma aif aiff ape wv amr ac3 dts mka mp2 caf au";
const VIDEOS: &str = "mp4 m4v mov mkv webm avi wmv mpg mpeg m2ts mts ts 3gp 3g2 flv ogv vob mxf asf divx";
const TEXTS: &str = "docx odt rtf epub md markdown html htm txt text rst org tex ipynb";
const OFFICE: &str = "doc docm dot dotx dotm xls xlsx xlsm xlsb ods ppt pptx pptm pps ppsx odp";

/// The ending of `path` in small letters, without its dot.
fn ending(path: &Path) -> String {
    path.extension()
        .map(|ext| into_text(ext).to_lowercase())
        .unwrap_or_default()
}

/// What the file at `path` is, by its name. None for one that nothing is made of.
#[must_use]
pub fn family(path: &Path) -> Option<Family> {
    let ext = ending(path);
    let among = |list: &str| list.split_ascii_whitespace().any(|own| own == ext);
    [
        (PICTURES, Family::Picture),
        (SOUNDS, Family::Sound),
        (VIDEOS, Family::Video),
        (TEXTS, Family::Text),
        (OFFICE, Family::Office),
    ]
    .into_iter()
    .find_map(|(list, family)| among(list).then_some(family))
}

/// The family that all of `paths` are of, when they are of one: what they can become together. Text and Office's
/// documents together are only made into PDFs.
#[must_use]
pub fn shared_family<'a>(paths: impl IntoIterator<Item = &'a Path>) -> Option<Family> {
    let mut shared = None;
    for path in paths {
        let own = family(path)?;
        shared = match shared {
            None => Some(own),
            Some(before) if before == own => Some(own),
            Some(Family::Text | Family::Office) if matches!(own, Family::Text | Family::Office) => Some(Family::Office),
            Some(_) => return None,
        };
    }
    shared
}

/// How well it is made.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quality {
    /// In little space.
    Small,
    /// What suits most.
    #[default]
    Good,
    /// As near to the original as it gets.
    Best,
}

/// How a conversion is done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    /// How well it is made, where that can be chosen.
    pub quality: Quality,
    /// The most pixels: of a picture's longer side, and of a video's shorter one. None leaves them as they are.
    pub most: Option<u32>,
    /// What a picture says of itself (when, where and with what it was taken) goes along.
    pub facts: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            quality: Quality::Good,
            most: None,
            facts: true,
        }
    }
}

/// What must be on the PC for a conversion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    /// The tool with this id, which installs in GFiles.
    Tool(&'static str),
    /// Office or LibreOffice.
    Office,
}

/// What is missing on this PC to make `target` of `paths`. It looks for programs, so it is asked off the UI thread.
#[must_use]
pub fn missing(paths: &[PathBuf], target: Target) -> Option<Need> {
    needs(paths, target).into_iter().find(|need| match need {
        Need::Tool(id) => tools::command(id).is_err(),
        Need::Office => true,
    })
}

/// What it takes to make `target` of `paths`. Office only where it is needed and isn't there.
fn needs(paths: &[PathBuf], target: Target) -> Vec<Need> {
    let mut needs = Vec::new();
    for path in paths {
        let need = match family(path) {
            Some(Family::Picture) => matches!(target, T::WebP | T::Avif).then_some(Need::Tool("ffmpeg")),
            Some(Family::Sound | Family::Video) => Some(Need::Tool("ffmpeg")),
            Some(Family::Text | Family::Office) => documents::needs(path, target),
            None => None,
        };
        needs.extend(need.filter(|need| !needs.contains(need)));
    }
    needs
}

/// Makes `target` of each of `files`, put where `output` says. Pictures become one PDF together.
///
/// # Errors
///
/// When `output` has a name Windows doesn't take. Why a file wasn't converted is in the report.
pub fn convert(
    files: Vec<PathBuf>,
    target: Target,
    options: Options,
    output: &Output,
    stop: &AtomicBool,
    progress: &(dyn Fn(Progress) + Sync),
) -> Result<Report, actions::Error> {
    // Each run has its own work folders: another one in the same folder may still be at work.
    static RUNS: AtomicUsize = AtomicUsize::new(0);
    let pages = target == T::Pdf && files.iter().all(|file| family(file) == Some(Family::Picture));
    let slow = files
        .iter()
        .any(|file| !matches!(family(file), Some(Family::Picture | Family::Sound)));
    let jobs = if pages && !files.is_empty() {
        vec![Job { inputs: files }]
    } else {
        files.into_iter().map(Job::one).collect()
    };
    let tag = format!("convert-{}", RUNS.fetch_add(1, Ordering::Relaxed));
    let batch = Batch {
        owner: 0,
        tag: &tag,
        // A video takes the whole PC, and Office does one after the other.
        at_once: if slow { 1 } else { 3 },
        stop,
    };
    actions::run(&batch, &jobs, output, progress, |job, part, work| {
        let made = work.join(made_name(&job.inputs[0], target));
        match family(&job.inputs[0]) {
            Some(Family::Picture) if target == T::Pdf => pictures::pages(&job.inputs, &made, options, stop, part)?,
            Some(Family::Picture) => pictures::picture(&job.inputs[0], &made, target, options, stop)?,
            Some(Family::Sound | Family::Video) => {
                media::convert(&job.inputs[0], &made, target, options, stop, part)?;
            }
            Some(Family::Text | Family::Office) => {
                let beside = job.inputs[0].parent().unwrap_or_else(|| Path::new("."));
                let into = match output {
                    Output::Folder { name } => beside.join(name),
                    _ => beside.to_path_buf(),
                };
                let pictures = documents::convert(&job.inputs[0], &made, target, work, &into, stop)?;
                return Ok(std::iter::once(made).chain(pictures).collect());
            }
            None => return Err(Error::NoProgram),
        }
        Ok::<_, Error>(vec![made])
    })
}

/// What the file made of `path` is called.
fn made_name(path: &Path, target: Target) -> OsString {
    let mut name = path.file_stem().unwrap_or_default().to_os_string();
    name.push(".");
    name.push(target.ext());
    name
}

#[cfg(test)]
mod tests;
