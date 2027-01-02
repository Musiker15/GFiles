//! The details view's columns as pixels: which ones fit, how wide each is, where a search result is.
//!
//! A row is a flex row whose cells have these widths (the name takes what's left). Everything here is pure, so it is
//! easy to test.

use glint_model::columns::{ColumnId, DropAt, GridTrack, grid_tracks};
use glint_model::store::Column;

/// The narrowest and widest a column can be dragged.
pub(super) const MIN_WIDTH: f32 = 40.;
pub(super) const MAX_WIDTH: f32 = 480.;

/// A column's width when nobody dragged it, in rems.
pub(super) fn default_rems(width: Column) -> f32 {
    match width {
        Column::Date | Column::Taken | Column::Created | Column::Deleted => 9.5,
        Column::Type => 8.,
        Column::Size => 5.5,
        // The marks' columns are a label's pill, a few tags' chips and a comment's first line.
        Column::Dimensions | Column::Label => 7.,
        Column::Duration => 4.5,
        // A property's own width comes from Windows. This one stands in until it has said it.
        Column::Artist | Column::Album | Column::Tags | Column::Property(_) => 9.,
        Column::Comment | Column::Path | Column::Origin => 14.,
        Column::Sync => 3.5,
    }
}

/// A dragged width kept between [`MIN_WIDTH`] and [`MAX_WIDTH`], to the nearest whole pixel (halves up).
pub(super) fn clamp_width(width: f32) -> f32 {
    // The limits are whole, so rounding after the clamp gives what rounding before it would.
    (width.clamp(MIN_WIDTH, MAX_WIDTH) + 0.5).floor()
}

/// The narrowest the names' column can be dragged where the list scrolls sideways, and the widest.
const NAME_MIN: f32 = 120.;
const NAME_MAX: f32 = 960.;

/// A dragged width of the names' column kept between those.
pub(super) fn clamp_name(width: f32) -> f32 {
    (width.clamp(NAME_MIN, NAME_MAX) + 0.5).floor()
}

/// The widths of the columns `before` and `after` a line dragged `by` towards the start edge. What the one after it
/// gains the one before it gives, so nothing else moves, and the line stops where either is as narrow or as wide as a
/// column goes. With no column before it, it is the name that gives.
pub(super) fn drag_line(before: Option<f32>, after: f32, by: f32) -> (Option<f32>, f32) {
    let wanted = clamp_width(after + by);
    let Some(before) = before else { return (None, wanted) };
    let both = before + after;
    let before = clamp_width(both - wanted);
    (Some(before), clamp_width(both - before))
}

/// The tracks of a row for a list this wide, in rems: all of them, the narrow list's (under 42rem), a narrow pane's
/// (under 19rem) or just the names (under 15rem). The limits are inclusive.
pub(super) fn tracks_for(columns: &[ColumnId], located: bool, width_in_rems: f32) -> Vec<GridTrack> {
    let tracks = grid_tracks(columns, located);
    if width_in_rems <= 15. {
        vec![GridTrack::Name]
    } else if width_in_rems <= 19. {
        tracks.sm
    } else if width_in_rems <= 42. {
        tracks.md
    } else {
        tracks.full
    }
}

/// The least room the name keeps, in rems: past it, columns go, and then the date is without its time ([`fit`]).
pub(super) const NAME_ROOM: f32 = 14.;

/// The least room the name keeps beside a date without its time, in rems: past it, the date goes too. With its icon and
/// what is around it, that is some dozen letters.
const NAME_LEAST: f32 = 10.;

/// How wide a date without its time is, in rems.
const SHORT_DATE: f32 = 6.25;

/// How wide a size is beside such a date, in rems: no wider than its figures, which the name has more use for.
const SHORT_SIZE: f32 = 4.5;

/// How dates are written in their column.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Dates {
    /// The day with the time.
    #[default]
    Whole,
    /// Without the time, or today the time alone.
    Short,
}

/// The column that one let go `from_end` px from the end of the row lands before, or None for behind them all. `columns`
/// are the others and it, each with its width, as they stand after the name, with `gap` between them and `edge` after
/// the last.
pub(super) fn lands_before(columns: &[(ColumnId, f32)], gap: f32, edge: f32, from_end: f32) -> Option<ColumnId> {
    let mut end = edge;
    let mut before = None;
    for (id, width) in columns.iter().rev() {
        // Past the middle of a column it stands before that one.
        if from_end < end + width / 2. {
            break;
        }
        before = Some(*id);
        end += width + gap;
    }
    before
}

