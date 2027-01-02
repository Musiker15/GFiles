//! Letters without their accents, so that `resume` finds `résumé`.
//!
//! What was typed decides: a letter typed without an accent is found with any, and one typed with an accent is found as
//! it was typed. An accent may be part of its letter or a mark of its own after it, as names from a Mac have them. Which
//! mark it is isn't looked at then: any is taken for the accent that was typed.
//! Letters that stand for two (`æ`, `ß`) are letters of their own.

use std::sync::LazyLock;

/// The small letters with an accent, by the letter they are without it.
const ACCENTED: &[(char, &str)] = &[
    ('a', "àáâãäåāăąǎǟǡǻȁȃȧḁạảấầẩẫậắằẳẵặ"),
    ('b', "ƀḃḅḇ"),
    ('c', "çćĉċčḉ"),
    ('d', "ðďđḋḍḏḑḓ"),
    ('e', "èéêëēĕėęěȅȇȩḕḗḙḛḝẹẻẽếềểễệ"),
    ('f', "ḟ"),
    ('g', "ĝğġģǧǵḡ"),
    ('h', "ĥħȟḣḥḧḩḫẖ"),
    ('i', "ìíîïĩīĭįıǐȉȋḭḯỉị"),
    ('j', "ĵǰ"),
    ('k', "ķǩḱḳḵ"),
    ('l', "ĺļľłḷḹḻḽ"),
    ('m', "ḿṁṃ"),
    ('n', "ñńņňǹṅṇṉṋ"),
    ('o', "òóôõöøōŏőơǒǫǭǿȍȏȫȭȯȱṍṏṑṓọỏốồổỗộớờởỡợ"),
    ('p', "ṕṗ"),
    ('r', "ŕŗřȑȓṙṛṝṟ"),
    ('s', "śŝşšșṡṣṥṧṩ"),
    ('t', "ţťŧțṫṭṯṱẗ"),
    ('u', "ùúûüũūŭůűųưǔǖǘǚǜȕȗṳṵṷṹṻụủứừửữự"),
    ('v', "ṽṿ"),
    ('w', "ŵẁẃẅẇẉẘ"),
    ('x', "ẋẍ"),
    ('y', "ýÿŷȳẏẙỳỵỷỹ"),
    ('z', "źżžẑẓẕ"),
    ('α', "άἀἁἂἃἄἅἆἇὰ\u{1f71}ᾀᾁᾂᾃᾄᾅᾆᾇᾰᾱᾲᾳᾴᾶᾷ"),
    ('ε', "έἐἑἒἓἔἕὲ\u{1f73}"),
    ('η', "ήἠἡἢἣἤἥἦἧὴ\u{1f75}ᾐᾑᾒᾓᾔᾕᾖᾗῂῃῄῆῇ"),
    ('ι', "ΐίϊἰἱἲἳἴἵἶἷὶ\u{1f77}\u{1fbe}ῐῑῒ\u{1fd3}ῖῗ"),
    ('ο', "όὀὁὂὃὄὅὸ\u{1f79}"),
    ('ρ', "ῤῥ"),
    ('υ', "ΰϋύὐὑὒὓὔὕὖὗὺ\u{1f7b}ῠῡῢ\u{1fe3}ῦῧ"),
    ('ω', "ώὠὡὢὣὤὥὦὧὼ\u{1f7d}ᾠᾡᾢᾣᾤᾥᾦᾧῲῳῴῶῷ"),
    ('е', "ё"),
];

/// One past the last character that [`ACCENTED`] has.
const END: usize = 0x2000;

/// Each character below [`END`] without its accent.
static PLAIN: LazyLock<Vec<char>> = LazyLock::new(|| {
    let mut plain: Vec<char> = (0..).take(END).map(|n| char::from_u32(n).unwrap_or_default()).collect();
    for &(letter, accented) in ACCENTED {
        for c in accented.chars() {
            if let Some(slot) = plain.get_mut(c as usize) {
                *slot = letter;
            }
        }
    }
    plain
});

/// Whether `c` is an accent of its own, which belongs to the letter before it.
#[must_use]
pub fn is_accent(c: char) -> bool {
    matches!(c, '\u{300}'..='\u{36f}')
}

/// The small letter `c` without its accent. Any other character is itself.
#[must_use]
pub fn plain(c: char) -> char {
    PLAIN.get(c as usize).copied().unwrap_or(c)
}

/// `text`, in lower case, without its accents.
#[must_use]
pub fn plain_text(text: &str) -> String {
    text.chars().filter(|&c| !is_accent(c)).map(plain).collect()
}

/// Whether the letter `typed` is found in the letter `found`. `typed` is in lower case, and `found` too unless it is ASCII.
#[must_use]
pub fn is_found_in(typed: char, found: char) -> bool {
    typed == found.to_ascii_lowercase() || typed == plain(found)
}

/// Whether the letter `typed`, which has an accent, is `found`, a letter without one that has a mark after it.
#[must_use]
pub fn is_found_marked(typed: char, found: char) -> bool {
    let letter = plain(typed);
    letter != typed && letter == found.to_ascii_lowercase()
}

/// Whether `text` starts with `typed`, its accents aside where none was typed.
fn starts(text: &str, typed: &str) -> bool {
    let mut text = text.chars();
    typed.chars().all(|t| {
        // An accent nobody typed is passed over.
        text.find(|&c| c == t || !is_accent(c)).is_some_and(|c| {
            let is_marked = || text.clone().next().is_some_and(is_accent);
            is_found_in(t, c) || (is_found_marked(t, c) && is_marked())
        })
    })
}

