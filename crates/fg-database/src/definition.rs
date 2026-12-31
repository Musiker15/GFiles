//! The SQL a table is made with, taken apart as far as one column in it can be written anew. Everything else in it stays as someone
//! wrote it: rules, comments, and words of a newer `SQLite`.

use crate::catalog::keeps_text;
use crate::import::is_padded;
use crate::quoted;
use crate::script::{Token, Tokens, is_key};
use std::ops::Range;

/// The words that end the type of a column.
pub(crate) const RULES: [&str; 11] = [
    "CONSTRAINT",
    "PRIMARY",
    "NOT",
    "NULL",
    "UNIQUE",
    "CHECK",
    "DEFAULT",
    "COLLATE",
    "REFERENCES",
    "GENERATED",
    "AS",
];

/// The parts of `CREATE TABLE name (part, part)`.
pub(crate) struct Parts<'a> {
    sql: &'a str,
    /// Where the name of the table is.
    name: Range<usize>,
    /// Where the columns are, and after them the rules of the table.
    all: Vec<Range<usize>>,
}

/// Where the things are that a column can be made anew with.
struct Places {
    /// The type. It is empty where there is none.
    declared: Range<usize>,
    /// `NOT NULL`, or `NULL`, which says nothing.
    required: Option<Range<usize>>,
    default: Option<Range<usize>>,
}

/// What is to be another in a column. `None` stays as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Anew {
    pub declared: Option<String>,
    pub is_required: Option<bool>,
    /// As SQL, or none any more.
    pub default: Option<Option<String>>,
}

/// The name that is written as `text`.
fn name_of(text: &str) -> String {
    let end = match text.chars().next() {
        Some('[') => ']',
        Some(quote @ ('"' | '`' | '\'')) => quote,
        _ => return text.to_owned(),
    };
    let inner = text.get(1..).and_then(|text| text.strip_suffix(end));
    inner.unwrap_or(text).replace(&format!("{end}{end}"), &end.to_string())
}

/// `sql` taken apart. `None` if it isn't what makes a table with columns.
pub(crate) fn parts_of(sql: &str) -> Option<Parts<'_>> {
    let mut tokens = Tokens::of(sql).peekable();
    is_key(tokens.next()?.0, "CREATE").then_some(())?;
    is_key(tokens.next()?.0, "TABLE").then_some(())?;
    let name = tokens.next()?.1;
    let (open, start) = tokens.next()?;
    (open == Token::Open).then_some(())?;
    let (mut parts, mut depth) = (Vec::new(), 1_usize);
    let mut now: Option<Range<usize>> = None;
    for (token, at) in tokens {
        match token {
            Token::Open => depth += 1,
            Token::Close => depth -= 1,
            _ => {}
        }
        let ends = depth == 0 || (depth == 1 && sql.get(at.clone()) == Some(","));
        if ends {
            parts.push(now.take()?);
        } else {
            now = Some(now.map_or(at.start, |now| now.start)..at.end);
        }
        if depth == 0 {
            return (start.start < at.start).then_some(Parts { sql, name, all: parts });
        }
    }
    None
}

