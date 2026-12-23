//! Check boxes stand where reading starts.

use crate::check_box::check_box;
use crate::testing::open;
use glint_explorer::explorer::fake::FakeDisk;
use glint_kit::kit::prelude::*;
use glint_views::testing as glint;
use gpui_kit::TestAppContext;

struct Boxes;

impl Render for Boxes {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let word = |id: &'static str| div().id(id).test_support().w(px(40.)).h(px(10.));
        // One as wide as the window and one as wide as its words.
        col()
            .size_full()
            .child(check_box("wide").child(row_start().child(word("wide-word"))))
            .child(row_start().child(check_box("narrow").child(word("narrow-word"))))
    }
}

#[gpui_kit::test]
fn the_box_is_left_of_its_words_and_right_of_them_where_reading_starts_there(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    for rtl in [false, true] {
        let disk = FakeDisk::new();
        disk.folder("C:\\x", Vec::new());
        let (mut visual, _) = open(cx, &disk, "C:\\x", rtl, |_, _| Boxes);
        let mut room = |check: &'static str, word: &'static str| {
            let (check, word) = (
                glint::bounds_of(&mut visual, check),
                glint::bounds_of(&mut visual, word),
            );
            (word.left() - check.left(), check.right() - word.right())
        };
        let rooms = [room("wide", "wide-word"), room("narrow", "narrow-word")];
        glint::set_rtl(false);
        for room in rooms {
            let (before, after) = if rtl { (room.1, room.0) } else { room };
            assert!(before >= px(16.) && before < px(40.), "rtl {rtl}: {before} for the box");
            assert!(after >= px(0.), "rtl {rtl}: {after}");
        }
    }
}
