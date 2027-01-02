//! Columns as wide as what is in them: on a double-click on an edge, for all of them from the header's menu, and by
//! themselves where the settings say so.
//!
//! Only where an app offers every column ([`Habits::all_columns`](glint_model::habits::Habits::all_columns)): Glint's
//! double-click takes a dragged width back.

use super::{FileList, Frame, Track, cells, layout, row_height};
use crate::components::row_facts::{column_name, media_cells};
use crate::kit::prelude::*;
use crate::{i18n, state, theme};
use glint_model::columns::ColumnId;
use glint_model::entries::FileEntry;
use glint_model::file_types::type_label;
use glint_model::format::{format_date_shared, format_size};
use glint_model::habits::habits;
use glint_model::num::saturating_usize;
use glint_model::props::PropOrder;
use glint_model::store::Column;
use gpui_kit::TextRun;
use std::collections::{HashMap, HashSet};
use std::time::Duration;

/// How many lines are looked at, from the first in view.
const MOST_LINES: usize = 2000;

/// How many texts of a column are measured: the longest by their letters. The widest is among them.
const MOST_MEASURED: usize = 5;

/// What a column has around its text, in px: the header's arrow, and air.
const AROUND: f32 = 36.;

/// How long the rows must have stood still before the columns make themselves fit.
const STILL_FOR: Duration = Duration::from_millis(250);

/// The widths the columns gave themselves in the folder shown. They are never saved.
#[derive(Default)]
pub(super) struct Fitted {
    widths: HashMap<Column, f32>,
    /// Those that were dragged here since: they stay as they were let go.
    dragged: HashSet<Column>,
    /// Waits for the rows to stand still.
    waiting: Option<Task<()>>,
    /// The rows, or what they say, changed since the last time.
    due: bool,
    /// How wide the list was then.
    list: f32,
}

impl Fitted {
    /// Another folder is shown.
    pub(super) fn forget(&mut self) {
        *self = Self {
            due: true,
            ..Self::default()
        };
    }

    /// There is something new to fit.
    pub(super) fn changed(&mut self) {
        self.due = true;
    }

    /// `column` was given a width by hand.
    pub(super) fn dragged(&mut self, column: Column) {
        self.dragged.insert(column);
    }

    /// The width `column` gave itself, unless it was dragged since.
    pub(super) fn width(&self, column: Column) -> Option<f32> {
        self.widths
            .get(&column)
            .copied()
            .filter(|_| !self.dragged.contains(&column))
    }
}

/// How wide the widest of `texts` is, by measuring only the longest few of them. 0 for none.
pub(super) fn widest<T: AsRef<str>>(texts: impl IntoIterator<Item = T>, measure: impl Fn(&str) -> f32) -> f32 {
    let mut longest: Vec<(usize, T)> = Vec::with_capacity(MOST_MEASURED + 1);
    for text in texts {
        let letters = text.as_ref().chars().count();
        if letters == 0 || (longest.len() == MOST_MEASURED && longest.last().is_some_and(|last| last.0 >= letters)) {
            continue;
        }
        let at = longest.partition_point(|one| one.0 >= letters);
        longest.insert(at, (letters, text));
        longest.truncate(MOST_MEASURED);
    }
    longest
        .iter()
        .map(|(_, text)| measure(text.as_ref()))
        .fold(0., f32::max)
}

/// What a column's width goes by.
enum Content {
    Texts(Vec<String>),
    /// What is no text, in px.
    Wide(f32),
}

impl FileList {
    /// Makes `only` these columns, or all that are shown, as wide as what is in them, and keeps that as a dragged width
    /// is kept.
    pub(super) fn fit_columns(&mut self, only: Option<&[ColumnId]>, window: &Window, cx: &mut Context<Self>) {
        let widths = self.fitting(only, window, cx);
        for (column, _) in &widths {
            self.fitted.dragged(*column);
        }
        state::update(cx, |settings| {
            for (column, width) in widths {
                settings.columns.set(column, Some(f64::from(width)));
            }
        });
        cx.notify();
    }

