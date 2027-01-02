//! The cells of the columns an app can offer beyond Glint's: when an item was made or deleted, where it is or was, its
//! sync state, and whatever its file says for a property of Windows.

use super::{Dates, RowCtx, Track, cloud_badge, full_date_title, said_cell};
use crate::components::menus::tooltip_under;
use crate::i18n::{self, Separator};
use crate::kit::label_and_value;
use crate::kit::prelude::*;
use crate::theme;
use glint_model::columns::ColumnId;
use glint_model::entries::FileEntry;
use glint_model::format::{format_date_shared, format_day_shared, format_size};
use glint_model::paths::into_text;
use glint_model::props::{PropId, PropOrder, PropValue};

/// What a row's file says for the properties shown.
pub(super) type Props = Vec<(PropId, PropValue)>;

/// Whether `id` is drawn here.
pub(in crate::components::file_list) fn is_more(id: ColumnId) -> bool {
    matches!(
        id,
        ColumnId::Created
            | ColumnId::Path
            | ColumnId::Origin
            | ColumnId::Deleted
            | ColumnId::Sync
            | ColumnId::Property(_)
    )
}

/// What a column says of a row.
enum Says {
    /// A moment, and whether it is when the item was deleted.
    When(i64, bool),
    /// A folder or a file, whose end says the most.
    Place(String),
    Text(String),
}

fn says(id: ColumnId, row: &RowCtx, props: &Props) -> Option<Says> {
    let entry = row.entry;
    let says = match id {
        ColumnId::Created => Says::When(entry.created, false),
        ColumnId::Deleted => Says::When(entry.modified, true),
        ColumnId::Path => Says::Place(into_text(entry.path.as_path())),
        ColumnId::Origin => Says::Place(into_text(entry.origin.as_deref()?)),
        ColumnId::Property(id) => {
            let (_, value) = props.iter().find(|(known, _)| *known == id)?;
            match value.order {
                PropOrder::Time(ms) => Says::When(ms, false),
                PropOrder::Bytes(bytes) => Says::Text(format_size(bytes)),
                PropOrder::Number(_) | PropOrder::Text => Says::Text(value.text.to_string()),
            }
        }
        _ => return None,
    };
    // A date nobody knows is 0.
    (!matches!(says, Says::When(0, _))).then_some(says)
}

/// The words of a moment, as the date's own column has them.
fn when(ms: i64, row: &RowCtx) -> SharedString {
    let dated = match row.frame.dates {
        Dates::Short => format_day_shared,
        Dates::Whole => format_date_shared,
    };
    dated(ms, row.frame.now, i18n::language()).into()
}

/// The cell of the column `id`.
pub(super) fn more_cell(id: ColumnId, width: Pixels, row: &RowCtx, props: &Props) -> AnyElement {
    let RowCtx { entry, i, t, .. } = *row;
    let cell = div()
        .id((id.as_str(), i))
        .w(width)
        .flex_none()
        .truncate()
        .text_start()
        .text_size(theme::size::XS)
        .text_color(t.muted_foreground);
    if id == ColumnId::Sync {
        return cell
            .children(cloud_badge(entry, i, t))
            .test_support()
            .into_any_element();
    }
    match says(id, row, props) {
        Some(Says::When(ms, deleted)) => cell
            .child(when(ms, row))
            .tooltip(move |window, cx| tooltip_under(full_date_title(ms, deleted), window, cx))
            .test_support()
            .into_any_element(),
        Some(Says::Place(place)) => {
            let title: SharedString = place.clone().into();
            // Cut at the front: where a path ends is what tells it from the next.
            cell.text_ellipsis_start()
                .child(isolate(place))
                .tooltip(move |window, cx| tooltip_under(title.clone(), window, cx))
                .test_support()
                .into_any_element()
        }
        // A number that compares with the others by its end.
        Some(Says::Text(text)) if id.def().end => cell.text_end().child(text).test_support().into_any_element(),
        Some(Says::Text(text)) => said_cell((id.as_str(), i), width, text, t),
        None => cell.test_support().into_any_element(),
    }
}

/// The text of the column `id` for `entry`, as a list whose columns make themselves as wide as it measures it. A date
/// has none: all of them are as wide.
pub(in crate::components::file_list) fn text_of(
    id: ColumnId,
    entry: &FileEntry,
    prop: Option<&PropValue>,
) -> Option<String> {
    match id {
        ColumnId::Path => Some(into_text(entry.path.as_path())),
        ColumnId::Origin => entry.origin.as_deref().map(into_text),
        ColumnId::Property(_) => prop.map(|value| match value.order {
            PropOrder::Bytes(bytes) => format_size(bytes),
            _ => value.text.to_string(),
        }),
        _ => None,
    }
}

/// What a screen reader hears of these columns, after `said`: each one's name and what it says.
pub(super) fn describe_more(said: SharedString, row: &RowCtx, props: &Props) -> SharedString {
    let names = &row.frame.more_names;
    if names.is_empty() {
        return said;
    }
    let shown = row.frame.tracks.iter().filter_map(|track| match track {
        Track::Column { id, .. } => Some(*id),
        Track::Name | Track::Where => None,
    });
    let mut parts = vec![said];
    for id in shown {
        let Some((_, name)) = names.iter().find(|(known, _)| *known == id) else {
            continue;
        };
        let value: SharedString = match says(id, row, props) {
            Some(Says::When(ms, _)) => when(ms, row),
            Some(Says::Place(text) | Says::Text(text)) => text.into(),
            None => continue,
        };
        parts.push(label_and_value(name, &value));
    }
    i18n::join(&parts, Separator::Comma).into()
}
