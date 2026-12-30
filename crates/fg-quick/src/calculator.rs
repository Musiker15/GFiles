//! Sums typed into quick search: `12*4,5`, `15% von 80`, `3 GB in MB`. The library works them out; here is what counts as
//! a sum, and how a language writes one.

use fend_core::{Context, DecimalSeparatorStyle, Interrupt, evaluate_preview_with_interrupt};
use std::time::{Duration, Instant};

/// How long a sum may take. `9^9^9` would take the whole day.
const WITHIN: Duration = Duration::from_millis(250);
/// The longest text that is taken for a sum, and the longest result that is shown.
const LONGEST: usize = 200;
/// How many decimals a result has at most.
const MOST_DECIMALS: usize = 10;

/// What came of a sum.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Result {
    /// The result as it is copied: `54` or `1828,8 cm`.
    pub text: String,
    /// It is rounded.
    pub rounded: bool,
}

/// Words that the library knows by another one. Whole words count, in any case.
const WORDS: &[(&str, &str)] = &[
    ("von", "of"),
    ("nach", "to"),
    ("zu", "to"),
    ("als", "to"),
    ("mal", "*"),
    ("x", "*"),
    ("plus", "+"),
    ("minus", "-"),
    ("prozent", "%"),
    ("percent", "%"),
    ("wurzel", "sqrt"),
    ("zoll", "inch"),
    ("fuß", "feet"),
    ("meile", "mile"),
    ("meilen", "miles"),
    ("pfund", "pounds"),
    ("unze", "ounce"),
    ("unzen", "ounces"),
    ("sekunde", "second"),
    ("sekunden", "seconds"),
    ("minute", "minute"),
    ("minuten", "minutes"),
    ("stunde", "hour"),
    ("stunden", "hours"),
    ("tag", "day"),
    ("tage", "days"),
    ("tagen", "days"),
    ("woche", "week"),
    ("wochen", "weeks"),
    ("monat", "month"),
    ("monate", "months"),
    ("jahr", "year"),
    ("jahre", "years"),
];

/// What a sum can begin with other than a number.
const BEGINS: &[&str] = &[
    "sqrt", "cbrt", "sin", "cos", "tan", "asin", "acos", "atan", "ln", "log", "log2", "abs", "pi",
];

/// Works out `typed`, where a comma separates the decimals if `comma`, and a point otherwise. `None` for what is no sum, such
/// as a name or a date, or can't be worked out.
#[must_use]
pub fn work_out(typed: &str, comma: bool) -> Option<Result> {
    let typed = typed.trim().trim_end_matches('=').trim_end();
    if typed.len() > LONGEST || is_date(typed) {
        return None;
    }
    let (sum, said) = in_its_words(typed);
    let sum = with_percent(&with_points(&sum, comma)?);
    if !begins_like_one(&sum) || !has_something_to_do(&sum) {
        return None;
    }
    let mut context = Context::new();
    // It has no exchange rates, and needs none of the rest that would come from elsewhere.
    context.disable_rng();
    if comma {
        context.set_decimal_separator_style(DecimalSeparatorStyle::Comma);
    }
    let until = Until(Instant::now() + WITHIN);
    let ask = |sum: &str| {
        let result = evaluate_preview_with_interrupt(sum, &context, &until);
        let text = result.get_main_result().trim();
        let (text, rounded) = text.strip_prefix("approx. ").map_or((text, false), |text| (text, true));
        let is_one = !text.is_empty() && text.len() <= LONGEST && !text.contains('\n') && !text.contains("approx.");
        (is_one && text.contains(|c: char| c.is_ascii_digit())).then(|| (text.to_owned(), rounded))
    };
    let (mut text, mut rounded) = ask(&sum)?;
    if decimals_in(&text, comma) > MOST_DECIMALS {
        (text, _) = ask(&format!("({sum}) to {MOST_DECIMALS} dp"))?;
        rounded = true;
    }
    let same = |text: &str| text.split_whitespace().collect::<String>().to_lowercase();
    (same(&text) != same(&sum)).then(|| Result {
        text: in_own_words(&text, &said),
        rounded,
    })
}

/// How many digits come after the first decimal sign in `text`.
fn decimals_in(text: &str, comma: bool) -> usize {
    let after = text
        .split_once(if comma { ',' } else { '.' })
        .map_or("", |(_, after)| after);
    after.chars().take_while(char::is_ascii_digit).count()
}

