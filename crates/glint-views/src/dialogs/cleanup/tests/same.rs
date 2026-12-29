//! Tests of the duplicate files: one of each group always stays.

use super::*;
use crate::dialogs::cleanup::rules::{SortKey, one_stays};
use std::collections::HashSet;

const A: &str = "C:\\Pics\\holiday.jpg";
const B: &str = "C:\\Pics\\Backup\\holiday.jpg";
const C: &str = "C:\\Pics\\new\\IMG_1.jpg";
const D: &str = "C:\\Pics\\cat.png";
const E: &str = "C:\\Pics\\cat (2).png";

/// Three files of 3 MB, of which `B` is the oldest and `C` the newest, and two of 1 MB with one date, of which `E` was
/// made here first.
fn pairs() -> Scan {
    let made = |path: &str, size: u64, date: i64, content: &str, made: i64| Item {
        made,
        ..item(path, size, date, content)
    };
    scan_of(vec![
        made(A, 3 * MB, 2_000, "one", 10),
        made(B, 3 * MB, 1_000, "one", 20),
        made(C, 3 * MB, 3_000, "one", 30),
        made(D, MB, 5_000, "two", 40),
        made(E, MB, 5_000, "two", 30),
    ])
}

fn set(paths: &[&str]) -> HashSet<String> {
    paths.iter().map(ToString::to_string).collect()
}

/// The dialog over [`pairs`], with a disk that has them.
fn open_pairs(cx: &mut VisualTestContext) -> (Arc<Fake>, FakeDisk, Entity<CleanupDialog>) {
    let disk = FakeDisk::new();
    for (folder, name, size) in [
        ("C:\\Pics", "holiday.jpg", 3 * MB),
        ("C:\\Pics\\Backup", "holiday.jpg", 3 * MB),
        ("C:\\Pics\\new", "IMG_1.jpg", 3 * MB),
    ] {
        disk.folder(folder, vec![file(folder, name, size, 0)]);
    }
    with_explorer(cx, &disk);
    let fake = Fake::new();
    fake.answer(Kind::Same, Answer::Found(pairs()));
    let view = open_dialog(cx, "C:\\Pics", Kind::Same, &fake);
    settle(cx, |cx| has_check(cx, "Backup\\holiday.jpg"));
    (fake, disk, view)
}

fn chosen(cx: &VisualTestContext, view: &Entity<CleanupDialog>) -> HashSet<String> {
    view.read_with(cx, |view, cx| (*view.model().read(cx).chosen()).clone())
}

/// The line that shows `path`.
fn line_of(cx: &mut VisualTestContext, view: &Entity<CleanupDialog>, start: &str) -> usize {
    let lines = view.read_with(cx, |view, cx| match view.model().read(cx).outcome(Kind::Same) {
        Some(super::super::model::Outcome::Ready(ready)) => ready.lines.len(),
        _ => 0,
    });
    (0..lines)
        .find(|&ix| label_of(cx, ("cleanup-line", ix)).is_some_and(|label| label.starts_with(start)))
        .unwrap_or_else(|| panic!("no line {start}"))
}

#[test]
fn the_helpers_leave_the_one_they_name() {
    let items = pairs().items;
    let stays = |helper: Helper| -> Vec<&str> {
        let picked = helper.pick(&items, 0);
        let left = items.iter().enumerate().filter(|(ix, _)| !picked.contains(ix));
        left.map(|(_, item)| item.path.as_str()).collect()
    };
    // Of two with one date the one that was made here first is the original.
    assert_eq!(stays(Helper::KeepOldest), [B, E]);
    assert_eq!(stays(Helper::KeepNewest), [C, D]);
    assert_eq!(stays(Helper::KeepShortestPath), [A, D]);
    assert_eq!(Kind::Same.helpers().len(), 3);
}

/// A date that isn't known doesn't make a file the oldest.
#[test]
fn a_file_without_a_date_isnt_the_oldest() {
    let items = [item("C:\\a", 1, 0, "x"), item("C:\\b", 1, 9, "x")];
    assert_eq!(Helper::KeepOldest.pick(&items, 0), [0]);
}

#[test]
fn never_are_all_of_a_group_chosen() {
    let items = pairs().items;
    let left = |all: &[&str], before: &[&str]| {
        let mut chosen = set(all);
        one_stays(&items, &mut chosen, &set(before));
        chosen
    };
    assert_eq!(left(&[A, B, C, D, E], &[]), set(&[A, C, D]));
    // What was chosen before stays chosen.
    assert_eq!(left(&[A, B, C], &[A, B]), set(&[A, B]));
    assert_eq!(left(&[A, B, D], &[]), set(&[A, B, D]));
}

