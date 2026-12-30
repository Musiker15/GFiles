//! How well a name fits what was typed, and which names come first.

use std::cmp::Ordering;
use std::path::Path;

/// How a name fits. The less, the better.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Fit {
    /// It is what was typed.
    Whole,
    /// It starts with it.
    Start,
    /// Its words start with those typed.
    Words,
    /// They are in it.
    Within,
    /// They are only in what else it is found by.
    Also,
}

/// What was typed, ready to be looked for.
#[derive(Clone, Debug)]
pub struct Typed {
    whole: String,
    words: Vec<String>,
}

impl Typed {
    /// `None` for what looks for files alone: a filter (`ext:pdf`), a path, a pattern, or a single letter.
    #[must_use]
    pub fn new(text: &str) -> Option<Self> {
        let whole = text.trim().to_lowercase();
        let is_for_files = whole.contains([':', '\\', '/', '*', '?', '"']);
        // A single sign of Chinese is a word, a single letter is the first of too many.
        let is_short = whole.chars().count() < 2 && whole.is_ascii();
        (!is_for_files && !is_short).then(|| Self {
            words: whole.split_whitespace().map(str::to_owned).collect(),
            whole,
        })
    }

    /// How `name` fits, which is in lower case, as is `also`, other words that it is found by.
    #[must_use]
    pub fn fit(&self, name: &str, also: &str) -> Option<Fit> {
        if name == self.whole {
            return Some(Fit::Whole);
        }
        if name.starts_with(&self.whole) {
            return Some(Fit::Start);
        }
        let mut worst = Fit::Words;
        for word in &self.words {
            // In the middle of a word, a short one is in nearly every name.
            let is_long = word.chars().count() > 2 || !word.is_ascii();
            let fit = if starts_a_word(name, word) {
                Fit::Words
            } else if is_long && name.contains(word.as_str()) {
                Fit::Within
            } else if is_long && starts_a_word(also, word) {
                Fit::Also
            } else {
                return None;
            };
            worst = worst.max(fit);
        }
        Some(worst)
    }
}

/// The words that a program is found by beside its name: what its file is called (`winword`), and for one of the Store what its
/// maker calls it in its `id`, which is English everywhere: `Microsoft.WindowsCalculator_8wekyb3d8bbwe` has "Windows
/// Calculator".
#[must_use]
pub fn words_in(id: &str, file: Option<&Path>) -> String {
    if let Some(file) = file {
        let stem = file.file_stem().and_then(|stem| stem.to_str());
        return stem.unwrap_or_default().to_owned();
    }
    // The maker comes first, and would be in all of its programs.
    let Some((_, name)) = id.split('_').next().unwrap_or_default().split_once('.') else {
        return String::new();
    };
    let mut words = String::new();
    let mut before = ' ';
    for sign in name.chars() {
        if sign.is_uppercase() && before.is_lowercase() {
            words.push(' ');
        }
        words.push(if sign == '.' { ' ' } else { sign });
        before = sign;
    }
    words
}

fn starts_a_word(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(at, _)| {
        let before = text.get(..at).and_then(|before| before.chars().next_back());
        before.is_none_or(|c| !c.is_alphanumeric())
    })
}

/// Which of two that fit comes first: the one that is what was typed, then the one started more (`used`), then the one that
/// fits better, then the one with the shorter name.
#[must_use]
pub fn order(a: (Fit, f64, &str), b: (Fit, f64, &str)) -> Ordering {
    let is_other = |fit: Fit| fit != Fit::Whole;
    (is_other(a.0).cmp(&is_other(b.0)))
        .then_with(|| b.1.total_cmp(&a.1))
        .then_with(|| a.0.cmp(&b.0))
        .then_with(|| a.2.chars().count().cmp(&b.2.chars().count()))
        .then_with(|| a.2.cmp(b.2))
}

/// The best `most` of `all` for `typed`. `of` gives each one's name and other words, in lower case, and `used` how much one
/// is used, of those that fit.
pub fn best<'a, T>(
    typed: &Typed,
    all: &'a [T],
    most: usize,
    of: impl Fn(&'a T) -> (&'a str, &'a str),
    used: impl Fn(&'a T) -> f64,
) -> Vec<&'a T> {
    let mut fits: Vec<(Fit, f64, &str, &T)> = all
        .iter()
        .filter_map(|one| {
            let (name, also) = of(one);
            Some((typed.fit(name, also)?, used(one), name, one))
        })
        .collect();
    fits.sort_by(|a, b| order((a.0, a.1, a.2), (b.0, b.1, b.2)));
    fits.into_iter().take(most).map(|(_, _, _, one)| one).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(typed: &str, names: &[(&str, &str, f64)]) -> Vec<String> {
        let typed = Typed::new(typed).expect("something to look for");
        let all: Vec<(String, &str, f64)> = names
            .iter()
            .map(|&(n, also, used)| (n.to_lowercase(), also, used))
            .collect();
        best(&typed, &all, 3, |one| (&one.0, one.1), |one| one.2)
            .into_iter()
            .map(|one| one.0.clone())
            .collect()
    }

    #[test]
    fn the_better_fit_comes_first_unless_another_is_used() {
        let names = [
            ("Paint 3D", "", 0.),
            ("My Paint", "", 0.),
            ("Paint", "", 0.),
            ("Repainter", "", 0.),
        ];
        assert_eq!(found("paint", &names), ["paint", "paint 3d", "my paint"]);
        let used = [("Paint 3D", "", 0.), ("Repainter", "", 4.), ("Paint", "", 0.)];
        assert_eq!(found("paint", &used), ["paint", "repainter", "paint 3d"]);
        assert_eq!(
            found("pa", &used),
            ["paint", "paint 3d"],
            "two letters aren't looked for in a word"
        );
    }

    #[test]
    fn every_word_has_to_be_there() {
        let names = [
            ("Visual Studio Code", "", 0.),
            ("Visual Studio 2026", "", 0.),
            ("Bluetooth", "wireless headphones", 0.),
        ];
        assert_eq!(found("vis cod", &names), ["visual studio code"]);
        assert_eq!(found("headph", &names), ["bluetooth"]);
        assert_eq!(found("phones", &names), [""; 0], "other words count from their start");
        assert_eq!(found("blue wire", &names), ["bluetooth"]);
    }

    #[test]
    fn a_program_has_the_words_of_its_file_or_its_maker() {
        let file = Path::new(r"C:\Office\WINWORD.EXE");
        assert_eq!(words_in("Microsoft.Office.WINWORD.EXE.15", Some(file)), "WINWORD");
        assert_eq!(
            words_in("Microsoft.WindowsCalculator_8wekyb3d8bbwe", None),
            "Windows Calculator"
        );
        assert_eq!(words_in("Maker.MSPaint.Beta_1", None), "MSPaint Beta");
        assert_eq!(words_in("Chrome", None), "");
    }

    #[test]
    fn what_is_for_files_finds_nothing_else() {
        for text in ["ext:pdf", r"C:\Users", "*.txt", "a", " ", "src/lib"] {
            assert!(Typed::new(text).is_none(), "{text}");
        }
        assert!(Typed::new("画").is_some());
    }
}