/// `sum` with its numbers as the library reads them where a comma separates the decimals if `comma`: the other sign groups
/// the digits by three there, and where it can't it is meant as the decimal sign, as in a sum copied from elsewhere. `None` for
/// what is no number, such as `1.5.2026`.
fn with_points(sum: &str, comma: bool) -> Option<String> {
    let (decimal, group) = if comma { (',', '.') } else { ('.', ',') };
    let mut whole = String::with_capacity(sum.len());
    let mut rest = sum;
    while let Some(start) = rest.find(|c: char| c.is_ascii_digit() || c == '.' || c == ',') {
        let (before, from) = rest.split_at(start);
        whole.push_str(before);
        let end = from
            .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ','))
            .unwrap_or(from.len());
        let (number, after) = from.split_at(end);
        rest = after;
        let (front, back) = number.split_once(decimal).map_or((number, None), |(a, b)| (a, Some(b)));
        if back.is_some_and(|back| back.contains(['.', ','])) {
            return None;
        }
        let groups: Vec<&str> = front.split(group).collect();
        let is_grouped = groups.first().is_some_and(|first| (1..=3).contains(&first.len()))
            && groups.iter().skip(1).all(|group| group.len() == 3);
        match (&groups[..], back) {
            ([_], _) => whole.push_str(number),
            _ if is_grouped => {
                whole.push_str(&groups.concat());
                if let Some(back) = back {
                    whole.push(decimal);
                    whole.push_str(back);
                }
            }
            ([front, back], None) => {
                whole.push_str(front);
                whole.push(decimal);
                whole.push_str(back);
            }
            _ => return None,
        }
    }
    whole.push_str(rest);
    Some(whole)
}

/// `sum`, whose percent at the end belong to what is before them if they are added or taken off: `100 + 10%` is 110.
fn with_percent(sum: &str) -> String {
    let changed = || {
        let before = sum.trim_end().strip_suffix('%')?.trim_end();
        let at = before.rfind(['+', '-'])?;
        let (whole, percent) = before.split_at(at);
        let sign = percent.chars().next()?;
        let percent = percent.get(1..)?.trim();
        let is_number = !percent.is_empty() && percent.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | ','));
        let is_whole = whole
            .trim()
            .ends_with(|c: char| c.is_alphanumeric() || matches!(c, ')' | '%'))
            && whole.matches('(').count() == whole.matches(')').count();
        (is_number && is_whole).then(|| format!("({}) * (1 {sign} {percent}%)", whole.trim()))
    };
    changed().unwrap_or_else(|| sum.to_owned())
}

/// Ends the work once the time is over.
struct Until(Instant);

impl Interrupt for Until {
    fn should_interrupt(&self) -> bool {
        Instant::now() > self.0
    }
}

