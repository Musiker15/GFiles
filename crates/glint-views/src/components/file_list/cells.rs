//! One line of the list: a row of an item, or the header of a group. Built only for the lines on
//! screen.

use super::layout::Dates;
use super::name_click::NameClick;
use super::{FileList, Frame, InsideInfo, Track};
use crate::components::check_box::check_box;
use crate::components::file_grid::thumbnail::thumbnail_square;
use crate::components::held_files::spring_bar;
use crate::components::menus::kinds::in_shell;
use crate::components::menus::tooltip_under;
use crate::components::row_facts::{Media, MediaCells, media_cells};
use crate::dialogs::tags::{tag_color, tag_dots};
use crate::explorer::{HitLine, Line, Tab};
use crate::kit::prelude::*;
use crate::theme::{self, Tailwind, Tokens};
use crate::{i18n, t};
use glint_model::columns::ColumnId;
use glint_model::entries::{CloudState, FileEntry, InArchive, attr, cloud_state, is_archived, is_hidden, is_locked};
use glint_model::file_types::{kind_of, push_type_label, type_label};
use glint_model::format::{format_date_shared, format_day_shared, format_full_date, format_size, plural};
use glint_model::groups::GroupHeader;
use glint_model::habits::habits;
use glint_model::marks::{Label, Marks, comment_brief, shown};
use glint_model::num::{nearest_f32, nearest_f64, saturating_u32};
use glint_model::paths::{into_text, parent_path, shown_name};
use glint_model::props::PropId;
use gpui_kit::{HighlightStyle, StyledText, WindowControlArea};
use std::collections::HashMap;
use std::path::Path;

mod marks;
mod more;
mod values;

pub(super) use marks::RowMarks;
#[cfg(test)]
pub(super) use marks::chips_fit;
#[cfg(test)]
use marks::describe_row;
pub(super) use marks::{chips_wide, describe_marked, first_line};
use marks::{comment_cell, label_cell, note_mark, tags_cell};
pub(in crate::components) use marks::{mark_names, row_marks};
use more::{Props, describe_more, more_cell};
pub(super) use more::{is_more, text_of};
pub(in crate::components) use values::{HeadPart, group_header};
use values::{date_cell, full_date_title, header_count, hit_parts, said_cell, size_cell, taken_cell, text_cell};

/// The height of a line, 1.875 rem (30 px at the usual size): a 28 px highlight with a pixel of air above and
/// below, so rows selected together read as rows, not as one slab.
pub const ROW_HEIGHT: Rems = rems(2.);

/// The height rows are drawn at, as an `f32`'s bits: [`ROW_HEIGHT`] unless an app set its own
/// ([`set_row_height`]). Process-wide and read every frame, as the mirror for right to left is (`i18n::is_rtl`).
static ROW_HEIGHT_BITS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x4000_0000);

/// The height rows are drawn at, and that scrolling, paging and hit tests reckon with.
#[must_use]
pub fn row_height() -> Rems {
    rems(f32::from_bits(
        ROW_HEIGHT_BITS.load(std::sync::atomic::Ordering::Relaxed),
    ))
}

/// Draws every file list's rows at `height` from now on: for an app that embeds Glint's list with a look of its own
/// (Files' rows are 36 px). Glint itself never calls it.
pub fn set_row_height(cx: &mut App, height: Rems) {
    ROW_HEIGHT_BITS.store(height.0.to_bits(), std::sync::atomic::Ordering::Relaxed);
    cx.refresh_windows();
}
/// Whether selected rows carry an accent pill at the reading start, as `WinUI`'s list items do. Off for Glint, whose
/// selection is its fill alone; process-wide, as [`row_height`] is.
static SELECTION_PILL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The pill's size and corner: `WinUI`'s list item (`ListViewItemSelectionIndicatorCornerRadius`, 1.5 px, in
/// `ListViewItem_themeresources.xaml`; 3 by 16 px, as its presenter and Files' sidebar draw it).
const PILL_WIDTH: Pixels = px(3.);
const PILL_HEIGHT: Pixels = px(16.);
const PILL_RADIUS: Pixels = px(1.5);

/// Draws an accent pill on every selected row from now on (`on`), or no longer: for an app with `WinUI`'s look.
pub fn set_selection_pill(cx: &mut App, on: bool) {
    SELECTION_PILL.store(on, std::sync::atomic::Ordering::Relaxed);
    cx.refresh_windows();
}

/// The air between a line's edge and its highlight, at the sides.
const INSET: Pixels = px(6.);
/// [`INSET`] for the list's tests, which measure the label's wash against it.
#[cfg(test)]
pub(super) const ROW_INSET: Pixels = INSET;
/// How far into its line a row's picture starts: past the inset, the highlight's border and its padding.
pub(super) const PICTURE_AT: Pixels = px(12.);
/// An item modified within the last hour gets a dot in its date.
const HOT_FOR_MS: i64 = 3_600_000;
/// A size bar only shows where it says something: 40% of the biggest here or more.
const BAR_FROM: f64 = 40.;
/// How many rows, from the first, the biggest size is looked for in.
pub(super) const BIGGEST_OF: usize = 4000;

/// A folder's size: the index's total for a search result (or the Recycle Bin's, with `located`), else its size
/// measured here (`sizes`: the subfolders of the open folder, by name, from `Explorer::size_run`). A folder nobody has
/// measured has none.
pub(super) fn size_of(entry: &FileEntry, located: bool, sizes: Option<&HashMap<String, u64>>) -> Option<u64> {
    if entry.dir {
        if located {
            (entry.size > 0).then_some(entry.size)
        } else {
            sizes.and_then(|sizes| sizes.get(&entry.name).copied())
        }
    } else {
        Some(entry.size)
    }
}

/// What the Size column says: the size, or "…" for a folder whose size is still being measured, else nothing.
pub(super) fn size_words(entry: &FileEntry, size: Option<u64>, measuring: bool) -> String {
    match size {
        Some(size) => format_size(size),
        None if entry.dir && measuring => "…".to_string(),
        None => String::new(),
    }
}

/// A folder on disk that files dragged in can be dropped on: not one in an archive, nor one Windows keeps
/// closed, nor one in the Recycle Bin. The drag part uses it to answer a drop over a row.
#[must_use]
pub fn drop_path(entry: &FileEntry) -> Option<&Path> {
    (entry.dir && in_shell(entry)).then_some(entry.path.as_path())
}

/// [`drop_path`] for a row of `tab`: in an archive that can be changed, its folders take files too.
#[must_use]
pub fn drop_path_in<'a>(entry: &'a FileEntry, tab: &Tab) -> Option<&'a Path> {
    let in_changeable = || entry.dir && is_archived(entry) && tab.archive().is_some_and(InArchive::changeable);
    drop_path(entry).or_else(|| in_changeable().then_some(entry.path.as_path()))
}