#[test]
fn a_group_is_named_after_its_file_and_says_what_it_frees() {
    let ready = Ready::new(Kind::Same, pairs());
    let groups: Vec<(&str, usize, u64)> = ready
        .groups
        .iter()
        .map(|group| (group.title.as_str(), group.most, group.size))
        .collect();
    assert_eq!(groups, [("holiday.jpg", 2, 6 * MB), ("cat.png", 1, MB)]);
    assert_eq!(
        Kind::Same.badge(&ready.scan),
        format!("{} in duplicates", format_size(7 * MB))
    );
    let said = summary(Kind::Same, &ready.scan);
    assert!(
        said.contains("5 files") && said.contains(&format!("{} to free", format_size(7 * MB))),
        "{said}"
    );
    // A search that hides one of them can choose all it shows.
    let sort = crate::dialogs::cleanup::rules::Sort {
        key: SortKey::Size,
        desc: true,
    };
    let shown = ready.projected(
        "holiday",
        sort,
        crate::dialogs::cleanup::rules::Grouping::Ecosystem,
        &HashSet::new(),
    );
    assert_eq!((shown.groups[0].items.len(), shown.groups[0].most), (2, 2));
    assert_eq!(shown.groups[0].size, 6 * MB);
}

/// What has no double any more is no duplicate: its double was recycled or is ignored now.
#[test]
fn a_file_left_alone_is_no_group() {
    let mut scan = pairs();
    scan.items.retain(|item| item.path != E);
    let ready = Ready::new(Kind::Same, scan);
    assert_eq!(ready.groups.len(), 1);
    assert_eq!(ready.scan.items.len(), 3);
    assert_eq!(ready.scan.total, 9 * MB);
}

#[gpui_kit::test]
fn the_last_one_of_a_group_cannot_be_chosen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let (_fake, _disk, view) = open_pairs(&mut visual);
    for start in ["holiday.jpg,", "Backup\\holiday.jpg"] {
        let line = line_of(&mut visual, &view, start);
        click(&mut visual, ("cleanup-line", line));
    }
    assert_eq!(chosen(&visual, &view), set(&[A, B]));
    assert_eq!(testing::notices(&mut visual), 0);
    // The third one stays, and the window says why.
    let line = line_of(&mut visual, &view, "new\\IMG_1.jpg");
    click(&mut visual, ("cleanup-line", line));
    assert_eq!(chosen(&visual, &view), set(&[A, B]));
    assert_eq!(testing::notices(&mut visual), 1);
    // The heading has all it can have: a click on it lets go of them, and the next takes all but the oldest.
    assert_eq!(checked(&mut visual, "holiday.jpg ·"), Some(true));
    click(&mut visual, ("cleanup-line", 0usize));
    assert_eq!(chosen(&visual, &view), set(&[]));
    click(&mut visual, ("cleanup-line", 0usize));
    assert_eq!(chosen(&visual, &view), set(&[A, C]));
}

#[gpui_kit::test]
fn choosing_everything_and_a_search_leave_one_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let (_fake, _disk, view) = open_pairs(&mut visual);
    let focus = view.read_with(&visual, |view, _| view.focus_handle().clone());
    visual.update(|window, cx| window.focus(&focus, cx));
    visual.simulate_keystrokes("ctrl-a");
    assert_eq!(chosen(&visual, &view), set(&[A, C, D]));
    // Only what is listed is chosen, and the oldest of all of them stays although the search hides it.
    let query = view.read_with(&visual, |view, _| view.query.clone());
    testing::type_into(&mut visual, &query, "new");
    click(&mut visual, ("cleanup-helper", 0usize));
    assert_eq!(chosen(&visual, &view), set(&[C]));
}

#[gpui_kit::test]
fn right_before_recycling_the_one_that_stays_is_looked_at(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let (fake, disk, view) = open_pairs(&mut visual);
    let said: Rc<std::cell::RefCell<Vec<CleanupEvent>>> = Rc::default();
    let heard = said.clone();
    let model = view.read_with(&visual, |view, _| view.model().clone());
    let _subscription = visual.update(|_, cx| {
        cx.subscribe(&model, move |_, event: &CleanupEvent, _| {
            heard.borrow_mut().push(event.clone());
        })
    });
    click(&mut visual, ("cleanup-helper", 0usize));
    // The cat that stays has changed, so its double stays too.
    *lock(&fake.may_go) = Some(vec![A.into(), C.into()]);
    *lock(&fake.gone) = vec![A.into(), C.into()];
    click(&mut visual, "cleanup-recycle");
    click(&mut visual, "confirm-ok");
    settle(&mut visual, |_| disk.ops().len() == 1);
    assert_eq!(
        disk.ops(),
        [FileOp::Delete {
            paths: vec![A.into(), C.into()],
            how: explorer::Deleting::ToRecycleBin,
            confirm: explorer::Confirmation::Ask,
        }]
    );
    let asked: Vec<(Vec<String>, Vec<String>)> = lock(&fake.spares)
        .iter()
        .map(|group| {
            let paths = |items: &[Item]| items.iter().map(|item| item.path.clone()).collect();
            (paths(&group.going), paths(&group.staying))
        })
        .collect();
    assert_eq!(
        asked,
        [
            (vec![A.into(), C.into()], vec![B.into()]),
            (vec![D.into()], vec![E.into()])
        ]
    );
    // One notice says that one stays, the other what went. What has no double any more isn't listed.
    settle(&mut visual, |cx| !has_check(cx, "Backup\\holiday.jpg"));
    assert!(
        matches!(
            said.borrow().as_slice(),
            [
                CleanupEvent::Changed { count: 1 },
                CleanupEvent::Recycled {
                    kind: Kind::Same,
                    count: 2,
                    stayed: 0,
                    ..
                }
            ]
        ),
        "{:?}",
        said.borrow()
    );
    assert_eq!(chosen(&visual, &view), set(&[D]));
}