    /// Where the settings say so, makes the columns fit once the rows and the list's width have stood still for a moment.
    pub(super) fn fit_by_itself(&mut self, window: &Window, cx: &mut Context<Self>) {
        if !habits().all_columns || !state::settings(cx).list.fit_columns {
            self.fitted.widths.clear();
            return;
        }
        let list = self.width.get();
        if (list - self.fitted.list).abs() > 0.5 {
            if list < self.fitted.list {
                // What fitted a wider list could push a column out of this one.
                self.fitted.widths.clear();
            }
            self.fitted.list = list;
            self.fitted.due = true;
        }
        if !std::mem::take(&mut self.fitted.due) {
            return;
        }
        let still = cx.background_executor().timer(STILL_FOR);
        // The one before, if it still waits, ends with its task.
        self.fitted.waiting = Some(cx.spawn_in(window, async move |this, cx| {
            still.await;
            this.update_in(cx, |this, window, cx| {
                let widths = this.fitting(None, window, cx);
                this.fitted.widths.extend(widths);
                cx.notify();
            })
            .ok();
        }));
    }

    /// The widths that fit, of `only` these columns or of all that are shown. A column with nothing in it has none.
    fn fitting(&self, only: Option<&[ColumnId]>, window: &Window, cx: &App) -> Vec<(Column, f32)> {
        let frame = &*self.frame;
        let row = f32::from(row_height().to_pixels(window.rem_size())).max(1.);
        let first = saturating_usize((self.scroll_top() / row).floor());
        let shown = frame.tracks.iter().filter_map(|track| match track {
            Track::Column { id, .. } => Some(*id),
            Track::Name | Track::Where => None,
        });
        let shown = shown.filter(|id| only.is_none_or(|only| only.contains(id)));
        let mut font = window.text_style().font();
        font.family = theme::ui_font(cx);
        let measure = |text: &str, weight: FontWeight| {
            let mut font = font.clone();
            font.weight = weight;
            let run = TextRun {
                len: text.len(),
                font,
                color: black(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let size = theme::size::XS.to_pixels(window.rem_size());
            let line = window
                .text_system()
                .shape_line(text.to_owned().into(), size, &[run], None);
            f32::from(line.width)
        };
        let fits = |id: ColumnId| {
            let lines = first..first.saturating_add(MOST_LINES);
            let inside = match self.content(id, frame, cells::entries_on(&frame.rows, lines), window, cx) {
                Content::Texts(texts) => widest(texts, |text| measure(text, FontWeight::NORMAL)),
                Content::Wide(wide) => wide,
            };
            let head = measure(&column_name(id, cx), FontWeight::MEDIUM);
            (inside > 0.).then(|| (id.def().width, layout::clamp_width((inside.max(head) + AROUND).ceil())))
        };
        let widths: Vec<_> = shown.filter_map(fits).collect();
        self.with_room(widths, window, cx)
    }

    /// `widths` made so narrow that every column still has its place beside the name, if it had one before.
    fn with_room(&self, mut widths: Vec<(Column, f32)>, window: &Window, cx: &App) -> Vec<(Column, f32)> {
        if self.keeps_columns(cx) {
            // Those that don't fit are scrolled to.
            return widths;
        }
        let now = |track: &Track| match *track {
            Track::Column { id, width } => Some((id.def().width, f32::from(width))),
            Track::Name | Track::Where => None,
        };
        let now: Vec<(Column, f32)> = self.frame.tracks.iter().filter_map(now).collect();
        let room = self.width.get() - layout::NAME_ROOM * f32::from(window.rem_size());
        let with = |widths: &[(Column, f32)]| -> f32 {
            let of =
                |(column, now): &(Column, f32)| widths.iter().find(|(own, _)| own == column).map_or(*now, |own| own.1);
            now.iter().map(of).sum()
        };
        let mut over = with(&widths) - room;
        widths.sort_by(|a, b| b.1.total_cmp(&a.1));
        // The widest gives first, and none gives more than it gains.
        for (column, width) in &mut widths {
            if over <= 0. {
                break;
            }
            let was = now.iter().find(|(own, _)| own == column).map_or(*width, |own| own.1);
            let gives = over.min((*width - was).max(0.));
            *width = (*width - gives).floor();
            over -= gives;
        }
        widths
    }

    /// What the column `id` has in the rows of `entries`. What their files say is what was read so far.
    fn content<'a>(
        &self,
        id: ColumnId,
        frame: &Frame,
        entries: impl Iterator<Item = &'a FileEntry>,
        window: &Window,
        cx: &App,
    ) -> Content {
        let facts = self.facts.read(cx);
        let key = &frame.facts_key;
        let rem = f32::from(window.rem_size());
        let media = |entry| media_cells(entry, facts.media_of(key, entry));
        let marks = |entry: &FileEntry| {
            let marks = facts.marks_of(key, &entry.path).filter(|marks| !marks.is_empty())?;
            Some(cells::row_marks(marks, &state::settings(cx).labels))
        };
        let of_marks = |of: fn(&cells::RowMarks) -> Option<String>, entries| -> Vec<String> {
            Iterator::filter_map(entries, |entry| of(&marks(entry)?)).collect()
        };
        let mut entries = entries;
        let texts = match id {
            ColumnId::Modified | ColumnId::Deleted if entries.any(|entry| entry.modified != 0) => dates(frame.now),
            ColumnId::Created if entries.any(|entry| entry.created != 0) => dates(frame.now),
            ColumnId::Taken if entries.any(|entry| !media(entry).taken.is_empty()) => dates(frame.now),
            ColumnId::Type => entries.map(type_label).collect(),
            ColumnId::Size => {
                let sizes = frame.sizes.as_ref();
                let measuring = sizes.is_some_and(|sizes| sizes.measuring);
                let size_of = |entry| cells::size_of(entry, frame.source.located(), frame.sizes_for(entry));
                entries
                    .map(|entry| cells::size_words(entry, size_of(entry), measuring))
                    .collect()
            }
            ColumnId::Dimensions => entries.map(|entry| media(entry).dimensions).collect(),
            ColumnId::Duration => entries.map(|entry| media(entry).duration).collect(),
            ColumnId::Artist => entries.map(|entry| media(entry).artist).collect(),
            ColumnId::Album => entries.map(|entry| media(entry).album).collect(),
            ColumnId::Label => of_marks(|marks| Some(marks.label.as_ref()?.name.clone()), entries),
            ColumnId::Comment => of_marks(
                |marks| Some(cells::first_line(marks.comment.as_ref()?).to_owned()),
                entries,
            ),
            ColumnId::Tags => {
                let wide = |entry| marks(entry).map(|marks| cells::chips_wide(&marks.tags) * rem);
                return Content::Wide(entries.filter_map(wide).fold(0., f32::max));
            }
            // The mark is narrower than any head.
            ColumnId::Sync => return Content::Wide(1.),
            ColumnId::Path | ColumnId::Origin => entries.filter_map(|entry| cells::text_of(id, entry, None)).collect(),
            ColumnId::Property(prop) => {
                let mut said = entries.filter_map(|entry| facts.prop_of(key, entry, prop)).peekable();
                if said
                    .peek()
                    .is_some_and(|value| matches!(value.order, PropOrder::Time(_)))
                {
                    dates(frame.now)
                } else {
                    said.map(|value| match value.order {
                        PropOrder::Bytes(bytes) => format_size(bytes),
                        _ => value.text.to_string(),
                    })
                    .collect()
                }
            }
            ColumnId::Modified | ColumnId::Deleted | ColumnId::Created | ColumnId::Taken => Vec::new(),
        };
        Content::Texts(texts)
    }
}

/// The widest dates there are: a late evening at the end of each month of a year, as they are written now. A list that
/// is scrolled needs no other width for them.
fn dates(now: i64) -> Vec<String> {
    const DAY: i64 = 86_400_000;
    // 28 January 2020, 22:48.
    const FIRST: i64 = 1_580_251_680_000;
    let written = |ms| format_date_shared(ms, now, i18n::language()).to_string();
    (0..12)
        .map(|month| written(FIRST + month * 30 * DAY))
        // The words of today and yesterday may be longer.
        .chain([written(now), written(now - DAY)])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::num::nearest_f32;
    use std::cell::Cell;

    #[test]
    fn only_the_longest_few_are_measured() {
        let measured = Cell::new(0);
        let texts = (0..100_000).map(|i| "x".repeat(i % 40));
        let wide = widest(texts, |text| {
            measured.set(measured.get() + 1);
            nearest_f32(text.len())
        });
        assert_eq!(wide, 39.);
        assert!(measured.get() <= MOST_MEASURED, "{}", measured.get());
        assert_eq!(widest([""; 3], |_| 7.), 0.);
    }

    #[test]
    fn a_shorter_text_of_wider_letters_wins() {
        let wide = |text: &str| text.chars().map(|c| if c == 'W' { 3. } else { 1. }).sum();
        assert_eq!(widest(["iiiiii", "WWWW", "ii"], wide), 12.);
    }
}