/// Why an item in an archive can't be opened, for its lock mark.
pub(super) fn lock_reason(entry: &FileEntry) -> SharedString {
    if entry.attrs & attr::ENCRYPTED != 0 {
        t!("Password-protected")
    } else {
        t!("Compressed in a way Glint can't read")
    }
}

/// The size bar's share: whole percent of the biggest, or 0 below 40%.
pub(super) fn size_percent(size: Option<u64>, max: u64) -> u32 {
    let Some(size) = size.filter(|&s| s > 0) else { return 0 };
    if max == 0 {
        return 0;
    }
    let share = nearest_f64(size) / nearest_f64(max) * 100.;
    if share >= BAR_FROM {
        // To the nearest whole percent, halves up.
        saturating_u32((share + 0.5).floor())
    } else {
        0
    }
}

/// The biggest size among the first rows, which the bars are shares of.
pub(super) fn biggest(rows: &crate::explorer::Rows, located: bool, sizes: Option<&HashMap<String, u64>>) -> u64 {
    (0..rows.len().min(BIGGEST_OF))
        // `sizes` are of the folders in the folder itself, not of those further down in a tree.
        .filter_map(|i| {
            let entry = rows.get(i).filter(|entry| !entry.dir || rows.depth(i) == 0)?;
            size_of(entry, located, sizes)
        })
        .max()
        .unwrap_or(0)
}

/// The entries on the lines `lines` of the list (a group's header line has none), for asking what the rows say.
pub(super) fn entries_on(
    rows: &crate::explorer::Rows,
    lines: std::ops::Range<usize>,
) -> impl Iterator<Item = &FileEntry> + Clone + '_ {
    lines.filter_map(move |line| match rows.groups() {
        Some(groups) => groups
            .lines
            .get(line)
            .copied()
            .and_then(|at| usize::try_from(at).ok())
            .and_then(|at| rows.get(at)),
        None => rows.get(line),
    })
}

/// How many lines matched in how many files, for the "Inside files" header: each count in its language's form for
/// that number.
fn lines_in_files(lines: usize, files: usize) -> SharedString {
    t!(
        "{lines} in {files}",
        lines = plural(lines, "line"),
        files = plural(files, "file")
    )
}

/// File Explorer's words and marks for a cloud file's state.
fn cloud_mark(state: CloudState, t: &Tokens) -> (IconName, SharedString, Hsla) {
    match state {
        CloudState::Online => (IconName::Cloud, t!("Available when online"), Tailwind::Sky500.hsla()),
        CloudState::Local => (IconName::CircleCheck, t!("Available on this device"), t.success),
        CloudState::Kept => (IconName::CircleCheck, t!("Always available on this device"), t.success),
        CloudState::Pending => (IconName::RefreshCw, t!("Sync pending"), Tailwind::Sky500.hsla()),
    }
}

impl FileList {
    /// The line `line` of the list: an item's row, or a group's header.
    pub(super) fn line_element(&self, frame: &Frame, t: &Tokens, line: usize, cx: &mut Context<Self>) -> AnyElement {
        match frame.rows.line(line) {
            Line::Row(i) => self.row_element(frame, t, i, cx),
            Line::Header(index, header) => match frame.rows.sections() {
                // A search's two parts: what it found by name, and inside files.
                Some(sections) => Self::section_header(frame, header, index, index == sections.inside, t, cx),
                None => group_header(
                    header,
                    index,
                    habits().all_layouts.then(|| frame.rows.is_closed(index)),
                    t,
                    {
                        let list = cx.weak_entity();
                        move |part, event, window, cx| {
                            list.update(cx, |this, cx| this.head_down(index, part, event, window, cx))
                                .ok();
                        }
                    },
                ),
            },
            Line::Hit(at) => Self::hit_element(frame, t, line, at, cx),
            Line::Blank => div().h(row_height()).into_any_element(),
        }
    }