/// Whether `text` has a letter that isn't compared as it is: an ASCII capital, or one that is another without its accent.
fn has_others(text: &str) -> bool {
    text.chars()
        .any(|c| c.is_ascii_uppercase() || is_accent(c) || plain(c) != c)
}

/// Where `typed`, in lower case, is in `name`, as characters from and to, ignoring case and accents as [`is_in`] does.
#[must_use]
pub fn place_in(typed: &str, name: &str) -> Option<(usize, usize)> {
    // One character each (a lower case can be longer), so that the places stay the name's.
    let name: Vec<char> = name.chars().map(|c| c.to_lowercase().next().unwrap_or(c)).collect();
    (0..name.len()).find_map(|from| {
        let mut to = from;
        for t in typed.chars() {
            while name.get(to).is_some_and(|&c| c != t && is_accent(c)) {
                to += 1;
            }
            let found = *name.get(to)?;
            to += 1;
            let is_marked = name.get(to).copied().is_some_and(is_accent);
            if !(is_found_in(t, found) || is_marked && is_found_marked(t, found)) {
                return None;
            }
        }
        while name.get(to).copied().is_some_and(is_accent) {
            to += 1;
        }
        (to > from).then_some((from, to))
    })
}

/// Whether `typed`, in lower case, is somewhere in `text`, which is in lower case too but for its ASCII letters.
#[must_use]
pub fn is_in(typed: &str, text: &str) -> bool {
    // Most texts have no accent and no capital, and need no second look.
    text.contains(typed)
        || has_others(text)
            && text
                .char_indices()
                .any(|(at, _)| text.get(at..).is_some_and(|rest| starts(rest, typed)))
}

/// A regular expression for the typed letter `c` with any accent, to be used ignoring case or on text in lower case. None
/// for what is no letter.
#[must_use]
pub fn letter_pattern(c: char) -> Option<String> {
    const ACCENTS: &str = r"[\x{300}-\x{36f}]*";
    if !c.is_alphabetic() {
        return None;
    }
    if c == 'İ' {
        // Its small letter is two characters, and ignoring case doesn't make it an i.
        return Some(r"(?:İ|i\x{307})".into());
    }
    let small = c.to_lowercase().next().unwrap_or(c);
    Some(match ACCENTED.iter().find(|(letter, _)| *letter == small) {
        Some(('i', accented)) => format!("[{c}{accented}İ]{ACCENTS}"),
        Some((_, accented)) => format!("[{c}{accented}]{ACCENTS}"),
        None if plain(small) != small => format!(r"(?:{c}{ACCENTS}|{}[\x{{300}}-\x{{36f}}]+)", plain(small)),
        None => format!("{c}{ACCENTS}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_typed_without_accents_is_found_with_any() {
        for (typed, text) in [
            ("resume", "mein résumé.pdf"),
            ("muller", "müller"),
            ("lodz", "łódź"),
            ("nguyen", "nguyễn văn"),
            ("istanbul", "i\u{307}stanbul"),
            ("resume", "re\u{301}sume\u{301}.pdf"),
            ("ελλαδα", "ελλάδα"),
            ("елка", "ёлка"),
            ("resume", "RESUME"),
            ("", "x"),
        ] {
            assert!(is_in(typed, text), "{typed} in {text}");
        }
    }

    #[test]
    fn a_typed_accent_is_found_as_typed() {
        assert!(is_in("résume", "résumé"), "the other letter has none typed");
        assert!(is_in("e\u{301}", "re\u{301}sume"));
        assert!(
            is_in("résumé", "mein re\u{301}sume\u{301}.pdf"),
            "with marks of its own"
        );
        assert!(!is_in("résumé", "re\u{301}sume.pdf"), "one is missing");
        for (typed, text) in [
            ("résumé", "resume"),
            ("résumé", "rèsumè"),
            ("müller", "muller"),
            ("strasse", "straße"),
            ("resume", "résum"),
            ("sume", "s\u{301}\u{301}"),
            ("e\u{301}", "re"),
        ] {
            assert!(!is_in(typed, text), "{typed} in {text}");
        }
    }

    #[test]
    fn each_accented_letter_is_a_small_one_within_the_table() {
        for &(letter, accented) in ACCENTED {
            assert_eq!(plain(letter), letter, "a letter without an accent stays");
            for c in accented.chars() {
                assert!((c as usize) < END && c.to_lowercase().eq([c]), "{c}");
                assert_eq!(plain(c), letter, "{c}");
            }
        }
        assert_eq!(plain_text("re\u{301}sumé æß 漢"), "resume æß 漢");
    }

    #[test]
    fn a_pattern_is_for_letters_alone() {
        assert_eq!(letter_pattern('.'), None);
        assert_eq!(letter_pattern('7'), None);
        assert_eq!(letter_pattern('q').as_deref(), Some(r"q[\x{300}-\x{36f}]*"));
        assert!(letter_pattern('E').is_some_and(|p| p.starts_with("[Eèé")));
        // A capital that is no i for an expression that ignores case.
        assert!(letter_pattern('i').is_some_and(|p| p.contains('İ')));
        assert_eq!(letter_pattern('İ').as_deref(), Some(r"(?:İ|i\x{307})"));
    }

    #[test]
    fn the_place_of_a_word_is_counted_in_the_names_characters() {
        assert_eq!(place_in("resume", "Mein Résumé.pdf"), Some((5, 11)));
        assert_eq!(place_in("resume", "Re\u{301}sume\u{301}.pdf"), Some((0, 8)));
        assert_eq!(place_in("stanbul", "İstanbul"), Some((1, 8)));
        assert_eq!(place_in("résumé", "resume"), None);
        assert_eq!(place_in("résumé", "x Re\u{301}sume\u{301}.pdf"), Some((2, 10)));
        assert_eq!(place_in("", "x"), None);
    }
}
