//! The icons that folders and shortcuts are shown by: those there are in a file, how one is chosen, and how a picture
//! becomes one.

use crate::com::{in_sta, os_error};
use crate::details::online_only;
use glint_win::icon;
use glint_win::text::wide;
use image::codecs::ico::{IcoEncoder, IcoFrame};
use image::imageops::{FilterType, overlay, resize};
use image::{DynamicImage, ExtendedColorType, ImageDecoder as _, ImageError, ImageReader, RgbaImage};
use std::io::{self, BufRead, Seek};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile, STGM_READ};
use windows::Win32::UI::Shell::{
    FCS_FORCEWRITE, FCSM_ICONFILE, IShellLinkW, SHCNE_UPDATEITEM, SHCNF_PATHW, SHChangeNotify, SHFOLDERCUSTOMSETTINGS,
    SHGetSetFolderCustomSettings, ShellLink,
};
use windows::core::{HSTRING, Interface as _, PWSTR};

/// How many icons are read at once: enough that the file isn't opened for each, few enough to be seen soon.
const AT_ONCE: usize = 32;

/// The sides of a picture made into an icon, in pixels: what Windows shows from the lists to the largest tiles.
const SIDES: [u32; 5] = [256, 64, 48, 32, 16];

/// The most pixels a picture may have that is read whole.
const MOST_PIXELS: u64 = 64_000_000;

/// An icon in a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picked {
    /// A program, a library or a file of icons.
    pub file: PathBuf,
    /// Which of its icons, from 0 on.
    pub index: i32,
}

/// An icon's pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Icon {
    /// In pixels.
    pub width: u32,
    /// In pixels.
    pub height: u32,
    /// Each pixel as red, green, blue and alpha, row by row from the top.
    pub rgba: Vec<u8>,
}

/// Why a picture wasn't made into an icon or a cover.
#[derive(Debug)]
pub enum PictureError {
    /// It has too many pixels.
    TooLarge,
    /// It has more bytes than this, which is the most.
    OverLimit(u64),
    /// It is no picture that can be read.
    Unreadable,
    /// It can't be opened, or the icon can't be written.
    Io(io::Error),
}

impl From<ImageError> for PictureError {
    fn from(error: ImageError) -> Self {
        match error {
            ImageError::Limits(_) => Self::TooLarge,
            // A picture that ends too soon says so this way.
            ImageError::IoError(error) if error.raw_os_error().is_some() => Self::Io(error),
            _ => Self::Unreadable,
        }
    }
}

/// Reads the icons in the program, the library or the file of icons at `file`, `size` pixels square, and gives them to
/// `each` with their index as they come. Ends early once `stop` is set. Answers with how many there are.
///
/// The file is only read. Nothing in it is run.
///
/// # Errors
///
/// When there is no file. One whose contents are only online isn't read, which would download it: that is
/// [`io::ErrorKind::Unsupported`].
pub fn icons_in(file: &Path, size: u16, stop: &AtomicBool, each: &dyn Fn(i32, Icon)) -> io::Result<usize> {
    // Windows says the same of a file without icons as of none.
    is_here(file)?;
    let count = icon::Icon::count_in(file);
    for first in (0..count).step_by(AT_ONCE) {
        let found = icon::Icon::all_in(file, index(first), AT_ONCE.min(count - first), size);
        for (at, icon) in found.into_iter().enumerate() {
            if stop.load(Ordering::Relaxed) {
                return Ok(count);
            }
            if let Some(icon) = icon.and_then(|icon| pixels(&icon)) {
                each(index(first + at), icon);
            }
        }
    }
    Ok(count)
}

/// # Errors
///
/// When there is no file at `path`, or its contents are only online ([`io::ErrorKind::Unsupported`]).
fn is_here(path: &Path) -> io::Result<()> {
    if online_only(path)? {
        return Err(io::ErrorKind::Unsupported.into());
    }
    Ok(())
}

fn index(at: usize) -> i32 {
    i32::try_from(at).unwrap_or(i32::MAX)
}

fn pixels(icon: &icon::Icon) -> Option<Icon> {
    let mut pixels = icon.pixels()?;
    for pixel in pixels.bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Some(Icon {
        width: u32::try_from(pixels.width).ok()?,
        height: u32::try_from(pixels.height).ok()?,
        rgba: pixels.bgra,
    })
}

