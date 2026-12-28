//! Compress with options: what the archive is called and becomes, how hard it is packed, its password and the size of
//! its parts. The password is never kept: it lives in the dialog's two boxes, which go with the dialog.

use crate::components::segments::{Segment, segmented};
use crate::explorer::Subject;
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_core::actions::valid_name;
use glint_model::archives::{CompressFormat, PackLevel, Packing};
use glint_model::format::plural;
use std::rc::Rc;

/// The formats, as the dialog offers them.
const FORMATS: [CompressFormat; 4] = [
    CompressFormat::Zip,
    CompressFormat::SevenZ,
    CompressFormat::TarGz,
    CompressFormat::TarZst,
];

const MB: u64 = 1 << 20;

/// The sizes a part of an archive is offered in. A FAT32 drive holds files under 4 GB.
const FAT32: u64 = 4092 * MB;

/// How the archive is split.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Split {
    No,
    At(u64),
    /// At the size typed.
    Own,
}

/// What runs when Compress is pressed: how to pack, and the archive's name without its ending.
type RunCompress = Rc<dyn Fn(Packing, String, &mut Window, &mut App)>;

/// The dialog of Compress with options.
pub struct CompressDialog {
    name: Entity<InputState>,
    format: CompressFormat,
    level: PackLevel,
    password: Entity<InputState>,
    again: Entity<InputState>,
    split: Split,
    /// The size of a part in MB, for [`Split::Own`].
    own: Entity<InputState>,
    run: RunCompress,
    _subscriptions: Vec<Subscription>,
}

