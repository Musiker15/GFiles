//! The column for the size on disk goes by what is on screen.

use super::*;
use glint_explorer::explorer::ViewMode;
use glint_model::columns::ColumnId;
use glint_model::entries::{Sort, SortKey};
use glint_model::props::{ON_DISK, PropId};
use std::collections::HashSet;

#[gpui_kit::test]
fn folders_are_measured_where_a_list_says_it_or_goes_by_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    disk.folder("C:\\x", vec![folder("C:\\x", "docs")]);
    disk.folder("C:\\x\\docs", vec![]);
    let mut visual = open(cx, &disk, "C:\\x");
    assert_eq!(crate::on_disk::shown(), HashSet::new());
    let id = PropId::new(ON_DISK).unwrap();
    let change = |visual: &mut VisualTestContext, what: &dyn Fn(&mut Explorer, &mut Context<Explorer>)| {
        visual.update(|_, cx| explorer::explorer(cx).update(cx, |e, cx| what(e, cx)));
        frame(visual);
    };
    change(&mut visual, &|e, cx| {
        e.set_columns(vec![ColumnId::Size, ColumnId::Property(id)], cx);
    });
    let here = HashSet::from([Path::new("C:\\x").to_path_buf()]);
    assert_eq!(crate::on_disk::shown(), here);
    let is_asked = crate::on_disk::measures_again(Path::new("C:\\x\\docs"), || press(&mut visual, "f5"));
    assert!(is_asked, "F5");
    change(&mut visual, &|e, cx| e.set_columns(vec![ColumnId::Size], cx));
    assert_eq!(crate::on_disk::shown(), HashSet::new());
    // The grid has no columns, and can be sorted by it.
    change(&mut visual, &|e, cx| {
        e.set_view(ViewMode::Grid, None, cx);
        let key = SortKey::Property(id);
        e.set_sort(Sort { key, desc: true }, cx);
    });
    assert_eq!(crate::on_disk::shown(), here);
}