/// The tracks for a list `rems_wide` wide, and how the dates in them are written: short, a date stays where there is no
/// room for the day and the time beside the name (#68). `width_of` answers in rems.
pub(super) fn fit(
    columns: &[ColumnId],
    located: bool,
    rems_wide: f32,
    width_of: impl Fn(ColumnId) -> f32,
) -> (Vec<GridTrack>, Dates) {
    let mut tracks = tracks_for(columns, located, rems_wide);
    let has_date = |tracks: &[GridTrack]| {
        let dates = [ColumnId::Modified, ColumnId::Deleted];
        dates.iter().any(|id| tracks.contains(&GridTrack::Column(*id)))
    };
    leave_room(&mut tracks, DropAt::Md, &width_of, rems_wide, NAME_ROOM);
    let short = has_date(&tracks) && rems_wide - fixed(&tracks, &width_of) < NAME_ROOM;
    let (dates, least) = if short {
        (Dates::Short, NAME_LEAST)
    } else {
        (Dates::Whole, NAME_ROOM)
    };
    let width_of = |id| drawn_width(id, dates, width_of(id), 1.);
    leave_room(&mut tracks, DropAt::Sm, width_of, rems_wide, least);
    let dates = if has_date(&tracks) { dates } else { Dates::Whole };
    (tracks, dates)
}

/// How wide a column of `width` is drawn where dates are written so, with a rem of `rem` in the same unit.
pub(super) fn drawn_width(id: ColumnId, dates: Dates, width: f32, rem: f32) -> f32 {
    match (dates, id) {
        (Dates::Short, ColumnId::Modified | ColumnId::Deleted | ColumnId::Created) => width.min(SHORT_DATE * rem),
        (Dates::Short, ColumnId::Size) => width.min(SHORT_SIZE * rem),
        _ => width,
    }
}

/// How much of the row `tracks` take that have a width of their own.
fn fixed(tracks: &[GridTrack], width_of: impl Fn(ColumnId) -> f32) -> f32 {
    let widths = tracks.iter().map(|track| match track {
        GridTrack::Column(id) => width_of(*id),
        GridTrack::Name | GridTrack::Where => 0.,
    });
    widths.sum()
}