impl Parts<'_> {
    /// Which part the column called `name` is.
    pub(crate) fn column(&self, name: &str) -> Option<usize> {
        self.all.iter().position(|part| {
            let text = self.sql.get(part.clone()).unwrap_or_default();
            let mut tokens = Tokens::of(text);
            let first = tokens.next().and_then(|(token, at)| Some((token, text.get(at)?)));
            // A rule of the table begins with one of these, which no column is called without quotes.
            let is_rule = |token| {
                ["CONSTRAINT", "PRIMARY", "UNIQUE", "CHECK", "FOREIGN"]
                    .iter()
                    .any(|key| is_key(token, key))
            };
            first.is_some_and(|(token, text)| !is_rule(token) && name_of(text).eq_ignore_ascii_case(name))
        })
    }

    /// The SQL for a table called `table` that is made like this one, with `anew` in its column `name`.
    pub(crate) fn with(&self, table: &str, name: &str, anew: &Anew) -> Option<String> {
        let part = self.all.get(self.column(name)?)?.clone();
        let text = self.sql.get(part.clone())?;
        let places = places_of(text)?;
        let mut edits: Vec<(Range<usize>, String)> = Vec::new();
        if let Some(declared) = &anew.declared {
            let gap = if places.declared.is_empty() { " " } else { "" };
            edits.push((places.declared.clone(), format!("{gap}{}", declared.trim())));
        }
        // What wasn't there comes last, after everything else that is written of the column.
        let last = text.len()..text.len();
        let mut set = |place: Option<Range<usize>>, words: String| match place {
            Some(place) => edits.push((place, words)),
            None if words.is_empty() => {}
            None => edits.push((last.clone(), format!(" {words}"))),
        };
        if let Some(is_required) = anew.is_required {
            set(
                places.required,
                if is_required { "NOT NULL".into() } else { String::new() },
            );
        }
        if let Some(default) = &anew.default {
            let words = default.as_ref().map(|default| format!("DEFAULT {default}"));
            set(places.default, words.unwrap_or_default());
        }
        edits.sort_by_key(|(at, _)| at.start);
        let mut column = text.to_owned();
        for (at, words) in edits.into_iter().rev() {
            column.replace_range(at, &words);
        }
        // The end of a line ends a comment too.
        let is_open = text.contains("--");
        self.written(table, &part, if is_open { &column } else { column.trim_end() })
    }

    /// The SQL for a table called `table` that is made like this one, with one more column, which `column` makes.
    pub(crate) fn with_one_more(&self, table: &str, column: &str) -> Option<String> {
        let rules = ["CONSTRAINT", "PRIMARY", "UNIQUE", "CHECK", "FOREIGN"];
        let is_rule = |part: &&Range<usize>| {
            let first = Tokens::of(self.sql.get((*part).clone()).unwrap_or_default()).next();
            first.is_some_and(|(token, _)| rules.iter().any(|key| is_key(token, key)))
        };
        // The rules of the table come after its columns.
        let last = self.all.iter().take_while(|part| !is_rule(part)).last()?;
        self.written(table, &(last.end..last.end), &format!(", {column}"))
    }

    /// The SQL for a table called `table` that is made like this one, without the column `name`.
    pub(crate) fn without(&self, table: &str, name: &str) -> Option<String> {
        let at = self.column(name)?;
        let part = self.all.get(at)?;
        // With the comma before it, or the one after it for the first.
        let range = match (
            at.checked_sub(1).and_then(|before| self.all.get(before)),
            self.all.get(at + 1),
        ) {
            (Some(before), _) => before.end..part.end,
            (None, Some(after)) => part.start..after.start,
            (None, None) => return None,
        };
        self.written(table, &range, "")
    }

    /// The SQL with `words` at `range`, for a table called `table`.
    fn written(&self, table: &str, range: &Range<usize>, words: &str) -> Option<String> {
        Some(format!(
            "CREATE TABLE {}{}{words}{}",
            quoted(table),
            self.sql.get(self.name.end..range.start)?,
            self.sql.get(range.end..)?
        ))
    }
}