/// Has the folder at `folder` shown by `icon`, or, with none, as Windows shows folders. All else in its `desktop.ini`
/// stays.
///
/// # Errors
///
/// When Windows can't write it.
pub fn set_folder_icon(folder: &Path, icon: Option<&Picked>) -> io::Result<()> {
    // Windows would say it was done.
    if !std::fs::metadata(folder)?.is_dir() {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    in_sta(|| {
        let mut file = icon.map(|icon| wide(&icon.file));
        let mut settings = SHFOLDERCUSTOMSETTINGS {
            dwSize: glint_model::num::size_u32::<SHFOLDERCUSTOMSETTINGS>(),
            dwMask: FCSM_ICONFILE,
            pszIconFile: PWSTR(file.as_mut().map_or(std::ptr::null_mut(), Vec::as_mut_ptr)),
            iIconIndex: icon.map_or(0, |icon| icon.index),
            ..Default::default()
        };
        // SAFETY: the settings say how large they are, and they and both texts, which end in a zero, live until the
        // call returns.
        unsafe { SHGetSetFolderCustomSettings(&raw mut settings, &HSTRING::from(folder), FCS_FORCEWRITE) }
            .map_err(os_error)
    })?;
    tell(folder);
    Ok(())
}

/// Has the shortcut at `link`, `.lnk`, shown by `icon`, or, with none, by that of what it leads to. All else in it stays.
///
/// # Errors
///
/// When it can't be read or written.
pub fn set_link_icon(link: &Path, icon: Option<&Picked>) -> io::Result<()> {
    glint_win::com::mta();
    let (file, index) = icon.map_or((HSTRING::new(), 0), |icon| {
        (HSTRING::from(icon.file.as_path()), icon.index)
    });
    // SAFETY: makes an object of a class that has this interface, and calls its methods with texts that end in a zero
    // and live until the calls return.
    unsafe {
        let object: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let stored = object.cast::<IPersistFile>()?;
        stored.Load(&HSTRING::from(link), STGM_READ).map_err(os_error)?;
        object.SetIconLocation(&file, index)?;
        stored.Save(&HSTRING::from(link), true).map_err(os_error)?;
    }
    tell(link);
    Ok(())
}

/// Tells every window that shows `item` to read it again.
fn tell(item: &Path) {
    let item = wide(item);
    // SAFETY: a path that ends in a zero, as the flag says, and lives until the call returns.
    unsafe { SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW, Some(item.as_ptr().cast()), None) };
}

/// The picture in `reader`, turned as it says it is to be looked at.
///
/// # Errors
///
/// When it can't be read or has too many pixels.
pub(crate) fn upright<R: BufRead + Seek>(reader: ImageReader<R>) -> Result<DynamicImage, PictureError> {
    let mut decoder = reader.into_decoder()?;
    let (width, height) = decoder.dimensions();
    if u64::from(width) * u64::from(height) > MOST_PIXELS {
        return Err(PictureError::TooLarge);
    }
    let orientation = decoder.orientation()?;
    let mut whole = DynamicImage::from_decoder(decoder)?;
    whole.apply_orientation(orientation);
    Ok(whole)
}

/// Makes the picture at `picture` into an icon at `ico`, in all the sizes Windows shows. One that isn't square stands in
/// the middle of one that is.
///
/// # Errors
///
/// When it can't be read, is too large or only online, and then nothing is written; or when the icon can't be.
pub fn picture_to_ico(picture: &Path, ico: &Path) -> Result<(), PictureError> {
    is_here(picture).map_err(PictureError::Io)?;
    // Its first bytes say what it is, and not its name.
    let reader = ImageReader::open(picture)
        .and_then(ImageReader::with_guessed_format)
        .map_err(PictureError::Io)?;
    let mut whole = upright(reader)?.into_rgba8();
    // A clear pixel has a color too, often black, which would show at the edges once pixels are mixed.
    for pixel in whole.pixels_mut() {
        let [red, green, blue, alpha] = pixel.0;
        pixel.0 = [weighed(red, alpha), weighed(green, alpha), weighed(blue, alpha), alpha];
    }
    let mut last = whole;
    let mut frames = Vec::with_capacity(SIDES.len());
    for side in SIDES {
        // Each is made of the one before, which is much faster than of the picture and looks the same.
        last = fitted(&last, side);
        let mut square = RgbaImage::new(side, side);
        let beside = |of: u32| i64::from((side - of) / 2);
        overlay(&mut square, &last, beside(last.width()), beside(last.height()));
        for pixel in square.pixels_mut() {
            let [red, green, blue, alpha] = pixel.0;
            pixel.0 = [plain(red, alpha), plain(green, alpha), plain(blue, alpha), alpha];
        }
        frames.push(IcoFrame::as_png(&square, side, side, ExtendedColorType::Rgba8)?);
    }
    let mut made = Vec::new();
    IcoEncoder::new(&mut made).encode_images(&frames)?;
    std::fs::write(ico, made).map_err(PictureError::Io)
}

/// `picture` as large as it can be in a square of `side` pixels.
fn fitted(picture: &RgbaImage, side: u32) -> RgbaImage {
    let (width, height) = picture.dimensions();
    let longest = u64::from(width.max(height)).max(1);
    let fit = |of: u32| {
        let of = (u64::from(of) * u64::from(side) + longest / 2) / longest;
        u32::try_from(of).unwrap_or(side).clamp(1, side)
    };
    resize(picture, fit(width), fit(height), FilterType::Lanczos3)
}

/// The share of a color in a pixel of this `alpha`.
fn weighed(color: u8, alpha: u8) -> u8 {
    let share = (u16::from(color) * u16::from(alpha) + 127) / 255;
    u8::try_from(share).unwrap_or(u8::MAX)
}

/// The color whose share this is.
fn plain(share: u8, alpha: u8) -> u8 {
    let color = (u16::from(share) * 255 + u16::from(alpha) / 2) / u16::from(alpha).max(1);
    u8::try_from(color).unwrap_or(u8::MAX)
}