impl CompressDialog {
    /// A dialog that suggests `name` and calls `run(packing, name, ..)` on Compress.
    pub fn new(
        name: &str,
        run: impl Fn(Packing, String, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).default_value(name.to_owned()));
        let password = cx.new(|cx| InputState::new(window, cx).masked(true).placeholder(t!("Password")));
        let again = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder(t!("The password again"))
        });
        let own = cx.new(|cx| InputState::new(window, cx).default_value("700"));
        let subscriptions = [&name, &password, &again, &own]
            .map(|input| {
                cx.subscribe_in(input, window, |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => this.submit(window, cx),
                    InputEvent::Change => cx.notify(),
                    _ => {}
                })
            })
            .into();
        Self {
            name,
            format: CompressFormat::Zip,
            level: PackLevel::Normal,
            password,
            again,
            split: Split::No,
            own,
            run: Rc::new(run),
            _subscriptions: subscriptions,
        }
    }

    /// The archive's name without its ending, which may have been typed along. None when Windows doesn't take it.
    fn named(&self, cx: &App) -> Option<String> {
        let typed = self.name.read(cx).value();
        let typed = typed.trim();
        let ending = format!(".{}", self.format.ext());
        let stem = typed
            .len()
            .checked_sub(ending.len())
            .and_then(|at| typed.split_at_checked(at))
            .filter(|(_, last)| last.eq_ignore_ascii_case(&ending))
            .map_or(typed, |(stem, _)| stem);
        (!stem.trim().is_empty() && valid_name(&format!("{stem}{ending}"), false)).then(|| stem.to_owned())
    }

    /// Both boxes hold the same.
    fn same_twice(&self, cx: &App) -> bool {
        self.password.read(cx).value() == self.again.read(cx).value()
    }

    /// The password can protect an archive of the format. Programs don't agree on how a zip's is read when it has other
    /// letters than those of English: 7-Zip makes none with such a one, and opens none.
    fn suits_format(&self, cx: &App) -> bool {
        self.format != CompressFormat::Zip || self.password.read(cx).value().is_ascii()
    }

    /// The size of a part, if there are to be parts.
    ///
    /// # Errors
    ///
    /// When what was typed is no size.
    fn part(&self, cx: &App) -> Result<Option<u64>, ()> {
        match self.split {
            _ if !self.format.can_be_split() => Ok(None),
            Split::No => Ok(None),
            Split::At(size) => Ok(Some(size)),
            Split::Own => {
                let typed = self.own.read(cx).value().trim().parse::<u64>().ok();
                typed
                    .filter(|&mb| mb > 0)
                    .and_then(|mb| mb.checked_mul(MB))
                    .map(Some)
                    .ok_or(())
            }
        }
    }

    /// What was chosen, once it can be done.
    fn chosen(&self, cx: &App) -> Option<(Packing, String)> {
        let name = self.named(cx)?;
        let part = self.part(cx).ok()?;
        let password = if self.format.can_have_password() {
            if !self.same_twice(cx) || !self.suits_format(cx) {
                return None;
            }
            Some(self.password.read(cx).value().to_string()).filter(|password| !password.is_empty())
        } else {
            None
        };
        let packing = Packing {
            format: self.format,
            level: self.level,
            password,
            part,
        };
        Some((packing, name))
    }

    /// Compresses, if what was chosen can be done.
    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((packing, name)) = self.chosen(cx) else {
            return;
        };
        let run = self.run.clone();
        window.close_dialog(cx);
        run(packing, name, window, cx);
    }

    /// Some options of which one is chosen, under what they are for.
    fn options<T: Copy + PartialEq + 'static>(
        id: &'static str,
        says: &SharedString,
        chosen: T,
        options: Vec<Segment<T>>,
        choose: impl Fn(&mut Self, T) + 'static,
        cx: &mut Context<Self>,
    ) -> Div {
        let this = cx.weak_entity();
        let options = segmented(
            id,
            says.clone(),
            &chosen,
            options,
            move |value, _, cx| {
                this.update(cx, |this, cx| {
                    choose(this, value);
                    cx.notify();
                })
                .ok();
            },
            cx,
        );
        part(says).child(row_start().child(options))
    }

    /// The two boxes for a password, with what it protects.
    fn password_part(&self, cx: &App) -> Div {
        let t = theme::tokens(cx);
        let mismatch = !self.again.read(cx).value().is_empty() && !self.same_twice(cx);
        let hides = if self.format == CompressFormat::SevenZ {
            t!("The names of the files are hidden too.")
        } else {
            t!("The names of the files can still be read.")
        };
        part(&t!("Password (optional)"))
            .child(
                row_start()
                    .w_full()
                    .gap(space(2.))
                    .child(
                        div()
                            .flex_1()
                            .child(Input::new(&self.password).aria_label(t!("Password"))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .child(Input::new(&self.again).aria_label(t!("The password again"))),
                    ),
            )
            .when(mismatch, |this| {
                this.child(wrong("compress-mismatch", t!("The two aren't the same."), cx))
            })
            .when(!self.suits_format(cx), |this| {
                this.child(wrong(
                    "compress-password-letters",
                    t!("Other programs can't open a zip whose password has letters like ä or é. Leave them out, or choose 7z."),
                    cx,
                ))
            })
            .child(
                div()
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(t!(
                        "AES-256. Glint doesn't keep the password: without it, nothing in the archive can be read."
                    ))
                    .child(hides),
            )
    }

    /// Whether and where the archive is split.
    fn split_part(&self, cx: &mut Context<Self>) -> Div {
        let t = theme::tokens(cx).clone();
        let is_own = self.split == Split::Own;
        let bad = self.part(cx).is_err();
        Self::options(
            "compress-split",
            &t!("Split into parts"),
            self.split,
            vec![
                Segment::new(Split::No, t!("One file")),
                Segment::new(Split::At(25 * MB), "25 MB"),
                Segment::new(Split::At(100 * MB), "100 MB"),
                Segment::new(Split::At(FAT32), "4 GB (FAT32)"),
                Segment::new(Split::Own, t!("Own size")),
            ],
            |this, split| this.split = split,
            cx,
        )
        .when(is_own, |this| {
            this.child(
                row_start()
                    .gap(space(2.))
                    .child(
                        div()
                            .w(px(96.))
                            .child(Input::new(&self.own).aria_label(t!("Size of a part in MB"))),
                    )
                    .child("MB"),
            )
        })
        .when(bad, |this| {
            this.child(wrong("compress-bad-size", t!("Type a whole number of MB."), cx))
        })
        .when(self.split != Split::No, |this| {
            this.child(
                div()
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(t!(
                        "All parts are needed to open the archive. GFiles and 7-Zip open it from the first one, File Explorer doesn't."
                    )),
            )
        })
    }
}

/// One part of the dialog, under what it is for.
fn part(says: &SharedString) -> Div {
    col()
        .w_full()
        .gap(space(1.))
        .child(div().text_size(theme::size::XS).child(says.clone()))
}

/// What keeps the archive from being made.
fn wrong(id: &'static str, says: SharedString, cx: &App) -> impl IntoElement {
    div()
        .id(id)
        .role(Role::Alert)
        .aria_label(says.clone())
        .test_support()
        .text_size(theme::size::XS)
        .text_color(theme::tokens(cx).destructive)
        .child(says)
}

/// A format's choice in the dialog.
fn format_label(format: CompressFormat) -> &'static str {
    match format {
        CompressFormat::Zip => "zip",
        CompressFormat::SevenZ => "7z",
        CompressFormat::TarGz => "tar.gz",
        CompressFormat::TarZst => "tar.zst",
    }
}

