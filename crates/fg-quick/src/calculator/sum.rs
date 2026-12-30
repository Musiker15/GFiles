//! What was typed, taken apart as a sum and written again for the library, which reads some of it in ways that nobody means:
//! `100 km / 2 h` as so many km times h, and `200 / 5%` as so many percent.

use std::iter::{once, repeat_n};

/// How deep a sum may go: the library works one out on the thread's stack, and there is little of that.
const DEEPEST: usize = 20;
/// The most digits in the exponent of a number, `1e-12`.
const LONGEST_EXPONENT: usize = 2;

/// Units and functions that the library knows by another word. Whole words count, in any case. What it says in a result is said
/// with the first one here.
const WORDS: &[(&str, &str)] = &[
    ("Wurzel", "sqrt"),
    ("Zoll", "inch"),
    ("Fuß", "feet"),
    ("Meile", "mile"),
    ("Meilen", "miles"),
    ("Unze", "ounce"),
    ("Unzen", "ounces"),
    ("Sekunde", "second"),
    ("Sekunden", "seconds"),
    ("Minute", "minute"),
    ("Minuten", "minutes"),
    ("Stunde", "hour"),
    ("Stunden", "hours"),
    ("Tag", "day"),
    ("Tage", "days"),
    ("Tagen", "days"),
    ("Woche", "week"),
    ("Wochen", "weeks"),
    ("Monat", "month"),
    ("Monate", "months"),
    ("Jahr", "year"),
    ("Jahre", "years"),
    ("Grad", "°"),
];
/// As people write them who mean bytes. To the library an `m` is a thousandth and a `b` a bit.
const BYTES: &[(&str, &str)] = &[
    ("kb", "kB"),
    ("mb", "MB"),
    ("gb", "GB"),
    ("tb", "TB"),
    ("pb", "PB"),
    ("kib", "KiB"),
    ("mib", "MiB"),
    ("gib", "GiB"),
    ("tib", "TiB"),
];
/// Functions, all of one number.
const FUNCTIONS: &[&str] = &[
    "sqrt", "cbrt", "sin", "cos", "tan", "asin", "acos", "atan", "sinh", "cosh", "tanh", "ln", "log", "log2", "log10",
    "abs",
];
/// Numbers that have a name.
const NAMED: &[&str] = &["pi", "π", "tau", "e"];

/// A sum as the library is asked for it.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Sum {
    pub(super) text: String,
    /// The result is to be written in another way, `255 in hex`, and can be without a digit.
    pub(super) in_letters: bool,
    /// It has words that the library knows by others.
    pub(super) has_own_words: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Token {
    /// As the library reads it.
    Number(String),
    Word(String),
    Sign(char),
    /// Of what, `15% of 80`.
    Of,
    /// Into what: `to`, `in`.
    To(String),
}

/// Reads `typed`, where a comma separates the decimals if `comma`. `None` for what is no sum.
pub(super) fn read(typed: &str, comma: bool) -> Option<Sum> {
    let (tokens, has_own_words) = tokens(typed, comma)?;
    let begins = match tokens.first()? {
        Token::Number(_) | Token::Sign('(' | '-' | '+' | '√') => true,
        Token::Word(word) => is_function(word) || word == "pi" || word == "π",
        Token::Sign(_) | Token::Of | Token::To(_) => false,
    };
    let (sum, target) = match conversion(&tokens) {
        Some(at) => (tokens.get(..at)?, Some(tokens.get(at + 1..)?)),
        None => (&tokens[..], None),
    };
    let mut reader = Reader {
        tokens: sum,
        at: 0,
        depth: 0,
        works: target.is_some(),
    };
    let Written { mut text, .. } = reader.sum()?;
    if !begins || reader.at < sum.len() || !reader.works {
        return None;
    }
    let mut in_letters = false;
    if let Some(target) = target {
        let unit = unit_of(target)?;
        in_letters = ["hex", "hexadecimal"].contains(&unit.as_str());
        text = format!("({text}) to {unit}");
    }
    Some(Sum {
        text,
        in_letters,
        has_own_words,
    })
}

