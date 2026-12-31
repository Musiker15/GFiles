//! What someone has written in SQL, as far as it has to be known before it is run: where a statement ends, and what it is about to
//! do.

use std::collections::HashSet;
use std::ops::Range;

/// A word or a sign of a statement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Token<'a> {
    /// A name or a keyword that isn't in quotes.
    Word(&'a str),
    /// The end of a statement.
    End,
    Open,
    Close,
    /// Anything else, such as a text or a number.
    Other,
}

/// The words and signs of a text, each with where it is. Blanks and comments are left out.
pub(crate) struct Tokens<'a> {
    text: &'a str,
    at: usize,
}

impl<'a> Tokens<'a> {
    pub(crate) const fn of(text: &'a str) -> Self {
        Self { text, at: 0 }
    }

    fn rest(&self) -> &'a str {
        self.text.get(self.at..).unwrap_or_default()
    }

    /// Goes past what is in quotes that end with `end`, where two of them stand for one.
    fn quoted(&mut self, end: char) {
        let rest = self.rest();
        let mut letters = rest.char_indices().skip(1).peekable();
        while let Some((at, letter)) = letters.next() {
            if letter != end {
                continue;
            }
            // There is no way to write a closing bracket within brackets.
            if end != ']' && letters.next_if(|(_, next)| *next == end).is_some() {
                continue;
            }
            self.at += at + end.len_utf8();
            return;
        }
        self.at = self.text.len();
    }

    /// Goes past what comes before the next `end`, and that.
    fn past(&mut self, end: &str) {
        self.at = self
            .rest()
            .find(end)
            .map_or(self.text.len(), |at| self.at + at + end.len());
    }
}

impl<'a> Iterator for Tokens<'a> {
    type Item = (Token<'a>, Range<usize>);

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            let rest = self.rest();
            let letter = rest.chars().next()?;
            let from = self.at;
            let token = match letter {
                _ if letter.is_whitespace() || letter == '\u{feff}' => {
                    self.at += letter.len_utf8();
                    continue;
                }
                _ if rest.starts_with("--") => {
                    self.past("\n");
                    continue;
                }
                _ if rest.starts_with("/*") => {
                    self.at += 2;
                    self.past("*/");
                    continue;
                }
                '\'' | '"' | '`' => {
                    self.quoted(letter);
                    Token::Other
                }
                '[' => {
                    self.quoted(']');
                    Token::Other
                }
                ';' | '(' | ')' => {
                    self.at += 1;
                    match letter {
                        ';' => Token::End,
                        '(' => Token::Open,
                        _ => Token::Close,
                    }
                }
                _ if letter.is_alphabetic() || letter == '_' => {
                    let is_in = |letter: char| letter.is_alphanumeric() || matches!(letter, '_' | '$');
                    let length = rest.find(|letter| !is_in(letter)).unwrap_or(rest.len());
                    self.at += length;
                    Token::Word(rest.get(..length).unwrap_or_default())
                }
                _ => {
                    self.at += letter.len_utf8();
                    Token::Other
                }
            };
            return Some((token, from..self.at));
        }
    }
}

/// Whether the word `token` is the keyword `key`, in any case.
pub(crate) fn is_key(token: Token<'_>, key: &str) -> bool {
    matches!(token, Token::Word(word) if word.eq_ignore_ascii_case(key))
}

/// Where the statements of `text` are, each with its semicolon if it has one. Blanks and comments between them belong to none.
#[must_use]
pub fn statements(text: &str) -> Vec<Range<usize>> {
    let mut all: Vec<Range<usize>> = Vec::new();
    let mut now: Option<Range<usize>> = None;
    // The first words, which say whether it makes a trigger, and the last two signs, which say whether that ends here.
    let (mut words, mut last) = (Vec::new(), [Token::Other; 2]);
    for (token, at) in Tokens::of(text) {
        if now.is_none() {
            if token == Token::End {
                continue;
            }
            words.clear();
            last = [Token::Other; 2];
        }
        let is_trigger = makes_trigger(&words);
        // The statements within a trigger have semicolons too. It ends with `; END;`.
        let is_over = token == Token::End && (!is_trigger || (last[0] == Token::End && is_key(last[1], "END")));
        let start = now.as_ref().map_or(at.start, |now| now.start);
        if is_over {
            all.push(start..at.end);
            now = None;
            continue;
        }
        now = Some(start..at.end);
        if words.len() < 6 {
            words.push(token);
        }
        last = [last[1], token];
    }
    all.extend(now);
    all
}