    /// A line under a file's row: a line of the file that matched the search (its number, or where it is in a
    /// document, then the line with the matches marked), or the count of the matching lines that aren't shown.
    /// Pressing it is pressing its file's row.
    fn hit_element(frame: &Frame, t: &Tokens, line: usize, at: HitLine, cx: &mut Context<Self>) -> AnyElement {
        let Some((entry, hit)) = frame.rows.hit(at) else {
            return div().h(row_height()).into_any_element();
        };
        let row = at.row as usize;
        let selected = frame.selected.contains(&entry.path);
        let rtl = i18n::is_rtl();
        let mono = theme::mono_font(cx);
        // Pressed, the line is what the preview of its file shows; double-pressed, it is where the editor opens.
        // A "more" line is for opening the rest of the lines instead. The search inside files names files by
        // their paths as text, and so do these.
        let spot = hit
            .line
            .filter(|_| at.more == 0)
            .map(|line| (into_text(entry.path.clone()), line));
        let expands = (at.more > 0).then(|| into_text(entry.path.clone()));
        // Under the name: past the row's inset, its padding, the icon and the gap after it.
        let indent = INSET + px(6.) + rems(1.).to_pixels(px(frame.box_px)) + px(8.);
        let (place, body, said) = hit_parts(hit, at.more, &mono, t);
        let fill = row_start()
            .id(("file-hit-fill", line))
            .size_full()
            .min_w_0()
            .gap(space(2.5))
            .pe(1.5)
            .rounded(theme::size::RADIUS_ROW)
            .text_size(theme::size::XS)
            .map(|fill| {
                if selected {
                    fill.bg(t.selected.opacity(0.5))
                } else {
                    let over = t.accent;
                    fill.hover(move |style| style.bg(over))
                }
            })
            .child(
                div()
                    .w(rems(2.75))
                    .flex_none()
                    .truncate()
                    .text_end()
                    .when(hit.label.is_none(), |d| d.font_family(mono))
                    .text_color(t.muted_foreground.opacity(0.6))
                    .child(place),
            )
            .child(body);
        // The line that ties a file's lines to its row, under the middle of its icon.
        let guide = div().absolute().top_0().bottom_0().w(px(1.)).bg(t.stroke).map(|guide| {
            let at = INSET + px(6.) + rems(0.5).to_pixels(px(frame.box_px));
            if rtl { guide.right(at) } else { guide.left(at) }
        });
        div()
            .id(("file-hit", line))
            .role(Role::Button)
            .aria_label(said)
            .aria_description(entry.name.clone())
            .relative()
            .w_full()
            .h(row_height())
            .flex_none()
            .py(px(1.))
            .pe(1.5)
            .map(|line| if rtl { line.pr(indent) } else { line.pl(indent) })
            .child(guide)
            .child(fill)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.hit_down(row, event, spot.as_ref(), expands.as_deref(), window, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| this.row_down(row, event, window, cx)),
            )
            .window_control_area(WindowControlArea::DragOut)
            .test_support()
            .into_any_element()
    }

    /// The header of one of a search's parts: "Names" with how many, "In comments" with how many (the files found
    /// by a comment or a tag), or "Inside files" with how many lines matched in how many files, a spinner and Stop
    /// while that is still being searched.
    fn section_header(
        frame: &Frame,
        header: &GroupHeader,
        index: usize,
        inside: bool,
        t: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let info: &InsideInfo = &frame.inside;
        let items: SharedString = header_count(header.count, None).into();
        let in_comments = frame
            .rows
            .sections()
            .is_some_and(|sections| sections.comments == Some(index));
        let (glyph, name, counted): (IconName, SharedString, SharedString) = if in_comments {
            (IconName::MessageSquare, t!("In comments"), items)
        } else if inside {
            (
                IconName::TextSearch,
                t!("Inside files"),
                lines_in_files(info.matches, info.files),
            )
        } else {
            (IconName::Search, t!("Names"), items)
        };
        let tab = frame.tab;
        let running = inside && info.running;
        row_start()
            .id(("file-section", index))
            .role(Role::Group)
            .aria_label(name.clone())
            .aria_description(counted.clone())
            .w_full()
            .h(row_height())
            .flex_none()
            .items_center()
            .gap(space(2.))
            .px(space(3.))
            .text_size(theme::size::XS)
            .child(icon(glyph).size(rems(0.875)).text_color(t.primary))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.foreground)
                    .child(name),
            )
            .child(div().text_color(t.muted_foreground).child(counted))
            .children((inside && info.limited).then(|| div().text_color(t.warning).child(t!("stopped at the limit"))))
            .children(running.then(|| {
                row_start()
                    .gap(space(1.5))
                    .child(
                        div()
                            .id("file-section-searching")
                            .role(Role::ProgressIndicator)
                            .aria_label(t!("Searching inside files"))
                            .child(Spinner::new().xsmall())
                            .test_support(),
                    )
                    .child(
                        Button::new("file-section-stop")
                            .ghost()
                            .xsmall()
                            .label(t!("Stop"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.explorer.update(cx, |explorer, cx| explorer.stop_inside(tab, cx));
                            })),
                    )
            }))
            // A hairline to the end edge, so the header reads as the start of a part.
            .child(div().flex_1().h(px(1.)).bg(t.stroke))
            .test_support()
            .into_any_element()
    }

    /// An item's row: its icon and name, then a cell for every column the list is wide enough for.
    fn row_element(&self, frame: &Frame, t: &Tokens, i: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(entry) = frame.rows.get(i) else {
            return div().h(row_height()).into_any_element();
        };
        let selected = frame.selected.contains(&entry.path);
        let focused = frame.focus_path.as_deref() == Some(entry.path.as_path());
        let flashed = frame.flashed.contains(&entry.path);
        let size = size_of(entry, frame.source.located(), frame.sizes_for(entry));
        let dropping = frame.drop_row.as_deref() == Some(entry.path.as_path());
        // A row selected just now eases its fill in (`calm::Eased`); one that was already selected, or dropped on,
        // doesn't.
        let easing =
            !frame.fresh.is_empty() && selected && !dropping && !frame.inactive && frame.fresh.contains(&entry.path);
        let fill = if dropping {
            Fill::Dropping
        } else if easing {
            Fill::Easing
        } else {
            Fill::Plain
        };
        let row = RowCtx {
            frame,
            entry,
            i,
            t,
            selected,
            focused,
            fill,
        };
        // The date is the cache's own text, shared (the frame read the clock once); its full form, a tooltip's,
        // is made when the tooltip is shown.
        let dated = match frame.dates {
            Dates::Short => format_day_shared,
            Dates::Whole => format_date_shared,
        };
        let date_text: SharedString = dated(entry.modified, frame.now, i18n::language()).into();
        let size_text = size_words(entry, size, frame.sizes.as_ref().is_some_and(|sizes| sizes.measuring));
        let text = RowText {
            percent: size_percent(size, frame.max_size),
            hot: !frame.source.recycled()
                && entry.modified > 0
                && (0..HOT_FOR_MS).contains(&(frame.now - entry.modified)),
            date_text,
            size_text,
        };
        let mut read = self.read_row(&row, cx);
        let name_cell = self.name_cell(&row, &mut read, cx);
        let name_cell = match frame.across {
            None => name_cell,
            Some(across) => across.named(name_cell),
        };

        // The row's highlight: a rounded fill inside the line (hover, selection, the folder files will drop into),
        // holding the cells. The line around it is what is clicked, named and measured.
        let fill = row_start()
            .id(("file-row-fill", i))
            .relative()
            .size_full()
            .min_w_0()
            // With the line's inset and the border, text starts 12 px in: under the header's.
            .px(px(5.))
            .gap(space(3.))
            .rounded(theme::size::RADIUS_ROW)
            .border_1()
            .border_color(hsla(0., 0., 0., 0.))
            .text_size(theme::size::SM)
            .text_color(t.foreground)
            .when(row.fill == Fill::Easing, |fill| {
                fill.child(super::calm::easing_fill(
                    ("file-row-select", (frame.fresh_turn << 24) | i),
                    theme::selected_fill(cx, false),
                    theme::size::RADIUS_ROW.pixels(),
                ))
            })
            .child(name_cell);
        let fill = match frame.across {
            None => track_cells(fill, &row, &read, &text),
            Some(across) => {
                let strip = across.strip(("file-row-columns", i));
                fill.child(across.window(track_cells(strip, &row, &read, &text)))
            }
        };
        let fill = Self::lego_badge(fill, &row, cx);
        let fill = row_state(fill, &row, cx);
        let fill =
            if flashed {
                // The flash: the ring holds for the first fifth of 1.15 s, then fades out.
                let primary = t.primary;
                fill.with_animation(("file-row-flash", i), Animation::new(FLASH), move |fill, delta| {
                    match flash_strength(delta) {
                        strength if strength > 0. => fill
                            .bg(primary.opacity(0.25 * strength))
                            .border_color(primary.opacity(0.85 * strength)),
                        _ => fill,
                    }
                })
                .into_any_element()
            } else {
                fill.into_any_element()
            };

        let line = Self::row_line(&row, &read, &text, fill);
        Self::row_handlers(line, &row, cx).test_support().into_any_element()
    }

    /// The line a row is: named for a screen reader, dimmed when hidden, cut or being dragged, and holding the row's
    /// fill.
    fn row_line(row: &RowCtx, read: &RowRead, text: &RowText, fill: AnyElement) -> Stateful<Div> {
        let RowCtx {
            frame,
            entry,
            i,
            selected,
            focused,
            ..
        } = *row;
        // Hidden and cut items are dimmed; an item being dragged out is dimmer still (45%); a folder files are dragged
        // over (see `drop_path`) is tinted and outlined.
        let dim = is_dim(entry, frame.cut.contains(&entry.path));
        let dragged = frame.dragging.contains(&entry.path);
        let mut line = div()
            .id(("file-row", i))
            .role(Role::ListBoxOption)
            .aria_label(entry.name.clone())
            .when(frame.a11y_active, |line| {
                let said = describe_marked(
                    entry,
                    &text.size_text,
                    &format_date_shared(entry.modified, frame.now, i18n::language()),
                    &read.media,
                    read.marked.as_ref(),
                );
                line.aria_description(describe_more(said, row, &read.props))
            })
            .aria_selected(selected)
            .aria_position_in_set(i + 1)
            .aria_size_of_set(frame.rows.len())
            .when_some(frame.tree.as_ref(), |line, open| {
                open.said(line, entry, frame.rows.depth(i))
            })
            .w_full()
            .h(row_height())
            .flex_none()
            .px(INSET)
            .py(px(1.))
            // The label's wash: a rounded fill inside the line, as the highlight is, and drawn before it, so the
            // pointer's fill lies over it. A selected row and the folder dropped on show their one fill alone:
            // their tints are fainter than a wash, which would read as the state (a label is not a state).
            .children(
                read.marked
                    .as_ref()
                    .and_then(|marked| marked.label.as_ref())
                    .filter(|_| !selected && row.fill != Fill::Dropping)
                    .map(|label| {
                        div()
                            .id(("file-row-wash", i))
                            .absolute()
                            .top(px(1.))
                            .bottom(px(1.))
                            .left(INSET)
                            .right(INSET)
                            .rounded(theme::size::RADIUS_ROW)
                            .bg(label.wash)
                            .test_support()
                    }),
            )
            .child(fill)
            .when(
                selected && SELECTION_PILL.load(std::sync::atomic::Ordering::Relaxed),
                |line| line.child(Self::selection_pill(i, row.t)),
            );
        if let Some(opacity) = dimness(dim, dragged) {
            line = line.opacity(opacity);
        }
        // Identical in both panes: dimmed (`opacity-60`, which wins over the other dimming) unless selected.
        if !selected && frame.rows.depth(i) == 0 && frame.same_as_other(entry) {
            line = line.opacity(super::diff::SAME_OPACITY);
        }
        if focused {
            line = line.aria_active_descendant();
        }
        line
    }

    /// The accent pill of a selected row: at the reading start, centred in the row's height.
    fn selection_pill(i: usize, t: &Tokens) -> impl IntoElement {
        let holder = div().absolute().top_0().bottom_0().flex().items_center();
        let holder = if i18n::is_rtl() {
            holder.right(INSET)
        } else {
            holder.left(INSET)
        };
        holder.child(
            div()
                .id(("file-row-pill", i))
                .w(PILL_WIDTH)
                .h(PILL_HEIGHT)
                .rounded(PILL_RADIUS)
                .bg(t.primary)
                .test_support(),
        )
    }

    /// What was read of an item: its marks (a label, tags, a comment: nothing is made for an item without any, or
    /// not read yet), and what it says of itself while a column of that is shown. Both are empty until read.
    fn read_row(&self, row: &RowCtx, cx: &App) -> RowRead {
        let RowCtx { frame, entry, i, .. } = *row;
        let facts = self.facts.read(cx);
        let marked = facts
            .marks_of(&frame.facts_key, &entry.path)
            .filter(|marks| !marks.is_empty())
            .map(|marks| row_marks(marks, &crate::state::settings(cx).labels));
        // The Tags column says the tags; while it shows, the name's cell has none. The Label column likewise.
        let has_column = |wanted: ColumnId| frame.has_column(wanted);
        let after_name = marked.as_ref().and_then(|marked| {
            let tags = if has_column(ColumnId::Tags) {
                &[][..]
            } else {
                &marked.tags
            };
            if frame.habits.mark_names {
                let label = marked.label.as_ref().filter(|_| !has_column(ColumnId::Label));
                mark_names(i, label, tags, row.t)
            } else {
                tag_dots(("file-list-tags", i), tags, cx).map(IntoElement::into_any_element)
            }
        });
        let media = if frame.media == Media::None {
            MediaCells::default()
        } else {
            media_cells(entry, facts.media_of(&frame.facts_key, entry))
        };
        let said = |id: &PropId| Some((*id, facts.prop_of(&frame.facts_key, entry, *id)?.clone()));
        RowRead {
            marked,
            after_name,
            media,
            props: frame.props.iter().filter_map(said).collect(),
        }
    }

    /// The check box in place of the icon `mark` of a selected row, and of any other while the pointer is on its icon.
    fn mark_or_box(mark: AnyElement, row: &RowCtx, cx: &mut Context<Self>) -> AnyElement {
        const GROUP: &str = "file-list-mark";
        let RowCtx { frame, entry, i, t, .. } = *row;
        let list = cx.weak_entity();
        let toggle = move |window: &mut Window, cx: &mut App| {
            list.update(cx, |list, cx| list.box_down(i, window, cx)).ok();
        };
        let name = SharedString::from(entry.name.clone());
        let square = check_box(("file-list-check", i), name, row.selected, t, toggle);
        let cell = div().relative().flex_none().size(px(frame.box_px));
        if row.selected {
            return cell.child(square.absolute().inset_0()).into_any_element();
        }
        cell.group(GROUP)
            .child(div().group_hover(GROUP, |mark| mark.opacity(0.)).child(mark))
            .child(
                square
                    .absolute()
                    .inset_0()
                    .opacity(0.)
                    .group_hover(GROUP, |square| square.opacity(1.)),
            )
            .into_any_element()
    }

    /// The name's cell: the item's icon (a picture's or a video's own small image, a program's own icon, once it is in),
    /// then the name, or the box it is renamed in, and what is said of the item after it.
    fn name_cell(&self, row: &RowCtx, read: &mut RowRead, cx: &mut Context<Self>) -> Stateful<Div> {
        let RowCtx { frame, entry, i, t, .. } = *row;
        #[cfg(test)]
        crate::components::check_box::tests::row_drawn();
        let kind = kind_of(entry);
        let renaming = frame.renaming.as_deref() == Some(entry.path.as_path());
        let known = entry
            .dir
            .then(|| self.explorer.read(cx).known_id_of(&entry.path))
            .flatten();
        let mark = match (known, self.look_of(frame, entry, cx)) {
            (Some(known), _) => crate::art::known_folder(known, px(frame.box_px), cx).into_any_element(),
            (None, Some(look)) => {
                thumbnail_square(&look, kind, frame.box_px, frame.box_px, false, cx).into_any_element()
            }
            (None, None) => crate::art::kind(kind, px(frame.box_px), cx).into_any_element(),
        };
        // The grid has just given way to the list: the picture is on its way from its tile.
        let flying = frame
            .morph
            .as_ref()
            .and_then(|(morph, along)| Some((morph.from(&entry.path, cx)?, *along)));
        let mark = match flying {
            Some((from, along)) => crate::stage::flown(mark, from, None, along).into_any_element(),
            None if frame.habits.check_boxes && !renaming => Self::mark_or_box(mark, row, cx),
            None => mark,
        };
        let (name_text, name_tip) = drawn_names(entry, frame.habits.extensions);
        let mut name_cell = row_start()
            .id(("file-list-name", i))
            .gap(space(2.))
            .flex_1()
            .min_w_0()
            .children(frame.tree.as_ref().map(|open| Self::branch_cell(open, row, cx)))
            .child(mark)
            // The rename box says the whole name itself, and the pointer that opened it still rests here.
            .when(!renaming, |name_cell| {
                name_cell.tooltip(move |window, cx| tooltip_under(name_tip.clone(), window, cx))
            });
        let input = self.rename.as_ref().filter(|_| renaming);
        let name = input.map(|rename| Self::rename_input(rename, cx).into_any_element());
        name_cell = name_cell.child(name.unwrap_or_else(|| {
            let name = div().min_w_0().truncate().child(name_text);
            let name = if row.alone() {
                NameClick::on(&self.name_click, &entry.path, name)
            } else {
                name
            };
            name.into_any_element()
        }));
        // A comment: a small note mark after the name, which gives way before the name does.
        if let Some(comment) = read.marked.as_ref().and_then(|marked| marked.comment.clone()) {
            name_cell = name_cell.child(note_mark(i, comment, t));
        }
        // How the item differs from its namesake in the other pane (compare panes).
        // Only what is in the folders themselves is compared, not what is further down.
        let compared = frame.diffs.as_ref().filter(|_| frame.rows.depth(i) == 0);
        let diff = compared.and_then(|diffs| diffs.status(entry));
        if let Some(badge) = diff.and_then(super::diff::diff_badge) {
            name_cell = name_cell.child(super::diff::badge_element(
                ("file-list-diff", i),
                &entry.name,
                &badge,
                cx,
            ));
        }
        if let Some(marks) = read.after_name.take() {
            name_cell = name_cell.child(marks);
        }
        name_cell = status_marks(name_cell, row);
        // What is in the folder, at the end of its name's column: there while the pointer is on the row, and on
        // the row the keyboard is on. The folder was read ahead when either came to it, so this is said before it
        // is opened.
        // Only a row that shows it builds it: a folder the pointer is not on, or the keyboard, has no cell.
        // Nor has one whose name is being typed: the box has the cell's whole width.
        if let Some(peek) = entry
            .dir
            .then(|| !renaming && shows_peek(frame, entry, row.focused))
            .filter(|&shows| shows)
            .and_then(|_| frame.peeks.iter().find(|peek| peek.is_for(&entry.path)))
        {
            name_cell = name_cell.child(div().flex_1().min_w_0()).child(peek_cell(i, peek, t));
        }
        name_cell
    }

    /// File Lego: the ring filling while the pointer dwells on this file, then the pill saying what the drop does.
    /// Over the row's end, not in its cells, so the badge never moves a name.
    fn lego_badge(fill: Stateful<Div>, row: &RowCtx, cx: &mut Context<Self>) -> Stateful<Div> {
        let RowCtx { frame, entry, i, t, .. } = *row;
        let badge = match (&frame.lego_arming, &frame.drop_pill) {
            (Some((path, turn)), _) if *path == entry.path => {
                Some(super::lego::badge(("file-list-lego-pill", i), *turn, None, t, cx))
            }
            (_, Some((path, words))) if *path == entry.path => Some(super::lego::badge(
                ("file-list-lego-pill", i),
                0,
                Some(SharedString::from(words.clone())),
                t,
                cx,
            )),
            _ => None,
        };
        match badge {
            Some(badge) => fill.child(super::lego::row_overlay(badge)),
            None => fill,
        }
    }

    /// What the pointer does on a row: presses, and resting on it, which finds out what isn't known about its item
    /// (on a folder it also reads the folder ahead, and leaving it stops that). In hop mode (Alt+J) the row is a
    /// target, and a hint on it acts as a click on it.
    fn row_handlers(line: Stateful<Div>, row: &RowCtx, cx: &mut Context<Self>) -> Stateful<Div> {
        let RowCtx { entry, i, .. } = *row;
        let folder = entry.dir.then(|| entry.path.clone());
        let line = line
            .window_control_area(WindowControlArea::DragOut)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| this.row_down(i, event, window, cx)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| this.row_down(i, event, window, cx)),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| this.row_down(i, event, window, cx)),
            );
        let line = line.on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
            this.rest_on_row(i, *hovered, window, cx);
            if let Some(path) = &folder {
                this.hover_folder_row(path, *hovered, cx);
                this.explorer.update(cx, |explorer, cx| {
                    if *hovered {
                        explorer.hover_folder(path, cx);
                    } else {
                        explorer.leave_folder();
                    }
                });
            }
        }));
        crate::components::hop::mark(line, || {
            let (list, path) = (cx.entity().downgrade(), entry.path.clone());
            crate::components::hop::Mark::new(
                crate::components::hop::Kind::Row,
                cx.entity_id().as_u64(),
                entry.name.clone(),
                move |window, cx| {
                    list.update(cx, |this, cx| {
                        this.row_down(i, &crate::components::hop::click(Point::default()), window, cx);
                        this.explorer.update(cx, |e, cx| e.select_only(Some(&path), cx));
                    })
                    .ok();
                },
            )
        })
    }
}

