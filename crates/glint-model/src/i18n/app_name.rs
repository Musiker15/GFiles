//! The name the texts call the app by: Glint, or what an app that embeds Glint's crates is called ([`set_app_name`]).
//!
//! The texts and their translations are written with "Glint" in them, and stay so in the code and the catalogs. The
//! other name goes in as a text is read.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{OnceLock, PoisonError, RwLock};

/// The name in the texts as they are written.
const GLINT: &str = "Glint";

/// Texts that mean Glint itself, whatever the app is called.
const OF_GLINT: &[&str] = &[
    "Glint's pink, or the color chosen in Windows",
    "Windows doesn't let apps from the Microsoft Store change File Explorer's settings. Glint's setup program, from glint.rafd.tech, can",
];

static NAME: OnceLock<&'static str> = OnceLock::new();

/// Calls the app `name` instead of Glint, in every text. Call it first thing in `main`: false, and nothing changes,
/// once it was called.
pub fn set_app_name(name: &'static str) -> bool {
    NAME.set(name).is_ok()
}

/// What the app is called: Glint, or the name an app gave with [`set_app_name`].
#[must_use]
pub fn app_name() -> &'static str {
    NAME.get().copied().unwrap_or(GLINT)
}

static VERSION: OnceLock<&'static str> = OnceLock::new();

/// Says which `version` the app is, where that isn't Glint's. Call it with [`set_app_name`]: false, and nothing changes,
/// once it was called.
pub fn set_app_version(version: &'static str) -> bool {
    VERSION.set(version).is_ok()
}

/// The app's version: Glint's, or the one an app gave with [`set_app_version`].
#[must_use]
pub fn app_version() -> &'static str {
    VERSION.get().copied().unwrap_or(env!("CARGO_PKG_VERSION"))
}

/// Texts an app words otherwise, each by its English words.
static OWN_TEXTS: OnceLock<&'static [(&'static str, &'static str)]> = OnceLock::new();

/// Says some texts otherwise in English: an app whose settings are laid out differently has other pages to name. A catalog
/// has its own words for them. False, and nothing changes, once it was called.
pub fn set_own_texts(texts: &'static [(&'static str, &'static str)]) -> bool {
    OWN_TEXTS.set(texts).is_ok()
}

/// The app's own words for `english`, if there are any. Only texts that name a way through the settings, or mean Glint
/// itself, can have some.
fn own_text(english: &str) -> Option<&'static str> {
    own_in(OWN_TEXTS.get()?, english)
}

fn own_in(texts: &[(&'static str, &'static str)], english: &str) -> Option<&'static str> {
    if !english.contains('→') && !OF_GLINT.contains(&english) {
        return None;
    }
    texts.iter().find(|(text, _)| *text == english).map(|(_, own)| *own)
}

/// `shown`, which is `english` or its translation, with the app's name in it.
pub(super) fn named<'a>(english: &str, shown: &'a str) -> &'a str {
    /// Each text that names the app, by its words with Glint in them. They are as many as the catalogs have.
    static NAMED: RwLock<Option<HashMap<&'static str, &'static str>>> = RwLock::new(None);
    let shown = own_text(english).filter(|_| shown == english).unwrap_or(shown);
    let Some(name) = NAME.get().filter(|name| **name != GLINT) else {
        return shown;
    };
    if !shown.contains(GLINT) || OF_GLINT.contains(&english) {
        return shown;
    }
    let kept = NAMED.read().unwrap_or_else(PoisonError::into_inner);
    if let Some(text) = kept.as_ref().and_then(|kept| kept.get(shown)) {
        return text;
    }
    drop(kept);
    let Cow::Owned(text) = renamed(shown, name) else {
        return shown;
    };
    let mut kept = NAMED.write().unwrap_or_else(PoisonError::into_inner);
    let kept = kept.get_or_insert_default();
    // Another thread may have come first.
    if !kept.contains_key(shown) {
        kept.insert(String::leak(shown.to_owned()), String::leak(text));
    }
    kept.get(shown).copied().unwrap_or(shown)
}