/// Whether a statement that begins with `words` makes a trigger.
fn makes_trigger(words: &[Token<'_>]) -> bool {
    let mut words = words.iter().copied().peekable();
    if words.next_if(|word| is_key(*word, "EXPLAIN")).is_some()
        && words.next_if(|word| is_key(*word, "QUERY")).is_some()
    {
        words.next();
    }
    if words.next_if(|word| is_key(*word, "CREATE")).is_none() {
        return false;
    }
    words.next_if(|word| is_key(*word, "TEMP") || is_key(*word, "TEMPORARY"));
    words.next().is_some_and(|word| is_key(word, "TRIGGER"))
}

/// Which of the statements `all` is meant with the cursor at `at`: the one it is in or right behind, or else the next, or the last.
#[must_use]
pub fn at_cursor(all: &[Range<usize>], at: usize) -> Option<Range<usize>> {
    let within = all.iter().find(|range| range.start <= at && at <= range.end);
    within
        .or_else(|| all.iter().find(|range| range.start > at))
        .or_else(|| all.last())
        .cloned()
}

/// What a statement is that has to be known before it is run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Verb {
    /// Deletes rows.
    Delete,
    /// Changes rows.
    Update,
    /// Deletes a table, a view, an index, a trigger or a column.
    Drop,
    /// Begins a transaction, or ends one with what was done.
    Transaction,
    /// Takes back what was done.
    Rollback,
    /// Writes, and can't be run in a transaction.
    Alone,
    /// Sets something for this connection, or asks for it.
    Setting,
    /// Sets how the database keeps what isn't done yet. It is written to it, and can't be in a transaction.
    Journal,
    /// Has foreign keys looked after, or not any more. That can't be set in a transaction, and is set before the statement is run.
    Links(bool),
    /// Says how it would be done, and does nothing.
    Explain,
    Other,
}

/// The settings that are written to the database once they are given a value.
const KEPT_SETTINGS: [&str; 7] = [
    "application_id",
    "auto_vacuum",
    "default_cache_size",
    "encoding",
    "page_size",
    "schema_version",
    "user_version",
];

/// Those that write without one.
const DOES: [&str; 3] = ["incremental_vacuum", "optimize", "wal_checkpoint"];

/// What a `PRAGMA` does, with `tokens` from its name on.
fn setting<'a>(sql: &str, mut tokens: impl Iterator<Item = (Token<'a>, Range<usize>)>) -> Verb {
    let text = |at: Range<usize>| sql.get(at).unwrap_or_default().trim_matches(['\'', '"', '`', '[', ']']);
    let mut name = "";
    let mut value = None;
    while let Some((token, at)) = tokens.next() {
        match (token, text(at.clone())) {
            // What came before it was the name of the database.
            (_, ".") => name = "",
            (_, "=") | (Token::Open, _) => {
                value = tokens.next().map(|(_, at)| text(at));
                break;
            }
            (Token::End, _) => break,
            (_, text) if name.is_empty() => name = text,
            _ => {}
        }
    }
    let is = |other: &&str| name.eq_ignore_ascii_case(other);
    match value {
        Some(value) if is(&"foreign_keys") => {
            let is_on = ["on", "yes", "true"].iter().any(|on| value.eq_ignore_ascii_case(on));
            Verb::Links(is_on || value.parse::<i64>().is_ok_and(|number| number != 0))
        }
        Some(_) if is(&"journal_mode") => Verb::Journal,
        Some(_) if KEPT_SETTINGS.iter().any(|kept| is(kept)) => Verb::Alone,
        _ if DOES.iter().any(|does| is(does)) => Verb::Alone,
        _ => Verb::Setting,
    }
}