/// What a row is drawn from.
#[derive(Clone, Copy)]
pub(super) struct RowCtx<'a> {
    pub(super) frame: &'a Frame,
    pub(super) entry: &'a FileEntry,
    pub(super) i: usize,
    pub(super) t: &'a Tokens,
    selected: bool,
    /// The item the keyboard is on.
    focused: bool,
    fill: Fill,
}

impl RowCtx<'_> {
    /// Whether its item is all that is selected, in the pane the keyboard is in.
    fn alone(&self) -> bool {
        self.selected && self.focused && self.frame.selected.len() == 1 && !self.frame.inactive
    }
}

/// How the row's fill starts: a row selected just now eases its in, and the folder files are dropped on is tinted.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fill {
    Plain,
    Dropping,
    Easing,
}

/// What was read of an item.
struct RowRead {
    marked: Option<RowMarks>,
    /// The label and the tags, as they stand after the name: as dots, or by their names.
    after_name: Option<AnyElement>,
    media: MediaCells,
    props: Props,
}

/// The words a row's cells say.
struct RowText {
    /// The date, as the cache words it.
    date_text: SharedString,
    size_text: String,
    /// The size as a share of the biggest, for the bar.
    percent: u32,
    /// Modified just now.
    hot: bool,
}

/// The mark of a cloud file's state, for a file that has one.
fn cloud_badge(entry: &FileEntry, i: usize, t: &Tokens) -> Option<AnyElement> {
    let (name, label, color) = cloud_mark(cloud_state(entry)?, t);
    let mark = div()
        .id(("file-list-cloud", i))
        .role(Role::Image)
        .aria_label(label)
        .flex_none()
        .child(icon(name).size(rems(0.875)).text_color(color))
        .test_support();
    Some(mark.into_any_element())
}

