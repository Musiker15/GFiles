//! Tabs of the same name, told apart: behind each stands the nearest folder that the others aren't in, as in
//! "src · GFiles" and "src · website".

use glint_model::location::Location;

/// The folders that `location` is in, the nearest first.
fn around(location: &Location) -> Vec<String> {
    if !location.is_folder_path() {
        return Vec::new();
    }
    let text = location.text();
    let parts = text.split(['\\', '/']).filter(|part| !part.is_empty());
    let mut parts: Vec<String> = parts.map(str::to_owned).collect();
    parts.pop();
    parts.reverse();
    parts
}

/// What stands behind the name of each of `tabs`: nothing for one whose name no other has, nor for one whose folder is
/// open in the others of its name too.
#[must_use]
pub fn told_apart(tabs: &[(String, Location)]) -> Vec<Option<String>> {
    let low = |text: &String| text.to_lowercase();
    let all: Vec<(String, Vec<String>)> = tabs.iter().map(|(name, at)| (low(name), around(at))).collect();
    let is_in = |of: &[String], folders: &[String]| {
        let first = folders.iter().map(low).chain([String::new()]);
        of.iter().map(low).zip(first).all(|(a, b)| a == b)
    };
    // How many folders above it tell each from the others.
    let near: Vec<Option<usize>> = all
        .iter()
        .map(|(name, folders)| {
            let others: Vec<&Vec<String>> = all
                .iter()
                .filter(|(other, at)| other == name && !(at.len() == folders.len() && is_in(folders, at)))
                .map(|(_, at)| at)
                .collect();
            if others.is_empty() {
                return None;
            }
            let apart = (1..=folders.len()).find(|&near| !others.iter().any(|at| is_in(&folders[..near], at)));
            // One whose folders the other has too, and more, ends at its drive.
            Some(apart.unwrap_or(folders.len())).filter(|near| *near > 0)
        })
        .collect();
    let farthest = |at: usize| near[at].map(|near| low(&all[at].1[near - 1]));
    (0..all.len())
        .map(|at| {
            let (name, folders) = &all[at];
            let near = near[at]?;
            // Folders of one name at different heights: then those below it are said too.
            let same = |other: usize| {
                let (of, theirs) = &all[other];
                let same_place = theirs.len() == folders.len() && is_in(folders, theirs);
                of == name && !same_place && farthest(other) == farthest(at)
            };
            if !(0..all.len()).any(same) {
                return folders.get(near - 1).cloned();
            }
            let whole: Vec<&str> = folders[..near].iter().rev().map(String::as_str).collect();
            Some(whole.join("\\"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn behind(paths: &[&str]) -> Vec<String> {
        let named = |path: &&str| {
            let at = Location::parse(path);
            (at.base_name().into_owned(), at)
        };
        let tabs: Vec<(String, Location)> = paths.iter().map(named).collect();
        told_apart(&tabs).into_iter().map(Option::unwrap_or_default).collect()
    }

    #[test]
    fn only_tabs_of_the_same_name_say_more() {
        assert_eq!(behind(&["C:\\a\\src", "C:\\b\\doc"]), ["", ""]);
        assert_eq!(behind(&["C:\\a\\src", "C:\\b\\SRC", "C:\\b\\doc"]), ["a", "b", ""]);
    }

    #[test]
    fn the_nearest_folder_that_differs_is_told() {
        assert_eq!(behind(&["C:\\a\\x\\src", "C:\\b\\x\\src"]), ["a", "b"]);
        // Two of the three are in folders of one name.
        assert_eq!(
            behind(&["C:\\a\\x\\src", "C:\\b\\x\\src", "C:\\a\\y\\src"]),
            ["a", "b", "y"]
        );
        // One right on a drive.
        assert_eq!(behind(&["C:\\src", "C:\\a\\src"]), ["C:", "a"]);
        assert_eq!(behind(&["C:\\src", "D:\\src"]), ["C:", "D:"]);
        assert_eq!(behind(&["C:\\a\\src", "D:\\b\\a\\src"]), ["C:", "b"]);
        assert_eq!(behind(&["\\\\nas\\one\\src", "\\\\nas\\two\\src"]), ["one", "two"]);
    }

    #[test]
    fn no_two_tabs_get_the_same_words() {
        assert_eq!(
            behind(&["C:\\a\\x\\src", "C:\\b\\x\\src", "C:\\q\\a\\src"]),
            ["a\\x", "b", "a"]
        );
    }

    #[test]
    fn one_folder_open_twice_has_nothing_to_tell() {
        assert_eq!(behind(&["C:\\a\\src", "c:\\A\\src"]), ["", ""]);
        assert_eq!(behind(&["C:\\a\\src", "C:\\a\\src", "C:\\b\\src"]), ["a", "a", "b"]);
        assert_eq!(behind(&["::thispc", "::thispc"]), ["", ""]);
    }
}