/// `text`, a result, with the words of someone who typed some of [`WORDS`].
pub(super) fn in_own_words(text: &str) -> String {
    let words = text.split(' ').map(|word| {
        let own = WORDS.iter().find(|(own, to)| *to == word && *own != "Grad");
        own.map_or(word, |(own, _)| own)
    });
    words.collect::<Vec<_>>().join(" ")
}

fn is_function(word: &str) -> bool {
    FUNCTIONS.contains(&word)
}

/// Where the word is that says into what the result is converted: the last one outside of all parentheses that has
/// something after it. `in` is a unit too.
fn conversion(tokens: &[Token]) -> Option<usize> {
    let mut depth = 0_usize;
    let mut found = None;
    for (at, token) in tokens.iter().enumerate() {
        match token {
            Token::Sign('(') => depth += 1,
            Token::Sign(')') => depth = depth.saturating_sub(1),
            Token::To(_) if depth == 0 && at > 0 && at + 1 < tokens.len() => found = Some(at),
            _ => {}
        }
    }
    found
}

/// The unit that `tokens` are, all of them: `km/h`, or `2 dp`.
fn unit_of(tokens: &[Token]) -> Option<String> {
    let mut text = String::new();
    let mut before: Option<&Token> = None;
    for token in tokens {
        match token {
            Token::Word(word) if !is_function(word) => push_word(&mut text, word),
            // What is called like the word before it: inches.
            Token::To(word) if word == "in" => push_word(&mut text, word),
            Token::Number(number) if before.is_none_or(|before| *before == Token::Sign('^')) => text.push_str(number),
            Token::Sign(sign @ ('/' | '^' | '*')) if before.is_some() => text.push(*sign),
            _ => return None,
        }
        before = Some(token);
    }
    // A number alone is none.
    text.contains(|c: char| c.is_alphabetic() || matches!(c, '°' | '\'' | '"'))
        .then_some(text)
}

fn push_word(text: &mut String, word: &str) {
    let is_sign = word.starts_with(['\'', '"', '°']);
    if !text.is_empty() && !text.ends_with(['/', '^', '*', ' ']) && !is_sign {
        text.push(' ');
    }
    text.push_str(word);
}

/// `typed` in its pieces, and whether some of its words are among [`WORDS`].
fn tokens(typed: &str, comma: bool) -> Option<(Vec<Token>, bool)> {
    let mut found: Vec<Token> = Vec::new();
    let mut has_own_words = false;
    let is_number = |c: char| c.is_ascii_digit() || matches!(c, '.' | ',');
    // Without the spaces it is a time.
    let typed = typed.replace(" : ", " / ");
    let mut rest = typed.as_str();
    while let Some(first) = rest.chars().next() {
        if is_number(first) {
            let end = rest.find(|c| !is_number(c)).unwrap_or(rest.len());
            let (number, after) = rest.split_at(end);
            let mut number = number_of(number, comma)?;
            rest = after;
            if let Some(length) = exponent(rest)? {
                let (exponent, after) = rest.split_at(length);
                number.push_str(exponent);
                rest = after;
            }
            found.push(Token::Number(number));
            // `3x4`. With a zero before it, it would be a hexadecimal number.
            if let Some(after) = rest
                .strip_prefix(['x', 'X'])
                .filter(|after| after.starts_with(is_number))
            {
                found.push(Token::Sign('*'));
                rest = after;
            }
            continue;
        }
        if first.is_alphabetic() || first == 'µ' {
            let end = rest
                .find(|c: char| !c.is_alphanumeric() || matches!(c, '²' | '³'))
                .unwrap_or(rest.len());
            let (word, after) = rest.split_at(end);
            rest = after;
            let (token, is_own) = token_of(word);
            has_own_words |= is_own;
            push_joined(&mut found, token);
            continue;
        }
        rest = rest.get(first.len_utf8()..)?;
        match first {
            _ if first.is_whitespace() => {}
            '×' | '·' | '⋅' => found.push(Token::Sign('*')),
            '÷' => found.push(Token::Sign('/')),
            '−' | '–' => found.push(Token::Sign('-')),
            '²' => found.extend([Token::Sign('^'), Token::Number("2".into())]),
            '³' => found.extend([Token::Sign('^'), Token::Number("3".into())]),
            '+' | '-' | '*' | '/' | '^' | '%' | '!' | '(' | ')' | '√' => found.push(Token::Sign(first)),
            '°' | '\'' | '"' => found.push(Token::Word(first.into())),
            _ => return None,
        }
    }
    Some((found, has_own_words))
}