/// What follows an item's name when it says more: a cloud state, or why it can't be read.
fn status_marks(mut name_cell: Stateful<Div>, row: &RowCtx) -> Stateful<Div> {
    let RowCtx { entry, i, t, .. } = *row;
    // The column of it says it once.
    if !row.frame.has_column(ColumnId::Sync) {
        name_cell = name_cell.children(cloud_badge(entry, i, t));
    }
    if is_locked(entry) {
        // A key for a password, a crossed-out file for what Glint can't read.
        let mark = if entry.attrs & attr::ENCRYPTED != 0 {
            IconName::KeyRound
        } else {
            IconName::FileX
        };
        let label = lock_reason(entry);
        name_cell = name_cell.child(
            div()
                .id(("file-list-lock", i))
                .role(Role::Image)
                .aria_label(label)
                .flex_none()
                .child(icon(mark).size(rems(0.875)).text_color(t.warning))
                .test_support(),
        );
    }
    name_cell
}

/// A cell for every column the list is wide enough for, after the name's.
fn track_cells(mut fill: Stateful<Div>, row: &RowCtx, read: &RowRead, text: &RowText) -> Stateful<Div> {
    let RowCtx { frame, entry, i, t, .. } = *row;
    let (media, marked) = (&read.media, read.marked.as_ref());
    for track in &frame.tracks {
        fill = match *track {
            Track::Name => fill,
            Track::Where => {
                // Where an item is, as text to show. Its title is the folder it is in (where it was deleted from, in
                // the Recycle Bin).
                let (place, title) = if frame.source.recycled() {
                    let origin = entry.origin.as_deref().map(into_text).unwrap_or_default();
                    (origin.clone(), origin)
                } else {
                    let path = into_text(entry.path.as_path());
                    let place = frame
                        .where_of
                        .as_ref()
                        .map(|relative| relative.of(&path))
                        .unwrap_or_default();
                    (place, parent_path(&path))
                };
                let title = isolate(title);
                fill.child(
                    where_track(div().id(("file-list-where-cell", i)))
                        .truncate()
                        .text_size(theme::size::XS)
                        .text_color(t.muted_foreground)
                        .child(isolate(place))
                        .tooltip(move |window, cx| tooltip_under(title.clone(), window, cx)),
                )
            }
            Track::Column { id, width } => fill.child(match id {
                ColumnId::Modified => date_cell(
                    i,
                    width,
                    text.date_text.clone(),
                    (entry.modified, frame.source.recycled()),
                    text.hot,
                    t,
                ),
                ColumnId::Type => text_cell(width, type_label(entry), false, t),
                // What photos, videos and songs say about themselves, empty until read.
                ColumnId::Taken => taken_cell(i, width, media, t),
                ColumnId::Dimensions => text_cell(width, media.dimensions.clone(), false, t),
                ColumnId::Duration => text_cell(width, media.duration.clone(), true, t),
                ColumnId::Artist => said_cell(("file-list-artist", i), width, media.artist.clone(), t),
                ColumnId::Album => said_cell(("file-list-album", i), width, media.album.clone(), t),
                ColumnId::Size => size_cell(width, text.size_text.clone(), text.percent, t),
                // The marks', drawn only for an item whose marks are read and not empty.
                ColumnId::Label => label_cell(i, width, marked, t),
                // `box_px` is 1.25 rem: the text size's rem, for the chips' estimated widths.
                ColumnId::Tags => tags_cell(i, width, marked, frame.box_px / 1.25, t),
                ColumnId::Comment => comment_cell(i, width, marked, t),
                ColumnId::Created
                | ColumnId::Path
                | ColumnId::Origin
                | ColumnId::Deleted
                | ColumnId::Sync
                | ColumnId::Property(_) => more_cell(id, width, row, &read.props),
            }),
        };
    }
    fill
}

