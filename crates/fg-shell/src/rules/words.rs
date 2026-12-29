//! Rules in words.

use fg_rules::{Action, Age, Becomes, Conditions, Kind, Refused, Size, Step, Why};
use glint_kit::i18n::{self, Separator};
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_model::format::plural_sentence;
use glint_model::paths::into_text;

/// A megabyte, as the dialog counts sizes.
pub(super) const MB: u64 = 1024 * 1024;

pub(super) fn refused(why: Refused) -> SharedString {
    match why {
        Refused::Drive => t!("A whole drive can't have rules. Choose a folder on it."),
        Refused::System => t!("The folders of Windows and of programs can't have rules."),
        Refused::Profile => t!("The folder of an account can't have rules. Choose one in it, such as Downloads."),
        Refused::Locked => t!("A folder with a password can't have rules."),
    }
}

/// Why nothing goes into a folder.
pub(super) fn refused_target(why: Refused) -> SharedString {
    match why {
        Refused::Locked => t!("Rules put nothing into folders with a password."),
        _ => t!("Rules put nothing into the folders of Windows and of programs."),
    }
}

pub(super) fn kind(kind: Kind) -> SharedString {
    match kind {
        Kind::Pictures => t!("Pictures"),
        Kind::Videos => t!("Videos"),
        Kind::Music => t!("Music"),
        Kind::Documents => t!("Documents"),
        Kind::Archives => t!("Archives"),
        Kind::Programs => t!("Programs"),
    }
}

/// What a file has to be like, in one line.
pub(super) fn conditions(asked: &Conditions) -> SharedString {
    let mut all: Vec<String> = Vec::new();
    if !asked.name.trim().is_empty() {
        all.push(t!("Name: {name}", name = asked.name.trim()).to_string());
    }
    if !asked.extensions.is_empty() {
        all.push(t!("Extension: {extensions}", extensions = asked.extensions.join(", ")).to_string());
    }
    all.extend(asked.kind.map(|asked| kind(asked).to_string()));
    all.extend(asked.size.map(|size| {
        match size {
            Size::Above(bytes) => t!("Larger than {size} MB", size = bytes / MB),
            Size::Below(bytes) => t!("Smaller than {size} MB", size = bytes / MB),
        }
        .to_string()
    }));
    all.extend(asked.age.map(|age| {
        let days = |days: u32| usize::try_from(days).unwrap_or(usize::MAX);
        match age {
            Age::Above(old) => plural_sentence(days(old), "Older than {n} day", "Older than {n} days", &[]),
            Age::Below(old) => plural_sentence(days(old), "Not older than {n} day", "Not older than {n} days", &[]),
        }
    }));
    i18n::join(&all, Separator::Comma).into()
}

/// What becomes of the files.
pub(super) fn action(action: &Action) -> SharedString {
    match action {
        Action::Move(to) => t!("Move to {folder}", folder = into_text(to)),
        Action::Rename(pattern) => t!("Rename to {pattern}", pattern = pattern),
        Action::Recycle => t!("Move to the Recycle Bin"),
    }
}

/// What becomes of one file, for the preview.
pub(super) fn step(step: &Step) -> SharedString {
    match &step.becomes {
        // In its own folder only the name is new.
        Becomes::At(place) if place.parent() == step.file.path.parent() => {
            into_text(place.file_name().unwrap_or_default()).into()
        }
        Becomes::At(place) => into_text(place).into(),
        Becomes::Recycled => t!("Recycle Bin"),
        Becomes::Stays(Why::NoFolder) => t!("Stays: the folder isn't there"),
        Becomes::Stays(Why::Refused) => t!("Stays: rules put nothing into that folder"),
        Becomes::Stays(Why::NoPlace) => t!("Stays: Windows has no place for it there"),
        Becomes::Stays(Why::NoDetail) => t!("Stays: the file lacks something the pattern asks for"),
        Becomes::Stays(Why::NoBin) => t!("Stays: the Recycle Bin doesn't take it"),
        Becomes::Stays(Why::NoName) => t!("Stays: the pattern makes no name that Windows takes"),
    }
}