/// What the one statement `sql` does, and whether that is to all rows, since it has no condition.
#[must_use]
pub(crate) fn verb_of(sql: &str) -> (Verb, bool) {
    let mut tokens = Tokens::of(sql);
    let Some((Token::Word(first), _)) = tokens.next() else {
        return (Verb::Other, false);
    };
    let first = first.to_ascii_uppercase();
    let main = match first.as_str() {
        "BEGIN" | "COMMIT" | "END" => return (Verb::Transaction, false),
        "ROLLBACK" => return (Verb::Rollback, false),
        "VACUUM" => return (Verb::Alone, false),
        "EXPLAIN" => return (Verb::Explain, false),
        "PRAGMA" => return (setting(sql, tokens), false),
        "DROP" => return (Verb::Drop, false),
        // Its `DROP` comes after the name of the table, which may be called like that too.
        "ALTER" => {
            let words: Vec<_> = tokens.map(|(token, _)| token).skip(2).collect();
            let drops = words.iter().any(|word| is_key(*word, "DROP"));
            return (if drops { Verb::Drop } else { Verb::Other }, false);
        }
        "WITH" => verb_after_with(&mut tokens),
        "DELETE" => Verb::Delete,
        "UPDATE" => Verb::Update,
        _ => Verb::Other,
    };
    if !matches!(main, Verb::Delete | Verb::Update) {
        return (main, false);
    }
    let mut depth = 0_usize;
    for (token, _) in tokens {
        match token {
            Token::Open => depth += 1,
            Token::Close => depth = depth.saturating_sub(1),
            _ if depth == 0 && is_key(token, "WHERE") => return (main, false),
            _ => {}
        }
    }
    (main, true)
}

/// What the statement does that comes after `WITH name AS (…), name(column) AS (…)`, whose names can be any word.
fn verb_after_with(tokens: &mut Tokens<'_>) -> Verb {
    let mut depth = 0_usize;
    // The statement begins with the first word after brackets that isn't `AS`, and has no comma before it.
    let mut can_begin = false;
    while let Some((token, at)) = tokens.next() {
        match token {
            Token::Open => depth += 1,
            Token::Close => {
                depth = depth.saturating_sub(1);
                can_begin = depth == 0;
            }
            _ if depth > 0 => {}
            Token::Word(word) if can_begin => {
                can_begin = false;
                match word.to_ascii_uppercase().as_str() {
                    "AS" | "NOT" | "MATERIALIZED" => {}
                    "DELETE" => return Verb::Delete,
                    "UPDATE" => return Verb::Update,
                    _ => return Verb::Other,
                }
            }
            _ => can_begin &= tokens.text.get(at) != Some(","),
        }
    }
    Verb::Other
}

/// What someone may not have meant to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Danger {
    /// It deletes all rows of a table.
    DeletesAll,
    /// It changes all rows of a table.
    ChangesAll,
    /// It deletes a table, a view, an index, a trigger or a column.
    Drops,
}

/// The statements of `sql` that should be asked about before they are run.
#[must_use]
pub fn dangers(sql: &str) -> Vec<(Range<usize>, Danger)> {
    let of = |at: Range<usize>| {
        let danger = match verb_of(sql.get(at.clone())?) {
            (Verb::Delete, true) => Danger::DeletesAll,
            (Verb::Update, true) => Danger::ChangesAll,
            (Verb::Drop, _) => Danger::Drops,
            _ => return None,
        };
        Some((at, danger))
    };
    statements(sql).into_iter().filter_map(of).collect()
}

/// Whether `at` is within a text, a name in quotes or a comment of `sql`, where no keyword belongs.
#[must_use]
pub fn is_in_text(sql: &str, at: usize) -> bool {
    let mut end = 0;
    for (token, place) in Tokens::of(sql) {
        if place.start >= at {
            break;
        }
        end = place.end;
        if place.end >= at {
            let is_closed = place.end == at && sql.get(place).is_some_and(|text| !is_open(text));
            return token == Token::Other && !is_closed;
        }
    }
    // Between two tokens there are only blanks and comments.
    let between = sql.get(end..at).unwrap_or_default();
    between
        .rfind("--")
        .is_some_and(|start| !between.get(start..).unwrap_or_default().contains('\n'))
        || between
            .rfind("/*")
            .is_some_and(|start| !between.get(start..).unwrap_or_default().contains("*/"))
}