/// The row's state: the folder files will go into is tinted and outlined, a selected row takes the selection's fill
/// (a quiet gray in the pane the keyboard isn't in), and the keyboard's place is ringed when the selection doesn't
/// say it.
fn row_state(fill: Stateful<Div>, row: &RowCtx, cx: &App) -> Stateful<Div> {
    let RowCtx {
        frame,
        t,
        selected,
        focused,
        ..
    } = *row;
    // The item the keyboard is on, in the pane the keyboard is in.
    let current = focused && !frame.inactive;
    let mut fill = if row.fill == Fill::Dropping {
        // The folder the files will go into: tinted and outlined.
        fill.bg(t.primary.opacity(0.20))
            .border_color(t.primary)
            .when(frame.opening.is_some(), |fill| {
                fill.child(spring_bar("file-row-spring", t.primary))
            })
    } else if selected {
        if frame.inactive {
            // The pane the keyboard isn't in: a quiet gray, as an unfocused window shows it.
            fill.bg(t.selected_inactive)
        } else {
            let over = theme::selected_fill(cx, true);
            if row.fill == Fill::Easing {
                // Just selected: its fill (drawn first, under the text) fades in rather than switching on.
                fill.hover(move |style| style.bg(over))
            } else {
                fill.bg(theme::selected_fill(cx, false))
                    .hover(move |style| style.bg(over))
            }
        }
    } else {
        let over = t.accent;
        fill.when_some(frame.stripe.filter(|_| row.i % 2 == 1), Styled::bg)
            .hover(move |style| style.bg(over))
    };
    // The keyboard's place when it isn't plain from the selection: on an item that isn't selected, or on
    // one of several that are.
    if current && (!selected || frame.selected.len() > 1) {
        fill = fill.border_color(t.primary.opacity(0.7));
    }
    fill
}