impl Render for CompressDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ready = self.chosen(cx).is_some();
        super::main_action(cx, ready, Self::submit);
        let is_named = self.named(cx).is_some();
        let formats = Self::options(
            "compress-format",
            &t!("Format"),
            self.format,
            FORMATS.map(|format| Segment::new(format, format_label(format))).into(),
            |this, format| this.format = format,
            cx,
        );
        let levels = self.format.has_levels().then(|| {
            Self::options(
                "compress-level",
                &t!("Packed"),
                self.level,
                vec![
                    Segment::new(PackLevel::Fast, t!("Fast")),
                    Segment::new(PackLevel::Normal, t!("Normal")),
                    Segment::new(PackLevel::Small, t!("Small")),
                ],
                |this, level| this.level = level,
                cx,
            )
        });
        let password = self.format.can_have_password().then(|| self.password_part(cx));
        let split = self.format.can_be_split().then(|| self.split_part(cx));
        let unprotected = !self.format.can_have_password() && !self.password.read(cx).value().is_empty();
        col()
            .id("compress-options")
            .role(Role::Group)
            .aria_label(t!("Compress with options"))
            .test_support()
            .gap(space(3.))
            .text_size(theme::size::SM)
            .text_start()
            .pt(space(1.))
            .child(
                part(&t!("Name"))
                    .child(
                        row_start()
                            .w_full()
                            .gap(space(2.))
                            .child(div().flex_1().child(Input::new(&self.name).aria_label(t!("Name"))))
                            .child(format!(".{}", self.format.ext())),
                    )
                    .when(!is_named, |this| {
                        this.child(wrong("compress-bad-name", t!("Windows doesn't take this name."), cx))
                    }),
            )
            .child(formats)
            .children(levels)
            .children(password)
            .when(unprotected, |this| {
                this.child(wrong(
                    "compress-unprotected",
                    t!("A tar can't have a password. The one you typed is left out."),
                    cx,
                ))
            })
            .children(split)
            .child(super::last_line([
                super::cancel_button("compress-cancel"),
                Button::new("compress-go")
                    .primary()
                    .label(t!("Compress"))
                    .disabled(!ready)
                    .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
            ]))
    }
}

/// Asks how to compress `what`, suggesting `name` for the archive, then calls `run(packing, name)`, which starts the
/// compression: "Compress to > With options…" (`MenuEvent::CompressWithOptions`).
pub fn ask_compress(
    window: &mut Window,
    cx: &mut App,
    what: &Subject,
    name: &str,
    run: impl Fn(Packing, String, &mut Window, &mut App) + 'static,
) {
    let view = cx.new(|cx| CompressDialog::new(name, run, window, cx));
    let input = view.read(cx).name.clone();
    super::show(window, cx, compress_title(what), px(460.), view);
    input.update(cx, |input, cx| {
        input.focus(window, cx);
        input.select_all(window, cx);
    });
}

