//! The pages of a PDF as someone arranges them, before anything is made of it.

use fg_pdf::Page;
use std::collections::BTreeSet;

/// How often it can be taken back.
const STEPS: usize = 100;

/// The way the chosen pages go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Way {
    Before,
    After,
}

/// How a PDF is split.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Split {
    /// Into parts of so many pages, the last with what is left.
    Every(usize),
    /// Before each chosen page.
    Before,
}

/// How a page is clicked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Click {
    /// With Ctrl: it alone is chosen or not.
    pub(super) toggles: bool,
    /// With Shift: all from the one before.
    pub(super) extends: bool,
}

/// They.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Sheet {
    pages: Vec<Page>,
    /// By their places.
    chosen: BTreeSet<usize>,
    /// The place the keys are at.
    at: usize,
    /// Where a stretch began.
    anchor: usize,
    before: Vec<(Vec<Page>, BTreeSet<usize>)>,
}

impl Sheet {
    pub(super) fn new(count: usize) -> Self {
        Self {
            pages: (0..count).map(|at| Page { at, turns: 0 }).collect(),
            ..Self::default()
        }
    }

    pub(super) fn pages(&self) -> &[Page] {
        &self.pages
    }

    pub(super) fn at(&self) -> usize {
        self.at
    }

    pub(super) fn is_chosen(&self, place: usize) -> bool {
        self.chosen.contains(&place)
    }

    pub(super) fn chosen(&self) -> usize {
        self.chosen.len()
    }

    /// Whether it is another PDF than the file.
    pub(super) fn is_changed(&self, count: usize) -> bool {
        *self.pages != *Self::new(count).pages
    }

    pub(super) fn click(&mut self, place: usize, click: Click) {
        if place >= self.pages.len() {
            return;
        }
        if click.extends {
            if !click.toggles {
                self.chosen.clear();
            }
            self.chosen.extend(self.anchor.min(place)..=self.anchor.max(place));
        } else {
            if click.toggles {
                if !self.chosen.remove(&place) {
                    self.chosen.insert(place);
                }
            } else {
                self.chosen = BTreeSet::from([place]);
            }
            self.anchor = place;
        }
        self.at = place;
    }

    pub(super) fn choose_all(&mut self) {
        self.chosen = (0..self.pages.len()).collect();
    }

    /// Goes `by` places on from where the keys are, as an arrow does.
    pub(super) fn step(&mut self, by: isize, extends: bool) {
        let last = self.pages.len().saturating_sub(1);
        let to = self.at.saturating_add_signed(by).min(last);
        self.click(
            to,
            Click {
                toggles: false,
                extends,
            },
        );
    }

    fn remember(&mut self) {
        if self.before.len() == STEPS {
            self.before.remove(0);
        }
        self.before.push((self.pages.clone(), self.chosen.clone()));
    }

    pub(super) fn can_undo(&self) -> bool {
        !self.before.is_empty()
    }

    /// Takes the last change back.
    pub(super) fn undo(&mut self) {
        if let Some((pages, chosen)) = self.before.pop() {
            self.pages = pages;
            self.chosen = chosen;
            self.settle();
        }
    }

    /// Has the keys be where there is a page.
    fn settle(&mut self) {
        let last = self.pages.len().saturating_sub(1);
        let first = self.chosen.first().copied().unwrap_or(self.at);
        self.at = first.min(last);
        self.anchor = self.at;
    }

    /// Turns the chosen pages so many quarters to the right.
    pub(super) fn turn(&mut self, quarters: u8) {
        if self.chosen.is_empty() {
            return;
        }
        self.remember();
        for &place in &self.chosen {
            if let Some(page) = self.pages.get_mut(place) {
                page.turns = (page.turns + quarters) % 4;
            }
        }
    }

    /// Whether they can go that way.
    pub(super) fn can_shift(&self, way: Way) -> bool {
        // All at the end already.
        let end = match way {
            Way::Before => 0..self.chosen.len(),
            Way::After => self.pages.len() - self.chosen.len()..self.pages.len(),
        };
        !self.chosen.is_empty() && !end.eq(self.chosen.iter().copied())
    }