/// Whether the row of the folder `entry` says what the folder holds: while the pointer is on it, and on the row the
/// keyboard is on (`focused`, in the pane the keyboard is in).
pub(super) fn shows_peek(frame: &Frame, entry: &FileEntry, focused: bool) -> bool {
    (focused && !frame.inactive) || frame.hovered_folder.as_deref() == Some(entry.path.as_path())
}

/// What a folder holds, said in its row ([`super::Peek`]): its words, then its make-up as a small band. Built only
/// for a row that shows it ([`shows_peek`]); it gives way before the name does when the column is narrow.
fn peek_cell(i: usize, peek: &super::Peek, t: &Tokens) -> impl IntoElement {
    let band = row_start()
        .flex_none()
        .w(rems(2.5))
        .h(px(3.))
        .gap(px(1.))
        .children(peek.band.iter().map(|(color, share)| {
            div()
                .h_full()
                .flex_shrink(1.)
                .w(relative(*share))
                .rounded_full()
                .bg(*color)
        }));
    row_start()
        .id(("file-list-peek", i))
        .role(Role::Note)
        .aria_label(peek.words.clone())
        .min_w_0()
        .flex_shrink(1000.)
        .overflow_hidden()
        .gap(space(2.))
        .text_size(theme::size::XS)
        .text_color(t.muted_foreground)
        .child(
            div()
                .min_w_0()
                .truncate()
                .child(crate::kit::rtl_line(peek.words.clone())),
        )
        .child(band)
        .test_support()
}

