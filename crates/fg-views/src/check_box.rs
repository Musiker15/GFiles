//! A check box that mirrors where the language is read from right to left.

use glint_kit::i18n;
use glint_kit::kit::prelude::*;

/// A [`Checkbox`] whose box stands where reading starts: before its label, on the right in Arabic. The kit's own is
/// always on the left.
pub fn check_box(id: impl Into<ElementId>) -> Checkbox {
    let check = Checkbox::new(id);
    if i18n::is_rtl() {
        check.flex_row_reverse().text_right()
    } else {
        check
    }
}