#[gpui_kit::test]
fn nothing_goes_when_no_one_that_stays_is_as_it_was(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let (fake, disk, view) = open_pairs(&mut visual);
    click(&mut visual, ("cleanup-helper", 0usize));
    *lock(&fake.may_go) = Some(Vec::new());
    click(&mut visual, "cleanup-recycle");
    click(&mut visual, "confirm-ok");
    // It looks again, because what it lists is out of date.
    settle(&mut visual, |_| fake.scans().len() == 2);
    visual.run_until_parked();
    assert_eq!(disk.ops(), []);
    assert_eq!(testing::notices(&mut visual), 1);
    assert!(!view.read_with(&visual, |view, cx| view.model().read(cx).busy()));
}

/// Until the look is over nothing else can be started, and when it fails nothing goes.
#[gpui_kit::test]
fn nothing_goes_while_it_looks_or_when_it_cannot(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let (fake, disk, view) = open_pairs(&mut visual);
    let (word, waits) = async_channel::bounded(1);
    *lock(&fake.spare_waits) = Some(waits);
    let busy = |visual: &VisualTestContext| view.read_with(visual, |view, cx| view.model().read(cx).busy());
    click(&mut visual, ("cleanup-helper", 0usize));
    click(&mut visual, "cleanup-recycle");
    click(&mut visual, "confirm-ok");
    visual.run_until_parked();
    assert!(busy(&visual));
    assert_eq!(disk.ops(), []);
    word.try_send(false).unwrap();
    settle(&mut visual, |cx| !busy(cx));
    assert_eq!(disk.ops(), []);
    assert_eq!(testing::notices(&mut visual), 1);
    assert_eq!(chosen(&visual, &view), set(&[A, C, D]));
}

/// The one that was to stay went meanwhile: of what is left one stays.
#[gpui_kit::test]
fn a_look_again_leaves_one_unchosen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let (fake, _disk, view) = open_pairs(&mut visual);
    click(&mut visual, ("cleanup-helper", 0usize));
    assert_eq!(chosen(&visual, &view), set(&[A, C, D]));
    let model = view.read_with(&visual, |view, _| view.model().clone());
    visual.update(|_, cx| model.update(cx, |model, cx| model.ignore(B, cx)));
    settle(&mut visual, |cx| {
        fake.scans().len() == 2 && !has_check(cx, "Backup\\holiday.jpg")
    });
    assert_eq!(chosen(&visual, &view), set(&[C, D]));
}

/// The buttons that choose and the one that recycles are all in the dialog, however narrow it is and whatever the
/// language: Recycle goes below the others when they don't fit beside it.
#[gpui_kit::test]
fn the_buttons_have_room(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let (_fake, _disk, _view) = open_pairs(&mut visual);
    click(&mut visual, ("cleanup-helper", 0usize));
    let fit = |visual: &mut VisualTestContext| {
        let list = bounds_of(visual, "cleanup-found");
        let mut buttons: Vec<_> = (0..3usize)
            .map(|ix| by_id(visual, ("cleanup-helper", ix)).bounds())
            .collect();
        buttons.extend(["cleanup-none", "cleanup-recycle"].map(|id| bounds_of(visual, id)));
        for (ix, button) in buttons.iter().enumerate() {
            assert!(
                button.left() >= list.left() && button.right() <= list.right(),
                "{button:?} in {list:?}"
            );
            assert!(
                buttons[..ix].iter().all(|other| !other.intersects(button)),
                "{ix} is on another one"
            );
        }
        buttons[4].top() > buttons[0].top()
    };
    assert!(!fit(&mut visual), "one row in a window of the usual size");
    visual.simulate_resize(size(px(760.), px(700.)));
    visual.run_until_parked();
    assert!(fit(&mut visual), "two rows in a narrow one");
}