/// Takes the columns that a list leaves out `at` that width out of `tracks`, the last first, while those left would give
/// the name less than `room` of `total`. The breakpoints of [`tracks_for`] alone let the marks' wide columns squeeze
/// the name to nothing.
fn leave_room(tracks: &mut Vec<GridTrack>, at: DropAt, width_of: impl Fn(ColumnId) -> f32, total: f32, room: f32) {
    while total - fixed(tracks, &width_of) < room {
        let last = tracks
            .iter()
            .rposition(|track| matches!(track, GridTrack::Column(id) if id.def().drop == Some(at)));
        let Some(last) = last else {
            break;
        };
        tracks.remove(last);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widths_are_kept_between_the_limits_and_whole() {
        assert_eq!(clamp_width(10.), 40.);
        assert_eq!(clamp_width(900.), 480.);
        assert_eq!(clamp_width(123.4), 123.);
        // Halves round up.
        assert_eq!(clamp_width(123.5), 124.);
    }

    #[test]
    fn a_column_gets_what_the_one_before_it_gives() {
        assert_eq!(drag_line(Some(128.), 88., 30.), (Some(98.), 118.));
        assert_eq!(drag_line(Some(128.), 88., -30.), (Some(158.), 58.));
        assert_eq!(drag_line(Some(128.), 88., 0.), (Some(128.), 88.));
        // The first line: the name gives, which has no width of its own.
        assert_eq!(drag_line(None, 88., 30.), (None, 118.));
        assert_eq!(drag_line(None, 88., 900.), (None, MAX_WIDTH));
    }

    #[test]
    fn a_line_stops_where_a_column_is_as_narrow_or_as_wide_as_it_goes() {
        // Each of the four limits, with the two as wide together as they were.
        assert_eq!(drag_line(Some(128.), 88., 500.), (Some(MIN_WIDTH), 176.));
        assert_eq!(drag_line(Some(128.), 88., -500.), (Some(176.), MIN_WIDTH));
        assert_eq!(drag_line(Some(300.), 400., 200.), (Some(220.), MAX_WIDTH));
        assert_eq!(drag_line(Some(400.), 300., -200.), (Some(MAX_WIDTH), 220.));
        // Widths from a settings file somebody wrote by hand don't matter either.
        assert_eq!(drag_line(Some(5.), 2000., 10.), (Some(MAX_WIDTH), MAX_WIDTH));
    }

    #[test]
    fn the_name_keeps_its_room_and_the_widest_optional_columns_go_last_first() {
        let columns = [
            ColumnId::Modified,
            ColumnId::Label,
            ColumnId::Tags,
            ColumnId::Comment,
            ColumnId::Size,
        ];
        let width_of = |id: ColumnId| default_rems(id.def().width);
        let left = |total: f32| {
            let (tracks, dates) = fit(&columns, false, total, width_of);
            let ids = tracks
                .into_iter()
                .filter_map(|t| if let GridTrack::Column(id) = t { Some(id) } else { None });
            (ids.collect::<Vec<_>>(), dates)
        };
        // 45 rems of columns in a list of 52: the comment goes (a narrow list's columns go first, the last first).
        let marked = vec![ColumnId::Modified, ColumnId::Label, ColumnId::Tags, ColumnId::Size];
        assert_eq!(left(52.), (marked, Dates::Whole));
        // Wide enough for all of them.
        assert_eq!(left(60.), (columns.to_vec(), Dates::Whole));
        // Narrower: the tags go too. In a narrow list the marks' columns are out already.
        let labelled = vec![ColumnId::Modified, ColumnId::Label, ColumnId::Size];
        assert_eq!(left(43.), (labelled, Dates::Whole));
        // Then the date is without its time, and goes once there is no room for the name beside that either. The size
        // always stays.
        for total in [28., 21.] {
            assert_eq!(
                left(total),
                (vec![ColumnId::Modified, ColumnId::Size], Dates::Short),
                "{total}"
            );
        }
        assert_eq!(left(20.), (vec![ColumnId::Size], Dates::Whole));
        // The name is never asked for more than there is: with nothing left to take out, it stays as it is.
        let (tracks, _) = fit(&[ColumnId::Size], false, 16., width_of);
        assert_eq!(tracks, [GridTrack::Name, GridTrack::Column(ColumnId::Size)]);
        assert_eq!(drawn_width(ColumnId::Modified, Dates::Short, 160., 16.), 100.);
        assert_eq!(
            drawn_width(ColumnId::Modified, Dates::Short, 80., 16.),
            80.,
            "one dragged narrower stays so"
        );
        assert_eq!(drawn_width(ColumnId::Size, Dates::Short, 88., 16.), 72.);
        assert_eq!(drawn_width(ColumnId::Size, Dates::Whole, 88., 16.), 88.);
        assert_eq!(drawn_width(ColumnId::Type, Dates::Short, 160., 16.), 160.);
    }

    #[test]
    fn a_column_lands_where_the_pointer_is_past_the_middle_of_another() {
        let columns = [(ColumnId::Modified, 100.), (ColumnId::Type, 80.), (ColumnId::Size, 60.)];
        let at = |from_end| lands_before(&columns, 10., 12., from_end);
        // The size is from 12 to 72, the type from 82 to 162, the date from 172 to 272.
        assert_eq!(at(0.), None);
        assert_eq!(at(41.), None);
        assert_eq!(at(43.), Some(ColumnId::Size));
        assert_eq!(at(121.), Some(ColumnId::Size));
        assert_eq!(at(123.), Some(ColumnId::Type));
        assert_eq!(at(223.), Some(ColumnId::Modified));
        assert_eq!(at(900.), Some(ColumnId::Modified), "over the name");
    }

    #[test]
    fn the_new_columns_go_before_the_date_and_the_size() {
        let columns = [ColumnId::Origin, ColumnId::Deleted, ColumnId::Type, ColumnId::Size];
        let left = |total: f32| {
            let (tracks, dates) = fit(&columns, false, total, |id| default_rems(id.def().width));
            let ids = tracks
                .into_iter()
                .filter_map(|t| if let GridTrack::Column(id) = t { Some(id) } else { None });
            (ids.collect::<Vec<_>>(), dates)
        };
        assert_eq!(left(60.), (columns.to_vec(), Dates::Whole));
        assert_eq!(
            left(45.),
            (vec![ColumnId::Origin, ColumnId::Deleted, ColumnId::Size], Dates::Whole)
        );
        assert_eq!(left(30.), (vec![ColumnId::Deleted, ColumnId::Size], Dates::Whole));
        assert_eq!(left(25.), (vec![ColumnId::Deleted, ColumnId::Size], Dates::Short));
    }

    #[test]
    fn columns_drop_out_as_the_list_narrows() {
        let columns = [ColumnId::Modified, ColumnId::Type, ColumnId::Size];
        let ids = |tracks: Vec<GridTrack>| -> Vec<Option<ColumnId>> {
            tracks
                .into_iter()
                .map(|t| match t {
                    GridTrack::Column(id) => Some(id),
                    _ => None,
                })
                .collect()
        };
        // Wide: the name, then every column.
        assert_eq!(
            ids(tracks_for(&columns, false, 60.)),
            [
                None,
                Some(ColumnId::Modified),
                Some(ColumnId::Type),
                Some(ColumnId::Size)
            ]
        );
        // Under 42rem the type goes first; under 19rem the date goes too; under 15rem only names.
        assert_eq!(
            ids(tracks_for(&columns, false, 40.)),
            [None, Some(ColumnId::Modified), Some(ColumnId::Size)]
        );
        assert_eq!(ids(tracks_for(&columns, false, 19.)), [None, Some(ColumnId::Size)]);
        assert_eq!(ids(tracks_for(&columns, false, 10.)), [None]);
        // In a list of items from many folders the date goes sooner, and "where" is a track of its own.
        let located = tracks_for(&columns, true, 40.);
        assert_eq!(located.len(), 3, "name, where, size");
        assert!(matches!(located[1], GridTrack::Where));
    }
}