/// `typed` with the library's words and signs, and each word that was changed: the library's, then the one typed.
fn in_its_words(typed: &str) -> (String, Vec<(&'static str, String)>) {
    let mut sum = String::with_capacity(typed.len());
    let mut said = Vec::new();
    let mut word = String::new();
    let mut end = |word: &mut String, sum: &mut String| {
        let lower = word.to_lowercase();
        if let Some((_, to)) = WORDS.iter().find(|(from, _)| *from == lower) {
            sum.push_str(to);
            said.push((*to, std::mem::take(word)));
        } else {
            sum.push_str(word);
            word.clear();
        }
    };
    for sign in typed.chars() {
        if sign.is_alphanumeric() && !(word.is_empty() && sign.is_ascii_digit()) {
            word.push(sign);
            continue;
        }
        end(&mut word, &mut sum);
        sum.push(match sign {
            '×' | '·' | '⋅' => '*',
            '÷' => '/',
            '−' | '–' => '-',
            // What a number is grouped with in some languages.
            '\u{a0}' | '\u{202f}' => ' ',
            sign => sign,
        });
    }
    end(&mut word, &mut sum);
    // Without the spaces it is a time.
    (sum.replace(" : ", " / "), said)
}

/// A result with the words that were typed for its units.
fn in_own_words(text: &str, said: &[(&'static str, String)]) -> String {
    let words = text.split(' ').map(|word| {
        let own = said.iter().find(|(to, _)| *to == word);
        own.map_or(word, |(_, typed)| typed)
    });
    words.collect::<Vec<_>>().join(" ")
}

/// Whether `sum` begins as one does: with a number, a sign or a function.
fn begins_like_one(sum: &str) -> bool {
    let first = sum.chars().next();
    if first.is_some_and(|c| c.is_ascii_digit() || matches!(c, '(' | '-' | '+' | '.' | ',' | '√')) {
        return sum.contains(|c: char| c.is_ascii_digit());
    }
    let word: String = sum.chars().take_while(char::is_ascii_alphanumeric).collect();
    BEGINS.contains(&word.to_lowercase().as_str()) && sum.len() > word.len()
}

/// Whether there is something to work out: an operator after the first number, a function, or a conversion.
fn has_something_to_do(sum: &str) -> bool {
    let after = sum.trim_start_matches(['-', '+', ' ']);
    after.contains(['+', '-', '*', '/', '^', '%', '√', '!'])
        || after.starts_with(|c: char| c.is_ascii_alphabetic())
        || after
            .split_whitespace()
            .skip(1)
            .any(|word| ["to", "in", "as", "of"].contains(&word.to_lowercase().as_str()))
}

/// Whether `typed` is a date or a name made of numbers, such as `2026-12-30`, `30.12.2026`, `2024-05` or `12/2026`: files are
/// called that, and nobody wants to know what is left when they are subtracted.
fn is_date(typed: &str) -> bool {
    let parts: Vec<&str> = typed.split(['-', '.', '/', ':']).collect();
    let numbers = parts.len() > 1
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()));
    let has_zero = |part: &&str| part.len() > 1 && part.starts_with('0');
    let is_year = |part: &&str| part.len() == 4 && (part.starts_with("19") || part.starts_with("20"));
    numbers
        && !typed.contains(' ')
        && (parts.len() > 2
            || parts.iter().any(is_year)
            || parts.iter().skip(1).any(|part| has_zero(part) && !typed.contains('.')))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn german(typed: &str) -> Option<String> {
        work_out(typed, true).map(|result| result.text)
    }

    fn english(typed: &str) -> Option<String> {
        work_out(typed, false).map(|result| result.text)
    }

    #[test]
    fn sums_are_worked_out_as_the_language_writes_them() {
        for (typed, result) in [
            ("12*4,5", "54"),
            ("12 × 4,5 =", "54"),
            ("1,5+1,5", "3"),
            ("15% von 80", "12"),
            ("3 GB in MB", "3000 MB"),
            ("70 Zoll in cm", "177,8 cm"),
            ("2 Stunden in Minuten", "120 Minuten"),
            ("12*4.5", "54"),
            ("1.500,5*2", "3001"),
            ("1.500*2", "3000"),
            ("100+10%", "110"),
            ("(100+20)*2 - 25 %", "180"),
            ("10 : 4", "2,5"),
            ("100 GB in GiB", "93,1322574615 GiB"),
            ("(2+3)*4", "20"),
            ("Wurzel 16", "4"),
            ("3 mal 4", "12"),
            ("7/2", "3,5"),
        ] {
            assert_eq!(german(typed).as_deref(), Some(result), "{typed}");
        }
        for (typed, result) in [
            ("12*4.5", "54"),
            ("15% of 80", "12"),
            ("70 inch in cm", "177.8 cm"),
            ("sqrt(2)*sqrt(2)", "2"),
            ("7/2", "3.5"),
            ("2^10", "1024"),
            ("4,5*2", "9"),
            ("1,500*2", "3000"),
            ("1,500.5*2", "3001"),
            ("80 - 15%", "68"),
        ] {
            assert_eq!(english(typed).as_deref(), Some(result), "{typed}");
        }
    }

    #[test]
    fn a_rounded_result_says_so_and_is_copied_without_it() {
        let third = work_out("10/3", true).expect("a result");
        assert!(third.rounded && third.text.starts_with("3,33"), "{third:?}");
        assert!(work_out("100 GB in GiB", true).expect("a result").rounded);
        assert!(!work_out("10/4", true).expect("a result").rounded);
    }

    #[test]
    fn names_and_dates_are_no_sums() {
        for typed in [
            "",
            "report",
            "2024",
            "3,5",
            "3 mb",
            "2026-12-30",
            "2024-05",
            "30.12.2026",
            "12/2026",
            "01-02",
            "report 2+2",
            "e",
            "pi",
            "in",
            "(1)",
            "-5",
            "IMG_1234",
            "7 days to die",
            "2 fast 2 furious",
            "c++",
            r"C:\a-b",
            "1/0",
            "12*",
            "1 USD to EUR",
            "1.5.2026 + 3",
            "08:30",
            "1,2,3*2",
        ] {
            assert_eq!(german(typed), None, "{typed}");
            assert_eq!(english(typed), None, "{typed}");
        }
    }

    #[test]
    fn what_would_take_a_day_is_given_up_on() {
        let since = Instant::now();
        assert_eq!(english("9^9^9^9"), None);
        assert_eq!(english("100000!"), None);
        assert!(since.elapsed() < Duration::from_secs(10), "{:?}", since.elapsed());
    }
}