/// Adds `token`. A degree and its scale are one unit.
fn push_joined(found: &mut Vec<Token>, token: Token) {
    let scale = match &token {
        Token::Word(word) => match word.to_lowercase().as_str() {
            "c" | "celsius" => Some("°C"),
            "f" | "fahrenheit" => Some("°F"),
            _ => None,
        },
        _ => None,
    };
    let degree = Token::Word("°".into());
    match scale {
        Some(scale) if found.last() == Some(&degree) => {
            found.pop();
            found.push(Token::Word(scale.into()));
        }
        _ => {
            let is_whole = matches!(&token, Token::Word(word) if word.len() > 1);
            found.push(match scale.filter(|_| is_whole) {
                Some(scale) => Token::Word(scale.into()),
                None => token,
            });
        }
    }
}

/// What `word` is, and whether it is one of [`WORDS`].
fn token_of(word: &str) -> (Token, bool) {
    let lower = word.to_lowercase();
    let token = match lower.as_str() {
        "von" | "of" => Token::Of,
        "nach" | "zu" | "als" | "to" | "as" => Token::To("to".into()),
        "in" => Token::To("in".into()),
        "mal" | "x" => Token::Sign('*'),
        "plus" => Token::Sign('+'),
        "minus" => Token::Sign('-'),
        "prozent" | "percent" => Token::Sign('%'),
        _ => {
            if let Some((_, to)) = WORDS.iter().find(|(own, _)| own.to_lowercase() == lower) {
                return (Token::Word((*to).into()), true);
            }
            let bytes = BYTES.iter().find(|(small, _)| *small == word);
            let is_lower = is_function(&lower) || NAMED.contains(&lower.as_str());
            Token::Word(match bytes {
                Some((_, unit)) => (*unit).into(),
                None if is_lower => lower,
                None => word.into(),
            })
        }
    };
    (token, false)
}

/// The number written as `text`, as the library reads it: the other sign than the decimal one groups the digits by three, and
/// where it can't it is meant as the decimal one, as in a sum copied from elsewhere. `None` for what is no number, such as
/// `1.5.2026`.
fn number_of(text: &str, comma: bool) -> Option<String> {
    let (decimal, group) = if comma { (',', '.') } else { ('.', ',') };
    let (front, back) = match text.split_once(decimal) {
        Some((front, back)) => (front, Some(back)),
        None => (text, None),
    };
    if text.ends_with(['.', ',']) || back.is_some_and(|back| back.contains(['.', ','])) {
        return None;
    }
    let groups: Vec<&str> = front.split(group).collect();
    let is_grouped = groups
        .first()
        .is_some_and(|first| (1..=3).contains(&first.len()) && !first.starts_with('0'))
        && groups.iter().skip(1).all(|group| group.len() == 3);
    let (whole, back) = match (&groups[..], back) {
        ([whole], back) => ((*whole).to_owned(), back),
        _ if is_grouped => (groups.concat(), back),
        ([whole, back], None) => ((*whole).to_owned(), Some(*back)),
        _ => return None,
    };
    let whole = if whole.is_empty() { "0" } else { whole.as_str() };
    Some(back.map_or_else(|| whole.to_owned(), |back| format!("{whole}{decimal}{back}")))
}