/// The title of the dialog, which names one item in the sentence's own quotes or counts several.
fn compress_title(what: &Subject) -> SharedString {
    match what {
        Subject::One(name) => t!("Compress “{name}”", name = isolate(name.clone())),
        Subject::Many(count) => t!("Compress {what}", what = plural(*count, "item")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{self, Host, has, role_of, type_into};
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{TestAppContext, VisualTestContext};
    use std::cell::RefCell;

    type Asked = Rc<RefCell<Vec<(Packing, String)>>>;

    /// The dialog in a window, and what it asks for.
    fn open(cx: &mut TestAppContext, name: &str) -> (VisualTestContext, Entity<CompressDialog>, Asked) {
        cx.update(testing::init);
        let mut visual = testing::open_window(cx, |_, cx| cx.new(|_| Host)).0;
        let asked: Asked = Rc::default();
        let sink = asked.clone();
        let view = visual.update(|window, cx| {
            let view = cx.new(|cx| {
                CompressDialog::new(
                    name,
                    move |packing, name, _, _| sink.borrow_mut().push((packing, name)),
                    window,
                    cx,
                )
            });
            crate::dialogs::show(window, cx, "Compress".into(), px(460.), view.clone());
            view
        });
        visual.run_until_parked();
        (visual, view, asked)
    }

    fn click(visual: &mut VisualTestContext, id: &'static str) {
        visual.update(|window, cx| {
            window.render_frame(cx);
            window.click(id, cx);
        });
        visual.run_until_parked();
    }

    fn can_go(visual: &mut VisualTestContext) -> bool {
        visual.update(|window, cx| {
            window.render_frame(cx);
            window.find("compress-go").disabled() != Some(true)
        })
    }

    #[test]
    fn the_title_quotes_one_name_and_counts_several() {
        let _guard = testing::lock();
        assert_eq!(
            compress_title(&Subject::One("report.docx".into())),
            "Compress “report.docx”"
        );
        assert_eq!(compress_title(&Subject::Many(3)), "Compress 3 items");
    }

    #[gpui_kit::test]
    fn what_is_chosen_is_what_is_asked_for(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, view, asked) = open(cx, "Bilder");
        assert_eq!(role_of(&mut visual, "Format"), Some(Role::RadioGroup));
        click(&mut visual, "compress-format-1");
        click(&mut visual, "compress-level-2");
        click(&mut visual, "compress-split-4");
        let (own, first, second) = view.read_with(&visual, |v, _| (v.own.clone(), v.password.clone(), v.again.clone()));
        type_into(&mut visual, &own, "0");
        assert_eq!(role_of(&mut visual, "Type a whole number of MB."), Some(Role::Alert));
        assert!(!can_go(&mut visual));
        type_into(&mut visual, &own, "99999999999999999999");
        assert!(!can_go(&mut visual));
        type_into(&mut visual, &own, "50");
        type_into(&mut visual, &first, "kalimat-sirr");
        // One box alone isn't enough, for a slip would lock the archive for good.
        assert!(!can_go(&mut visual));
        type_into(&mut visual, &second, "kalimat");
        assert_eq!(role_of(&mut visual, "The two aren't the same."), Some(Role::Alert));
        visual.update(|window, cx| window.press("enter", cx));
        visual.run_until_parked();
        assert_eq!(*asked.borrow(), []);
        type_into(&mut visual, &second, "kalimat-sirr");
        assert!(!has(&mut visual, "The two aren't the same."));
        click(&mut visual, "compress-go");
        let packing = Packing {
            format: CompressFormat::SevenZ,
            level: PackLevel::Small,
            password: Some("kalimat-sirr".into()),
            part: Some(50 * MB),
        };
        assert_eq!(*asked.borrow(), [(packing, "Bilder".to_owned())]);
        visual.update(|window, cx| assert!(!window.has_active_dialog(cx)));
    }

    /// 7-Zip opens no zip with such a password, and makes none.
    #[gpui_kit::test]
    fn a_zip_gets_no_password_that_other_programs_read_differently(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, view, _) = open(cx, "Bilder");
        let (first, second) = view.read_with(&visual, |v, _| (v.password.clone(), v.again.clone()));
        for input in [&first, &second] {
            type_into(&mut visual, input, "pässwort");
        }
        let says =
            "Other programs can't open a zip whose password has letters like ä or é. Leave them out, or choose 7z.";
        assert!(has(&mut visual, says) && !can_go(&mut visual));
        click(&mut visual, "compress-format-1");
        assert!(!has(&mut visual, says) && can_go(&mut visual));
    }

    #[gpui_kit::test]
    fn without_a_choice_it_is_one_zip_without_a_password(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, _, asked) = open(cx, "Bilder");
        click(&mut visual, "compress-go");
        assert_eq!(*asked.borrow(), [(CompressFormat::Zip.into(), "Bilder".to_owned())]);
    }

    #[gpui_kit::test]
    fn a_tar_is_asked_for_without_what_it_cant_have(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, view, asked) = open(cx, "Bilder");
        click(&mut visual, "compress-split-1");
        let first = view.read_with(&visual, |v, _| v.password.clone());
        type_into(&mut visual, &first, "geheim");
        click(&mut visual, "compress-format-3");
        // Nobody is left to think that it is protected.
        assert!(has(
            &mut visual,
            "A tar can't have a password. The one you typed is left out."
        ));
        assert!(!has(&mut visual, "Split into parts") && !has(&mut visual, "Packed"));
        click(&mut visual, "compress-go");
        assert_eq!(*asked.borrow(), [(CompressFormat::TarZst.into(), "Bilder".to_owned())]);
    }

    #[gpui_kit::test]
    fn the_name_is_one_windows_takes_and_has_its_ending_once(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, view, _) = open(cx, "");
        assert!(!can_go(&mut visual));
        let name = view.read_with(&visual, |v, _| v.name.clone());
        for (typed, named) in [
            ("a/b", None),
            ("..\\weg", None),
            (" ", None),
            (".zip", None),
            ("Bilder.ZIP", Some("Bilder")),
            ("Bilder 2026.07", Some("Bilder 2026.07")),
            ("日本", Some("日本")),
        ] {
            type_into(&mut visual, &name, typed);
            assert_eq!(
                view.read_with(&visual, CompressDialog::named).as_deref(),
                named,
                "{typed}"
            );
            assert_eq!(can_go(&mut visual), named.is_some(), "{typed}");
        }
    }
}
