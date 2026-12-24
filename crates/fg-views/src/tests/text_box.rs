//! The text of boxes with several lines.

use crate::testing::{frame, open};
use glint_explorer::explorer::fake::FakeDisk;
use glint_kit::kit::prelude::*;
use glint_kit::kit::{Textarea, TextareaState};
use glint_views::testing as glint;
use gpui_kit::TestAppContext;

struct Lines(Entity<TextareaState>);

impl Render for Lines {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w(px(300.)).child(Textarea::new(&self.0).aria_label("Lines"))
    }
}

/// These boxes cut their lines themselves, apart from all other text. "C:" was left alone where what comes after it has
/// room on a line of its own, but not beside the drive.
#[gpui_kit::test]
fn a_path_of_any_length_stays_beside_its_drive(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let disk = FakeDisk::new();
    disk.folder("C:\\x", Vec::new());
    let (mut visual, view) = open(cx, &disk, "C:\\x", false, |window, cx| {
        Lines(cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 8)))
    });
    let input = visual.update(|_, cx| view.read(cx).0.clone());
    let mut lines = Vec::new();
    for length in 1..80 {
        let path = format!("C:\\{}", "a".repeat(length));
        visual.update(|window, cx| input.update(cx, |input, cx| input.set_value(path, window, cx)));
        frame(&mut visual);
        let mut top = |index| {
            let place = visual.update(|_, cx| input.read(cx).range_to_bounds(&(index..index)));
            place.expect("it is drawn").top()
        };
        let drive = top(0);
        assert_eq!(top(3), drive, "with {length} letters after the drive");
        lines.push(top(length + 3) > drive);
    }
    assert!(!lines[0] && lines[78], "from one line to several");
}