/// `text` with `name` for each "Glint" that is a word of its own, and in the case its language puts it in: English's
/// "Glint's", German's "Glints" and Polish's "Glinta".
fn renamed<'a>(text: &'a str, name: &str) -> Cow<'a, str> {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(GLINT) {
        let (before, from) = rest.split_at(at);
        let after = from.strip_prefix(GLINT).unwrap_or_default();
        out.push_str(before);
        let in_a_word = before.chars().next_back().is_some_and(char::is_alphanumeric);
        // The letters that belong to the word, and what they are with the other name.
        let word: usize = after
            .chars()
            .take_while(|letter| letter.is_alphanumeric())
            .map(char::len_utf8)
            .sum();
        let (ending, instead) = match after.get(..word) {
            Some("") => match ["'s", "’s"].iter().find(|own| ends_there(after, own)) {
                Some(own) if name.ends_with('s') => (own.len(), own.trim_end_matches('s')),
                _ => (0, ""),
            },
            Some("s") if name.ends_with('s') => (1, "'"),
            Some("s") => (1, "s"),
            Some("a") => (1, ""),
            _ => (usize::MAX, ""),
        };
        if in_a_word || ending == usize::MAX {
            out.push_str(GLINT);
            rest = after;
            continue;
        }
        out.push_str(name);
        out.push_str(instead);
        rest = after.get(ending..).unwrap_or_default();
    }
    if out.is_empty() {
        return Cow::Borrowed(text);
    }
    out.push_str(rest);
    Cow::Owned(out)
}

/// Whether `text` begins with `ending` and the word ends with it.
fn ends_there(text: &str, ending: &str) -> bool {
    text.strip_prefix(ending)
        .is_some_and(|after| !after.starts_with(char::is_alphanumeric))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_name_the_app() {
        for (glint, ours) in [
            ("Quit Glint", "Quit GFiles"),
            ("Glint", "GFiles"),
            ("“Glint” and Glint.", "“GFiles” and GFiles."),
            ("Set as Glint's wallpaper", "Set as GFiles' wallpaper"),
            ("Set as Glint’s wallpaper", "Set as GFiles’ wallpaper"),
            ("Glints Fenster", "GFiles' Fenster"),
            ("Das Glint-Fenster", "Das GFiles-Fenster"),
            ("okno Glinta", "okno GFiles"),
            ("Glint'in penceresi", "GFiles'in penceresi"),
            ("Glint\u{202f}: ouvrir", "GFiles\u{202f}: ouvrir"),
        ] {
            assert_eq!(renamed(glint, "GFiles"), ours);
        }
        assert_eq!(renamed("Glint's, Glints", "Prism"), "Prism's, Prisms");
    }

    #[test]
    fn an_app_names_its_own_pages() {
        let texts = [("Settings → Tools installs it.", "Settings → Advanced installs it.")];
        assert_eq!(own_in(&texts, texts[0].0), Some(texts[0].1));
        assert_eq!(own_in(&texts, "Settings → Other"), None);
        assert_eq!(own_in(&[("Tools", "Advanced")], "Tools"), None, "it names no way there");
        let of_glint = OF_GLINT[1];
        assert_eq!(own_in(&[(of_glint, "Ours can")], of_glint), Some("Ours can"));
    }

    #[test]
    fn other_words_stay() {
        for text in ["Glinting", "MyGlint", "glint.rafd.tech", "", "Nothing here"] {
            assert_eq!(renamed(text, "GFiles"), text);
        }
    }

    /// The name is a process's for good, so this is what a process without one has.
    #[test]
    fn without_an_app_name_nothing_changes() {
        assert_eq!(app_name(), "Glint");
        assert_eq!(
            super::super::translate(super::super::Language::En, "Quit Glint"),
            "Quit Glint"
        );
    }

    /// Every form the catalogs put the name in is one that [`renamed`] knows.
    #[test]
    fn no_catalog_keeps_glints_name() {
        use super::super::{Language, catalog};
        for language in [
            Language::ZhHans,
            Language::De,
            Language::Ar,
            Language::Ru,
            Language::Es,
            Language::Tr,
            Language::Pl,
            Language::PtBr,
            Language::He,
            Language::Fr,
            Language::It,
            Language::Vi,
        ] {
            for (english, text) in catalog(language) {
                for text in [english, text] {
                    let ours = renamed(text, "GFiles");
                    assert!(!ours.contains(GLINT), "{language:?}: {ours}");
                }
            }
        }
    }

    #[test]
    fn the_texts_about_glint_are_in_the_catalogs() {
        use super::super::{Language, catalog};
        for text in OF_GLINT {
            let known = catalog(Language::De).iter().any(|(english, _)| english == text);
            assert!(known, "{text}");
        }
    }
}