/// Where the things are in the definition `text` of a column.
fn places_of(text: &str) -> Option<Places> {
    let tokens: Vec<(Token<'_>, Range<usize>)> = Tokens::of(text).collect();
    let (_, name) = tokens.first()?;
    let is = |at: usize, key: &str| tokens.get(at).is_some_and(|(token, _)| is_key(*token, key));
    let mut at = 1;
    let mut declared = name.end..name.end;
    while let Some((token, place)) = tokens.get(at) {
        if RULES.iter().any(|rule| is_key(*token, rule)) {
            break;
        }
        if declared.is_empty() {
            declared.start = place.start;
        }
        declared.end = place.end;
        at += 1;
    }
    let mut places = Places {
        declared,
        required: None,
        default: None,
    };
    // `CONSTRAINT name` before a rule goes with it.
    let mut named = None;
    while let Some((token, place)) = tokens.get(at) {
        let start = named.take().unwrap_or(place.start);
        match token {
            _ if is(at, "CONSTRAINT") => {
                named = Some(place.start);
                at += 2;
            }
            _ if is(at, "NULL") || (is(at, "NOT") && is(at + 1, "NULL")) => {
                at += if is(at, "NULL") { 1 } else { 2 };
                if is(at, "ON") && is(at + 1, "CONFLICT") {
                    at += 3;
                }
                places.required = Some(start..tokens.get(at - 1)?.1.end);
            }
            _ if is(at, "DEFAULT") => {
                let end = end_of_default(text, tokens.get(at + 1)?.1.start)?;
                places.default = Some(start..end);
                while tokens.get(at).is_some_and(|(_, place)| place.start < end) {
                    at += 1;
                }
            }
            // What comes after these is no rule of its own: `ON DELETE SET NULL`, or the name of a collation or a table.
            _ if is(at, "SET") || is(at, "COLLATE") || is(at, "REFERENCES") => at += 2,
            Token::Open => at = after_brackets(&tokens, at)?,
            _ => at += 1,
        }
    }
    Some(places)
}

/// The place after the brackets that open at `at`. `None` if they stay open.
fn after_brackets(tokens: &[(Token<'_>, Range<usize>)], at: usize) -> Option<usize> {
    let mut depth = 0_usize;
    for (place, (token, _)) in tokens.iter().enumerate().skip(at) {
        match token {
            Token::Open => depth += 1,
            Token::Close => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth == 0 {
            return Some(place + 1);
        }
    }
    None
}

/// Where the value ends that begins at `start` of `text`.
fn end_of_default(text: &str, start: usize) -> Option<usize> {
    let rest = text.get(start..)?;
    let first = rest.chars().next()?;
    let tokens: Vec<_> = Tokens::of(rest).collect();
    if first == '(' {
        let last = after_brackets(&tokens, 0)?.checked_sub(1)?;
        return Some(start + tokens.get(last)?.1.end);
    }
    let is_quoted = |text: &str| text.starts_with(['\'', '"', '`', '[']);
    let is_bytes = rest.starts_with(['x', 'X']) && rest.get(1..).is_some_and(|rest| rest.starts_with('\''));
    if is_quoted(rest) || is_bytes {
        let (_, at) = tokens.get(usize::from(is_bytes))?;
        return Some(start + at.end);
    }
    // A sign can stand apart from its number.
    let sign = rest.len() - rest.trim_start_matches(['+', '-']).trim_start().len();
    let number = rest.get(sign..)?;
    let mut last = ' ';
    let is_in = |letter: char| {
        let is_in = letter.is_alphanumeric()
            || matches!(letter, '_' | '.' | '$')
            || (matches!(letter, '+' | '-')
                && matches!(last, 'e' | 'E')
                && number.starts_with(|c: char| c.is_ascii_digit()));
        last = letter;
        !is_in
    };
    let length = number.find(is_in).unwrap_or(number.len());
    (length > 0).then_some(start + sign + length)
}

/// What someone has typed as the value that a new row gets by itself, as SQL: a number, a word such as `CURRENT_TIMESTAMP`, a text in
/// quotes and what is in brackets stay as they are, and anything else is a text. So is a number for a column of the type `declared` that
/// has texts, and one with a zero before it or a plus. `None` if nothing is typed.
#[must_use]
pub fn default_of(typed: &str, declared: &str) -> Option<String> {
    let typed = typed.trim();
    if typed.is_empty() {
        return None;
    }
    let has_texts = keeps_text(declared);
    let words = ["CURRENT_TIMESTAMP", "CURRENT_DATE", "CURRENT_TIME", "NULL"];
    let truths = ["TRUE", "FALSE"];
    let is_one_of = |words: &[&str]| words.iter().any(|word| word.eq_ignore_ascii_case(typed));
    let is_word = is_one_of(&words) || (!has_texts && is_one_of(&truths));
    let is_number = !has_texts && !is_padded(typed) && is_number(typed);
    let is_whole =
        typed.starts_with(['\'', '(']) && end_of_default(typed, 0) == Some(typed.len()) && !typed.ends_with(';');
    let is_closed = !typed.starts_with('\'') || (typed.len() > 1 && typed.ends_with('\''));
    Some(if is_word || is_number || (is_whole && is_closed) {
        typed.to_owned()
    } else {
        format!("'{}'", typed.replace('\'', "''"))
    })
}

/// The value of a column of the type `declared` as `SQLite` says it, so that it is the same once it is written again.
#[must_use]
pub fn shown_default(default: &str, declared: &str) -> String {
    match default_of(default, declared) {
        Some(same) if same == default => same,
        // It gives what was in brackets without them.
        _ => format!("({default})"),
    }
}

/// Whether `text` is a number as SQL writes it.
fn is_number(text: &str) -> bool {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    digits.starts_with(|first: char| first.is_ascii_digit() || first == '.')
        && digits.ends_with(|last: char| last.is_ascii_digit() || last == '.')
        && digits.parse::<f64>().is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[expect(clippy::option_option, reason = "as in what it makes")]
    fn anew(declared: Option<&str>, is_required: Option<bool>, default: Option<Option<&str>>) -> Anew {
        Anew {
            declared: declared.map(Into::into),
            is_required,
            default: default.map(|default| default.map(Into::into)),
        }
    }

    #[test]
    fn one_column_is_written_anew_and_the_rest_stays() {
        let sql = "CREATE TABLE \"a b\"(id INTEGER PRIMARY KEY, -- the, number\n  \"na,me\" VARCHAR(10, 2) CONSTRAINT x NOT NULL ON CONFLICT \
                   IGNORE DEFAULT 'it''s, ' COLLATE NOCASE, c REFERENCES t(a) ON DELETE SET NULL DEFAULT -1.5e+3 CHECK (c <> 'a, b'), \
                   [d], CHECK (id > 0)) STRICT";
        let parts = parts_of(sql).expect("a table");
        assert_eq!(parts.all.len(), 5);
        let with = |name: &str, anew: &Anew| {
            let whole = parts.with("n", name, anew).expect("a column");
            let again = parts_of(&whole).expect("a table");
            assert!(
                whole.starts_with("CREATE TABLE \"n\"(id INTEGER PRIMARY KEY, -- the, number\n  "),
                "{whole}"
            );
            assert!(whole.ends_with(", CHECK (id > 0)) STRICT"), "{whole}");
            let at = again.all[again.column(name).expect("the column")].clone();
            whole.get(at).expect("its text").to_owned()
        };
        for (name, change, expected) in [
            (
                "NA,ME",
                anew(Some("TEXT"), None, None),
                "\"na,me\" TEXT CONSTRAINT x NOT NULL ON CONFLICT IGNORE DEFAULT 'it''s, ' COLLATE NOCASE",
            ),
            (
                "na,me",
                anew(None, Some(false), Some(None)),
                "\"na,me\" VARCHAR(10, 2)   COLLATE NOCASE",
            ),
            (
                "na,me",
                anew(None, Some(true), Some(Some("7"))),
                "\"na,me\" VARCHAR(10, 2) NOT NULL DEFAULT 7 COLLATE NOCASE",
            ),
            (
                "c",
                anew(Some("INT"), Some(true), Some(Some("2"))),
                "c INT REFERENCES t(a) ON DELETE SET NULL DEFAULT 2 CHECK (c <> 'a, b') NOT NULL",
            ),
            (
                "d",
                anew(Some("INT"), Some(true), Some(Some("'x'"))),
                "[d] INT NOT NULL DEFAULT 'x'",
            ),
            ("d", anew(None, Some(false), Some(None)), "[d]"),
        ] {
            assert_eq!(with(name, &change), expected);
        }
        assert!(parts.with("n", "nothing", &Anew::default()).is_none());
    }

    #[test]
    fn columns_come_and_go() {
        let parts = parts_of("CREATE TABLE t(a, b INT, PRIMARY KEY (b))").expect("a table");
        assert_eq!(
            parts.with_one_more("n", "\"c\" TEXT").as_deref(),
            Some("CREATE TABLE \"n\"(a, b INT, \"c\" TEXT, PRIMARY KEY (b))")
        );
        assert_eq!(
            parts.without("n", "a").as_deref(),
            Some("CREATE TABLE \"n\"(b INT, PRIMARY KEY (b))")
        );
        assert_eq!(
            parts.without("n", "b").as_deref(),
            Some("CREATE TABLE \"n\"(a, PRIMARY KEY (b))")
        );
        assert!(parts_of("CREATE TABLE t(a)").expect("one").without("n", "a").is_none());
        for none in [
            "CREATE VIRTUAL TABLE t USING fts5(a)",
            "CREATE VIEW v AS SELECT (1)",
            "CREATE TABLE t(a",
            "",
        ] {
            assert!(parts_of(none).is_none(), "{none}");
        }
    }

    #[test]
    fn a_value_is_typed_as_people_mean_it() {
        for (typed, expected) in [
            ("5", "5"),
            ("-1.5", "-1.5"),
            ("1e3", "1e3"),
            ("inf", "'inf'"),
            ("open", "'open'"),
            ("it's", "'it''s'"),
            ("'open'", "'open'"),
            ("'a' || 'b'", "'''a'' || ''b'''"),
            ("'", "''''"),
            ("current_date", "current_date"),
            ("(1 + 2)", "(1 + 2)"),
            ("(1) + 2", "'(1) + 2'"),
            ("(1", "'(1'"),
        ] {
            assert_eq!(default_of(typed, "").as_deref(), Some(expected), "{typed}");
        }
        assert_eq!(default_of("  ", ""), None);
        assert_eq!(shown_default("1 + 2", ""), "(1 + 2)");
        assert_eq!(shown_default("'a'", ""), "'a'");
    }

    #[test]
    fn a_default_that_looks_like_a_number_stays_what_was_typed() {
        for (typed, declared, expected) in [
            ("01234", "INTEGER", "'01234'"),
            ("+49123", "", "'+49123'"),
            ("5", "INTEGER", "5"),
            ("5", "varchar(9)", "'5'"),
            ("1.50", "TEXT", "'1.50'"),
            ("true", "TEXT", "'true'"),
            ("true", "BOOLEAN", "true"),
            ("null", "TEXT", "null"),
            ("(1 + 2)", "TEXT", "(1 + 2)"),
        ] {
            assert_eq!(
                default_of(typed, declared).as_deref(),
                Some(expected),
                "{typed} {declared}"
            );
        }
    }

    #[test]
    fn a_comment_that_ends_a_column_ends_with_its_line() {
        let parts = parts_of("CREATE TABLE t(a TEXT -- the first\n NOT NULL, b)").expect("parts");
        let anew = Anew {
            is_required: Some(false),
            ..Anew::default()
        };
        let sql = parts.with("t", "a", &anew).expect("a table");
        let after = sql.split_once("-- the first").expect("the comment").1;
        assert!(after.trim_start_matches([' ', '\r']).starts_with('\n'), "{sql}");
    }
}