    /// Brings the chosen pages one place on, those that lie apart together.
    pub(super) fn shift(&mut self, way: Way) {
        if !self.can_shift(way) {
            return;
        }
        let (Some(&first), Some(&last)) = (self.chosen.first(), self.chosen.last()) else {
            return;
        };
        let is_together = last - first + 1 == self.chosen.len();
        self.put(match way {
            Way::Before if is_together => first - 1,
            Way::Before => first,
            Way::After if is_together => last + 2,
            Way::After => last + 1,
        });
    }

    /// Puts the chosen pages before the one at `gap`.
    pub(super) fn put(&mut self, gap: usize) {
        if self.chosen.is_empty() {
            return;
        }
        let mut order: Vec<usize> = (0..self.pages.len())
            .filter(|place| !self.chosen.contains(place))
            .collect();
        let to = order.iter().take_while(|&&place| place < gap).count();
        order.splice(to..to, self.chosen.iter().copied());
        if order.is_sorted() {
            return;
        }
        self.remember();
        self.pages = order
            .iter()
            .filter_map(|&place| self.pages.get(place).copied())
            .collect();
        self.chosen = (to..to + self.chosen.len()).collect();
        self.settle();
    }

    /// Whether the chosen pages can go: one at least has to stay.
    pub(super) fn can_delete(&self) -> bool {
        !self.chosen.is_empty() && self.chosen.len() < self.pages.len()
    }

    pub(super) fn delete(&mut self) {
        if !self.can_delete() {
            return;
        }
        self.remember();
        let next = self.chosen.first().copied().unwrap_or(0);
        let left = self
            .pages
            .iter()
            .enumerate()
            .filter(|(place, _)| !self.chosen.contains(place));
        self.pages = left.map(|(_, page)| *page).collect();
        self.chosen.clear();
        self.at = next;
        self.settle();
    }

    /// The chosen pages, for a file of their own.
    pub(super) fn picked(&self) -> Vec<Page> {
        self.chosen
            .iter()
            .filter_map(|&place| self.pages.get(place).copied())
            .collect()
    }