/// How long the exponent is that `rest` begins with, after a number. `None` when it has more digits than anyone needs.
#[expect(
    clippy::option_option,
    reason = "whether there is one, and whether it is a number at all"
)]
fn exponent(rest: &str) -> Option<Option<usize>> {
    let Some(after) = rest.strip_prefix(['e', 'E']) else {
        return Some(None);
    };
    let digits = after.strip_prefix(['-', '+']).unwrap_or(after);
    let count = digits.chars().take_while(char::is_ascii_digit).count();
    let goes_on = digits.chars().nth(count).is_some_and(char::is_alphanumeric);
    if count == 0 || goes_on {
        return Some(None);
    }
    (count <= LONGEST_EXPONENT).then_some(Some(rest.len() - digits.len() + count))
}

/// A part of a sum, written for the library.
struct Written {
    text: String,
    /// It is so many percent: the number of them.
    percent: Option<String>,
    /// It has a `+` or a `-` that isn't in parentheses.
    is_open: bool,
}

impl From<String> for Written {
    fn from(text: String) -> Self {
        Self {
            text,
            percent: None,
            is_open: false,
        }
    }
}

struct Reader<'a> {
    tokens: &'a [Token],
    at: usize,
    depth: usize,
    /// There is something to work out.
    works: bool,
}

