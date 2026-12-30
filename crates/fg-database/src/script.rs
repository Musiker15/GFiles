//! What someone has written in SQL, as far as it has to be known before it is run: where a statement ends, and what it is about to
//! do.

use std::ops::Range;

/// A word or a sign of a statement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Token<'a> {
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
struct Tokens<'a> {
    text: &'a str,
    at: usize,
}

impl<'a> Tokens<'a> {
    const fn of(text: &'a str) -> Self {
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
                _ if letter.is_whitespace() => {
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
fn is_key(token: Token<'_>, key: &str) -> bool {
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
    /// Can't be run in a transaction.
    Alone,
    Other,
}

/// What the one statement `sql` does, and whether that is to all rows, since it has no condition.
#[must_use]
pub(crate) fn verb_of(sql: &str) -> (Verb, bool) {
    let mut depth = 0_usize;
    let mut verb = None;
    let mut has_where = false;
    let mut is_altered = false;
    for (token, _) in Tokens::of(sql) {
        match token {
            Token::Open => depth += 1,
            Token::Close => depth = depth.saturating_sub(1),
            Token::Word(word) if depth == 0 => {
                let is = |key: &str| word.eq_ignore_ascii_case(key);
                match verb {
                    None => {
                        verb = if is("DELETE") {
                            Some(Verb::Delete)
                        } else if is("UPDATE") {
                            Some(Verb::Update)
                        } else if is("DROP") {
                            Some(Verb::Drop)
                        } else if is("BEGIN") || is("COMMIT") || is("END") {
                            Some(Verb::Transaction)
                        } else if is("ROLLBACK") {
                            Some(Verb::Rollback)
                        } else if is("VACUUM") || is("PRAGMA") {
                            Some(Verb::Alone)
                        } else if is("SELECT")
                            || is("INSERT")
                            || is("REPLACE")
                            || is("CREATE")
                            || is("EXPLAIN")
                            || is("VALUES")
                        {
                            Some(Verb::Other)
                        } else {
                            // What comes before the verb, such as `WITH a AS (…)`, or `ALTER TABLE a` before its `DROP`.
                            is_altered |= is("ALTER");
                            None
                        };
                    }
                    Some(_) => has_where |= is("WHERE"),
                }
            }
            _ => {}
        }
    }
    let verb = verb.unwrap_or(Verb::Other);
    let is_all = matches!(verb, Verb::Delete | Verb::Update) && !has_where;
    if is_altered && verb != Verb::Drop {
        return (Verb::Other, false);
    }
    (verb, is_all)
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