    /// The parts, if there are at least two.
    pub(super) fn parts(&self, split: Split) -> Option<Vec<Vec<Page>>> {
        let parts: Vec<Vec<Page>> = match split {
            Split::Every(count) => self.pages.chunks(count.max(1)).map(<[Page]>::to_vec).collect(),
            Split::Before => {
                let mut parts: Vec<Vec<Page>> = Vec::new();
                for (place, page) in self.pages.iter().enumerate() {
                    match parts.last_mut() {
                        Some(part) if !self.chosen.contains(&place) => part.push(*page),
                        _ => parts.push(vec![*page]),
                    }
                }
                parts
            }
        };
        (parts.len() > 1).then_some(parts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pages by their numbers in the file, the chosen in brackets, and each turn as a dash.
    fn seen(sheet: &Sheet) -> String {
        let one = |(place, page): (usize, &Page)| {
            let says = format!("{}{}", page.at, "'".repeat(page.turns.into()));
            if sheet.is_chosen(place) {
                format!("[{says}]")
            } else {
                says
            }
        };
        sheet.pages().iter().enumerate().map(one).collect::<Vec<_>>().join(" ")
    }

    const PLAIN: Click = Click {
        toggles: false,
        extends: false,
    };
    const CTRL: Click = Click {
        toggles: true,
        extends: false,
    };
    const SHIFT: Click = Click {
        toggles: false,
        extends: true,
    };

    fn with(count: usize, chosen: &[usize]) -> Sheet {
        let mut sheet = Sheet::new(count);
        for &place in chosen {
            sheet.click(place, CTRL);
        }
        sheet
    }

    #[test]
    fn clicks_choose_as_in_a_list_of_files() {
        let mut sheet = Sheet::new(5);
        for (place, click, expected) in [
            (1, PLAIN, "0 [1] 2 3 4"),
            (3, SHIFT, "0 [1] [2] [3] 4"),
            (0, SHIFT, "[0] [1] 2 3 4"),
            (4, CTRL, "[0] [1] 2 3 [4]"),
            (0, CTRL, "0 [1] 2 3 [4]"),
            (2, PLAIN, "0 1 [2] 3 4"),
            (9, PLAIN, "0 1 [2] 3 4"),
        ] {
            sheet.click(place, click);
            assert_eq!(seen(&sheet), expected);
        }
        sheet.step(1, true);
        assert_eq!(seen(&sheet), "0 1 [2] [3] 4");
        sheet.step(-9, false);
        assert_eq!(seen(&sheet), "[0] 1 2 3 4");
    }

    #[test]
    fn pages_move_one_place_until_the_end() {
        let mut sheet = with(5, &[1, 2]);
        sheet.shift(Way::After);
        assert_eq!(seen(&sheet), "0 3 [1] [2] 4");
        sheet.shift(Way::After);
        assert!(!sheet.can_shift(Way::After));
        sheet.shift(Way::After);
        assert_eq!(seen(&sheet), "0 3 4 [1] [2]");
        let mut apart = with(5, &[1, 3]);
        apart.shift(Way::Before);
        assert_eq!(seen(&apart), "0 [1] [3] 2 4");
        apart.shift(Way::Before);
        assert_eq!(seen(&apart), "[1] [3] 0 2 4");
        assert!(!apart.can_shift(Way::Before) && !with(3, &[]).can_shift(Way::After));
    }

    #[test]
    fn dragged_pages_go_into_the_gap() {
        for (chosen, gap, expected) in [
            (&[0, 3][..], 2, "1 [0] [3] 2 4"),
            (&[2], 5, "0 1 3 4 [2]"),
            (&[2], 0, "[2] 0 1 3 4"),
            (&[2], 3, "0 1 [2] 3 4"),
        ] {
            let mut sheet = with(5, chosen);
            sheet.put(gap);
            assert_eq!(seen(&sheet), expected);
            assert_eq!(
                sheet.can_undo(),
                expected != "0 1 [2] 3 4",
                "what stays as it was is no step"
            );
        }
    }

    #[test]
    fn everything_can_be_taken_back() {
        let mut sheet = with(4, &[1, 2]);
        sheet.turn(3);
        sheet.turn(2);
        assert_eq!(seen(&sheet), "0 [1'] [2'] 3");
        sheet.delete();
        assert_eq!(seen(&sheet), "0 3");
        assert_eq!(sheet.at(), 1);
        sheet.undo();
        sheet.undo();
        assert_eq!(seen(&sheet), "0 [1'''] [2'''] 3");
        sheet.undo();
        assert!(!sheet.is_changed(4) && !sheet.can_undo());
    }

    #[test]
    fn a_page_has_to_stay() {
        let mut sheet = Sheet::new(3);
        sheet.choose_all();
        sheet.delete();
        assert_eq!(seen(&sheet), "[0] [1] [2]");
    }

    #[test]
    fn parts_begin_where_they_should() {
        let parts = |sheet: &Sheet, split| {
            let parts = sheet.parts(split)?;
            Some(
                parts
                    .iter()
                    .map(|part| part.iter().map(|page| page.at).collect::<Vec<_>>())
                    .collect::<Vec<_>>(),
            )
        };
        let sheet = with(5, &[2, 4]);
        assert_eq!(
            parts(&sheet, Split::Every(2)),
            Some(vec![vec![0, 1], vec![2, 3], vec![4]])
        );
        assert_eq!(
            parts(&sheet, Split::Before),
            Some(vec![vec![0, 1], vec![2, 3], vec![4]])
        );
        assert_eq!(parts(&sheet, Split::Every(5)), None);
        assert_eq!(
            parts(&with(5, &[0]), Split::Before),
            None,
            "before the first there is nothing"
        );
        assert_eq!(sheet.picked().len(), 2);
    }
}