/// Whether `text` begins with a quote that isn't closed.
fn is_open(text: &str) -> bool {
    let Some(first) = text.chars().next() else { return false };
    let end = if first == '[' { ']' } else { first };
    matches!(first, '\'' | '"' | '`' | '[') && (text.len() < 2 || !text.ends_with(end))
}

/// The names in `sql`, in the order they come in: words, and what is in quotes for names, without them.
#[must_use]
pub fn names_in(sql: &str) -> Vec<String> {
    let of = |(token, at): (Token<'_>, Range<usize>)| match token {
        Token::Word(word) => Some(word.to_owned()),
        Token::Other => {
            let text = sql.get(at)?;
            let end = match text.chars().next()? {
                '[' => ']',
                quote @ ('"' | '`') => quote,
                _ => return None,
            };
            let name = text.get(1..)?.strip_suffix(end)?;
            Some(name.replace(&format!("{end}{end}"), &end.to_string()))
        }
        _ => None,
    };
    Tokens::of(sql).filter_map(of).collect()
}

/// `name`, or the first of `name 2`, `name 3` and so on that isn't among the `taken` ones, in any case. It is one of them then.
pub(crate) fn unique(name: &str, taken: &mut HashSet<String>) -> String {
    let mut unique = name.to_owned();
    let mut number = 2;
    while !taken.insert(unique.to_lowercase()) {
        unique = format!("{name} {number}");
        number += 1;
    }
    unique
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(text: &str, range: Range<usize>) -> &str {
        text.get(range).expect("a part of it")
    }

    fn texts(text: &str) -> Vec<&str> {
        statements(text).into_iter().map(|range| part(text, range)).collect()
    }

    #[test]
    fn a_statement_ends_where_sqlite_ends_it() {
        let text =
            "-- one; two\n SELECT 'a;''b', \"c;\", [d;], `e;` /* ; */ ;; \n INSERT INTO t VALUES (1);SELECT 2 -- end;";
        assert_eq!(
            texts(text),
            [
                "SELECT 'a;''b', \"c;\", [d;], `e;` /* ; */ ;",
                "INSERT INTO t VALUES (1);",
                "SELECT 2"
            ]
        );
        assert_eq!(texts(" -- nothing\n ;; "), [""; 0]);
        assert_eq!(
            texts("SELECT 'never ends; SELECT 1;"),
            ["SELECT 'never ends; SELECT 1;"]
        );
    }

    #[test]
    fn the_statements_of_a_trigger_belong_to_it() {
        let trigger = "CREATE TEMP TRIGGER t AFTER INSERT ON a BEGIN UPDATE a SET b = CASE b WHEN 1 THEN 2 END; DELETE FROM c; END;";
        let text = format!("{trigger} SELECT 1; EXPLAIN QUERY PLAN {trigger}");
        assert_eq!(
            texts(&text),
            [trigger, "SELECT 1;", &format!("EXPLAIN QUERY PLAN {trigger}")]
        );
        assert_eq!(texts("CREATE TABLE trigger_(a); SELECT 1").len(), 2);
    }

    #[test]
    fn the_cursor_says_which_statement_is_meant() {
        let text = "one;  two ;\n\nthree";
        let all = statements(text);
        let at = |cursor| at_cursor(&all, cursor).map(|range| part(text, range));
        assert_eq!(
            [0, 4, 5, 6, 11, 12, 18].map(at),
            [
                Some("one;"),
                Some("one;"),
                Some("two ;"),
                Some("two ;"),
                Some("two ;"),
                Some("three"),
                Some("three")
            ]
        );
        assert_eq!(at_cursor(&[], 0), None);
    }

    #[test]
    fn what_a_statement_does_to_all_rows_is_known() {
        for (sql, expected) in [
            ("DELETE FROM t", (Verb::Delete, true)),
            ("delete from t where a = 1", (Verb::Delete, false)),
            ("DELETE FROM t WHERE a IN (SELECT 1)", (Verb::Delete, false)),
            ("UPDATE t SET a = (SELECT b FROM c WHERE d)", (Verb::Update, true)),
            ("UPDATE t SET a = 'WHERE' -- WHERE", (Verb::Update, true)),
            ("UPDATE t SET \"where\" = 1", (Verb::Update, true)),
            ("WITH x AS (SELECT 1 WHERE 1) DELETE FROM t", (Verb::Delete, true)),
            ("WITH x AS (DELETE) SELECT 1", (Verb::Other, false)),
            ("DROP TABLE t", (Verb::Drop, false)),
            ("ALTER TABLE t DROP COLUMN a", (Verb::Drop, false)),
            ("ALTER TABLE t RENAME TO \"drop\"", (Verb::Other, false)),
            ("BEGIN IMMEDIATE;", (Verb::Transaction, false)),
            ("END", (Verb::Transaction, false)),
            ("ROLLBACK TO a", (Verb::Rollback, false)),
            ("VACUUM INTO 'x'", (Verb::Alone, false)),
            ("INSERT INTO t SELECT 1", (Verb::Other, false)),
            (
                "CREATE TRIGGER t AFTER INSERT ON a BEGIN DELETE FROM b; END",
                (Verb::Other, false),
            ),
            ("REPLACE INTO t VALUES (1)", (Verb::Other, false)),
            // Any word can be the name of what comes before a statement.
            ("WITH end AS (SELECT 1) SELECT * FROM end", (Verb::Other, false)),
            (
                "WITH replace AS (SELECT 1), \"d\"(a) AS NOT MATERIALIZED (SELECT 2) DELETE FROM t",
                (Verb::Delete, true),
            ),
            (
                "WITH RECURSIVE a(b) AS (VALUES (1)), update(c) AS (SELECT 1) SELECT 2",
                (Verb::Other, false),
            ),
            ("ALTER TABLE drop RENAME TO a", (Verb::Other, false)),
            ("EXPLAIN DELETE FROM t", (Verb::Explain, false)),
            ("PRAGMA journal_mode", (Verb::Setting, false)),
            ("PRAGMA main.journal_mode(wal)", (Verb::Journal, false)),
            ("PRAGMA \"user_version\" = 5;", (Verb::Alone, false)),
            ("PRAGMA table_info(t)", (Verb::Setting, false)),
            ("PRAGMA optimize", (Verb::Alone, false)),
            ("PRAGMA foreign_keys", (Verb::Setting, false)),
            ("PRAGMA foreign_keys = 'Off'", (Verb::Links(false), false)),
            ("PRAGMA main.foreign_keys(1)", (Verb::Links(true), false)),
            ("", (Verb::Other, false)),
        ] {
            assert_eq!(verb_of(sql), expected, "{sql}");
        }
    }

    #[test]
    fn what_is_asked_about_is_found_among_the_others() {
        let sql = "SELECT 1; DELETE FROM t; UPDATE t SET a = 1; DELETE FROM t WHERE a; DROP TABLE t";
        let found: Vec<_> = dangers(sql)
            .into_iter()
            .map(|(at, danger)| (part(sql, at), danger))
            .collect();
        assert_eq!(
            found,
            [
                ("DELETE FROM t;", Danger::DeletesAll),
                ("UPDATE t SET a = 1;", Danger::ChangesAll),
                ("DROP TABLE t", Danger::Drops)
            ]
        );
    }

    #[test]
    fn a_text_and_a_comment_are_told_from_the_rest() {
        for (sql, expected) in [
            ("SELECT a|", false),
            ("SELECT |a", false),
            ("SELECT '|", true),
            ("SELECT 'a|b'", true),
            ("SELECT 'a'|", false),
            ("SELECT \"a|", true),
            ("SELECT 1 -- a|", true),
            ("SELECT 1 -- a\n b|", false),
            ("SELECT 1 /* a|", true),
            ("SELECT 1 /* a */ |", false),
            ("|", false),
        ] {
            let at = sql.find('|').expect("a cursor");
            assert_eq!(is_in_text(&sql.replace('|', ""), at), expected, "{sql}");
        }
        assert_eq!(
            names_in("SELECT a, \"b \"\"c\", [d e], 'f' FROM `g` -- h"),
            ["SELECT", "a", "b \"c", "d e", "FROM", "g"]
        );
    }
}
