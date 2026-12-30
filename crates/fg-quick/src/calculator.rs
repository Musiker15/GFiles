//! Sums typed into quick search: `12*4,5`, `15% von 80`, `3 GB in MB`. The library works them out; here is what counts as
//! a sum, and how a language writes one.

mod sum;

use fend_core::{Context, DecimalSeparatorStyle, Interrupt, evaluate_preview_with_interrupt};
use std::time::{Duration, Instant};

/// How long a sum may take. `9^9^9` would take the whole day.
const WITHIN: Duration = Duration::from_millis(250);
/// The longest text that is taken for a sum, and the longest result that is shown.
const LONGEST: usize = 200;
/// How many decimals a result has at most.
const MOST_DECIMALS: usize = 10;
/// How many digits one has that begins after them.
const DIGITS_OF_SMALL: usize = 6;

/// What came of a sum.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Result {
    /// The result as it is copied: `54` or `1828,8 cm`.
    pub text: String,
    /// It is rounded.
    pub rounded: bool,
}

/// Works out `typed`, where a comma separates the decimals if `comma`, and a point otherwise. `None` for what is no sum, such
/// as a name or a date, or can't be worked out.
#[must_use]
pub fn work_out(typed: &str, comma: bool) -> Option<Result> {
    let typed = typed.trim().trim_end_matches('=').trim_end();
    if typed.len() > LONGEST || is_date(typed) {
        return None;
    }
    let sum = sum::read(typed, comma)?;
    let mut context = Context::new();
    // It has no exchange rates, and needs none of the rest that would come from elsewhere.
    context.disable_rng();
    if comma {
        context.set_decimal_separator_style(DecimalSeparatorStyle::Comma);
    }
    let until = Until(Instant::now() + WITHIN);
    let ask = |asked: &str| {
        let result = evaluate_preview_with_interrupt(asked, &context, &until);
        let text = result.get_main_result().trim();
        let (text, rounded) = text.strip_prefix("approx. ").map_or((text, false), |text| (text, true));
        let is_one = !text.is_empty() && text.len() <= LONGEST && !text.contains('\n') && !text.contains("approx.");
        let has_digit = text.contains(|c: char| c.is_ascii_digit());
        (is_one && (has_digit || sum.in_letters)).then(|| (text.to_owned(), rounded))
    };
    let (mut text, mut rounded) = ask(&sum.text)?;
    if decimals_in(&text, comma) > MOST_DECIMALS {
        (text, _) = ask(&format!("({}) to {MOST_DECIMALS} dp", sum.text))?;
        rounded = true;
    }
    // So small that nothing is left of it.
    if rounded && !text.contains(|c| ('1'..='9').contains(&c)) {
        (text, _) = ask(&format!("({}) to {DIGITS_OF_SMALL} sf", sum.text))?;
    }
    if sum.has_own_words {
        text = sum::in_own_words(&text);
    }
    let same = |text: &str| text.split_whitespace().collect::<String>().to_lowercase();
    (same(&text) != same(typed)).then_some(Result { text, rounded })
}

/// How many digits come after the first decimal sign in `text`.
fn decimals_in(text: &str, comma: bool) -> usize {
    let after = text
        .split_once(if comma { ',' } else { '.' })
        .map_or("", |(_, after)| after);
    after.chars().take_while(char::is_ascii_digit).count()
}

/// Ends the work once the time is over.
struct Until(Instant);

impl Interrupt for Until {
    fn should_interrupt(&self) -> bool {
        Instant::now() > self.0
    }
}