/// How long a flash lasts.
pub(super) const FLASH: std::time::Duration = std::time::Duration::from_millis(1150);

/// How strong the flash's ring is `delta` (0 to 1) of the way through [`FLASH`]: full until a fifth of the way,
/// then easing out to nothing (the keyframes' `cubic-bezier(0.22, 1, 0.36, 1)` between them, close enough as a quint).
pub(super) fn flash_strength(delta: f32) -> f32 {
    const HOLD: f32 = 0.2;
    if delta <= HOLD {
        return 1.;
    }
    let along = ((delta - HOLD) / (1. - HOLD)).clamp(0., 1.);
    (1. - along).powi(5)
}

/// Whether a row is dimmed: hidden items, and items cut to the clipboard.
pub(super) fn is_dim(entry: &FileEntry, cut: bool) -> bool {
    is_hidden(entry) || cut
}

/// How dim a row is drawn: hidden and cut items to 55%, an item being dragged out to 45% (`opacity-55`,
/// `opacity-45`); None for a plain row.
pub(super) fn dimness(dim: bool, dragged: bool) -> Option<f32> {
    if dragged {
        Some(0.45)
    } else if dim {
        Some(0.55)
    } else {
        None
    }
}

/// Where an item is takes a little less of the free width than the name does (`minmax(0, 0.9fr)` against
/// `minmax(0, 1fr)`).
pub(super) fn where_track<E: Styled>(cell: E) -> E {
    let mut cell = cell.flex_1().min_w_0();
    cell.style().flex_grow = Some(0.9);
    cell
}

/// An item's name as it is drawn, and as its tooltip says it: that is the whole one. Drawn whole too, one string serves
/// both.
pub(crate) fn drawn_names(entry: &FileEntry, extensions: bool) -> (SharedString, SharedString) {
    let whole = isolate(entry.name.clone());
    let drawn = shown_name(&entry.name, entry.dir, extensions);
    if drawn.len() == entry.name.len() {
        (whole.clone(), whole)
    } else {
        (isolate(drawn.to_string()), whole)
    }
}

#[cfg(test)]
mod tests;