impl Reader<'_> {
    fn next(&self) -> Option<&Token> {
        self.tokens.get(self.at)
    }

    /// Goes on if `sign` is next.
    fn takes(&mut self, sign: char) -> bool {
        let is_next = self.next() == Some(&Token::Sign(sign));
        self.at += usize::from(is_next);
        is_next
    }

    /// Reads by `read` what is a level deeper.
    fn deeper<T>(&mut self, read: impl FnOnce(&mut Self) -> Option<T>) -> Option<T> {
        if self.depth == DEEPEST {
            return None;
        }
        self.depth += 1;
        let read = read(self);
        self.depth -= 1;
        read
    }

    /// What is added up and taken off, from left to right. A percentage is one of what is before it.
    fn sum(&mut self) -> Option<Written> {
        let mut whole = self.product()?;
        // Each percentage after something that was added puts it into parentheses.
        let mut nested = 0;
        loop {
            let sign = if self.takes('+') {
                '+'
            } else if self.takes('-') {
                '-'
            } else {
                return Some(whole);
            };
            self.works = true;
            let next = self.product()?;
            whole = if let Some(percent) = next.percent {
                let before = if whole.is_open {
                    nested += 1;
                    format!("({})", whole.text)
                } else {
                    whole.text
                };
                if nested > DEEPEST {
                    return None;
                }
                format!("{before} * (1 {sign} {percent}/100)").into()
            } else {
                Written {
                    text: format!("{} {sign} {}", whole.text, next.text),
                    percent: None,
                    is_open: true,
                }
            };
        }
    }

    fn product(&mut self) -> Option<Written> {
        let mut whole = self.factor()?;
        loop {
            let sign = match self.next() {
                Some(Token::Sign('*')) => "*",
                Some(Token::Sign('/')) => "/",
                // What is left of a division.
                Some(Token::Sign('%')) => "mod",
                Some(Token::Of) if whole.percent.is_some() => "*",
                // `2(3 + 4)`
                Some(Token::Sign('(' | '√')) => "",
                Some(Token::Word(word)) if is_function(word) => "",
                _ => return Some(whole),
            };
            self.at += usize::from(!sign.is_empty());
            self.works = true;
            let next = self.factor()?;
            let sign = if sign.is_empty() { "*" } else { sign };
            whole = format!("{} {sign} {}", whole.text, next.text).into();
        }
    }

    fn factor(&mut self) -> Option<Written> {
        if self.takes('+') {
            return self.deeper(Self::factor);
        }
        if self.takes('-') {
            let of = self.deeper(Self::factor)?;
            let percent = of.percent.map(|percent| format!("(-{percent})"));
            let text = match of.text.strip_prefix('(') {
                // A number with a unit is one below zero, as a temperature.
                Some(inner) if inner.starts_with(|c: char| c.is_ascii_digit()) => format!("(-{inner}"),
                _ => format!("(-{})", of.text),
            };
            return Some(Written { percent, ..text.into() });
        }
        let base = self.whole()?;
        if !self.takes('^') {
            return Some(base);
        }
        self.works = true;
        let exponent = self.deeper(Self::factor)?;
        Some(format!("({}^{})", base.text, exponent.text).into())
    }

    /// A number with its unit, one with a name, a function's, or what is in parentheses, and the signs after it.
    fn whole(&mut self) -> Option<Written> {
        let mut whole: Written = match self.next()?.clone() {
            Token::Number(number) => {
                self.at += 1;
                self.quantity(number).into()
            }
            Token::Word(word) if is_function(&word) => {
                self.at += 1;
                self.works = true;
                // `Wurzel aus 16`
                if matches!(self.next(), Some(Token::Of)) || self.next() == Some(&Token::Word("aus".into())) {
                    self.at += 1;
                }
                let of = self.deeper(Self::factor)?;
                format!("{word}({})", of.text).into()
            }
            Token::Word(word) if NAMED.contains(&word.as_str()) => {
                self.at += 1;
                word.into()
            }
            Token::Sign('√') => {
                self.at += 1;
                self.works = true;
                let of = self.deeper(Self::factor)?;
                format!("sqrt({})", of.text).into()
            }
            Token::Sign('(') => {
                self.at += 1;
                let inner = self.deeper(Self::sum)?;
                // The last ones can be left out while it is typed.
                if !self.takes(')') && self.next().is_some() {
                    return None;
                }
                let unit = self.unit();
                let text = format!("({})", inner.text);
                Written {
                    percent: inner.percent.filter(|_| unit.is_empty()),
                    ..if unit.is_empty() {
                        text
                    } else {
                        format!("({text} {unit})")
                    }
                    .into()
                }
            }
            _ => return None,
        };
        while self.takes('!') {
            self.works = true;
            whole = format!("({}!)", whole.text).into();
        }
        if self.is_percent() {
            self.at += 1;
            whole = Written {
                text: format!("({}/100)", whole.text),
                percent: Some(whole.text),
                is_open: false,
            };
        }
        Some(whole)
    }

    /// Whether a sign for percent is next, and not the one between two numbers.
    fn is_percent(&self) -> bool {
        let after = self.tokens.get(self.at + 1);
        self.next() == Some(&Token::Sign('%'))
            && !matches!(after, Some(Token::Number(_) | Token::Word(_) | Token::Sign('(' | '√')))
    }

    /// `number` with the unit after it. More of them can follow, `1 h 30 min`.
    fn quantity(&mut self, number: String) -> String {
        let mut text = number;
        let mut unit = self.unit();
        if unit.is_empty() {
            return text;
        }
        loop {
            push_word(&mut text, &unit);
            let Some(Token::Number(number)) = self.next().cloned() else {
                break;
            };
            self.at += 1;
            unit = self.unit();
            text.extend(once(" ").chain(once(number.as_str())));
            if unit.is_empty() {
                break;
            }
        }
        format!("({text})")
    }

    /// The unit that is next, empty where there is none: `km/h`, `m^2`.
    fn unit(&mut self) -> String {
        let mut unit = String::new();
        loop {
            let slash = usize::from(self.next() == Some(&Token::Sign('/')) && !unit.is_empty());
            let word = match self.tokens.get(self.at + slash) {
                Some(Token::Word(word)) if !is_function(word) && !NAMED.contains(&word.as_str()) => word,
                // Inches, where nothing else can be meant.
                Some(Token::To(word)) if word == "in" && unit.is_empty() => word,
                _ => return unit,
            };
            unit.extend(repeat_n('/', slash));
            push_word(&mut unit, word);
            self.at += slash + 1;
            if self.next() == Some(&Token::Sign('^')) {
                let minus = usize::from(self.tokens.get(self.at + 1) == Some(&Token::Sign('-')));
                let Some(Token::Number(power)) = self.tokens.get(self.at + 1 + minus) else {
                    return unit;
                };
                unit.push('^');
                unit.extend(repeat_n('-', minus));
                unit.push_str(power);
                self.at += minus + 2;
            }
        }
    }
}