/// Whether `typed` is a date, such as `2026-12-30`, `30/12/2026`, `2024-05` or `12/2026`: files are called that, and nobody
/// wants to know what is left when they are subtracted. One with points between is no number anyway.
fn is_date(typed: &str) -> bool {
    ['-', '/'].iter().any(|between| {
        let parts: Vec<&str> = typed.split(*between).collect();
        let is_number = |part: &&str| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit());
        let up_to =
            |part: &str, most| part.len() <= 2 && part.parse().is_ok_and(|number: u8| (1..=most).contains(&number));
        let is_year = |part: &str| part.len() == 4 && (part.starts_with("19") || part.starts_with("20"));
        let is_day =
            |one: &str, other: &str| up_to(one, 31) && up_to(other, 31) && (up_to(one, 12) || up_to(other, 12));
        let has_zero = parts.iter().any(|part| part.starts_with('0'));
        parts.iter().all(is_number)
            && match parts[..] {
                [year, month] if is_year(year) => month.len() == 2 && up_to(month, 12),
                [month, year] if is_year(year) => up_to(month, 12),
                [one, other] => has_zero && is_day(one, other),
                [year, one, other] if is_year(year) => is_day(one, other),
                [one, other, year] => is_day(one, other) && (is_year(year) || has_zero && year.len() == 2),
                _ => false,
            }
    })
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
    fn a_quantity_stays_whole_where_it_is_divided_by() {
        for (typed, result) in [
            ("100 km / 2 h", "50 km / h"),
            ("8 l / 100 km", "0,08 l / km"),
            ("100 km/h * 2 h", "200 km"),
            ("100 km/h * 30 Minuten in km", "50 km"),
            ("12 m^2 / 3 m", "4 m"),
            ("6 m² / 2", "3 m^2"),
            ("1 h 30 min in min", "90 mins"),
            ("20/2(2+3)", "50"),
            ("2^-1", "0,5"),
            ("2^3^2", "512"),
            ("-2^2", "-4"),
            ("3 * -2", "-6"),
            ("10 % 3", "1"),
        ] {
            assert_eq!(german(typed).as_deref(), Some(result), "{typed}");
        }
    }

    #[test]
    fn percent_are_hundredths_and_of_what_is_before_them_when_added() {
        for (typed, result) in [
            ("200/5%", "4000"),
            ("200/(5%)", "4000"),
            ("1/50%", "2"),
            ("200*5%", "10"),
            ("(100+10%)*2", "220"),
            ("(100+10%)", "110"),
            ("100+10%+5", "115"),
            ("1000-10%-10%", "810"),
            ("100+(10%)", "110"),
            ("50+50+10%", "110"),
            ("2*50+10%", "110"),
            ("100+10%*2", "100,2"),
            ("1e-5%*1", "0,0000001"),
            ("15 Prozent von 80", "12"),
            ("100 km - 10%", "90 km"),
        ] {
            assert_eq!(german(typed).as_deref(), Some(result), "{typed}");
        }
    }

    #[test]
    fn a_sign_after_a_zero_is_the_decimal_one() {
        for (typed, result) in [("0.125*8", "1"), ("0.500*3", "1,5"), ("1.500-200", "1300")] {
            assert_eq!(german(typed).as_deref(), Some(result), "{typed}");
        }
        for (typed, result) in [("0,125*8", "1"), ("0,500*3", "1.5"), ("10,125*8", "81000")] {
            assert_eq!(english(typed).as_deref(), Some(result), "{typed}");
        }
    }

    #[test]
    fn units_are_what_people_mean_by_them() {
        for (typed, result) in [
            ("180 Grad in rad", "3,1415926536 rad"),
            ("sin(90 Grad)", "1"),
            ("20 Grad Celsius in Fahrenheit", "68 °F"),
            ("20 °C in °F", "68 °F"),
            ("-5 °C in °F", "23 °F"),
            ("1000 mb in gb", "1 GB"),
            ("8 mb + 1 mb in MB", "9 MB"),
            ("2 tb in GB", "2000 GB"),
            ("1 gib in mib", "1024 MiB"),
            ("60 Minuten in Stunden", "1 Stunde"),
            ("Wurzel aus 16", "4"),
            ("255 in hex", "ff"),
        ] {
            assert_eq!(german(typed).as_deref(), Some(result), "{typed}");
        }
        for typed in ["3 zu 1", "10-k", "2 Pfund in kg"] {
            assert_eq!(german(typed), None, "{typed}");
        }
    }

    #[test]
    fn a_small_result_isnt_zero() {
        for (typed, result) in [
            ("1 nm in km", "0,000000000001 km"),
            ("1 byte in TB", "0,000000000001 TB"),
            ("1/3000000000000", "0,000000000000333333"),
            ("5-5", "0"),
            ("sin(pi)", "0"),
        ] {
            assert_eq!(german(typed).as_deref(), Some(result), "{typed}");
        }
    }

    #[test]
    fn sums_that_only_look_like_dates_are_worked_out() {
        for (typed, result) in [
            ("12.5-2", "10.5"),
            ("7.5/2.5", "3"),
            ("119/1.19", "100"),
            ("2000/4", "500"),
            ("2000-500", "1500"),
            ("100/5/2", "10"),
            ("100-20-30", "50"),
            ("3x4", "12"),
            ("1920x1080", "2073600"),
        ] {
            assert_eq!(english(typed).as_deref(), Some(result), "{typed}");
        }
    }

    #[test]
    fn what_goes_too_deep_is_no_sum() {
        for deep in ["(", "-", "√", "2^", "sin ", "1+1%+(", "1+("] {
            for (times, ends) in [(200 / deep.len(), ""), (99 / deep.len(), ")")] {
                let typed = format!("{}1+1{}", deep.repeat(times), ends.repeat(times));
                // On no more room than a thread of the app's has.
                let small = std::thread::Builder::new().stack_size(1 << 20);
                let worked = small.spawn(move || {
                    english(&typed);
                });
                worked.expect("a thread").join().expect("no end of the test");
            }
        }
        let long = format!("{}1", "1+1%+".repeat(30));
        assert!(english(&long).is_none_or(|text| !text.is_empty()));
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
