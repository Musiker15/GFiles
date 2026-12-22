//! The page "General" of a drive (`Views/Properties/GeneralPage.xaml`): its label, how full it is, and the ways to
//! Windows' clean-up and to its window that formats.

use super::parts::{self, card, divider, in_full, text_line};
use super::{Failure, PageView, Saved, SharedHost, reason};
use fg_properties::DriveAbout;
use fg_theme::{FilesPalette, palette};
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_kit::theme::size;
use gpui_kit::component::progress::ProgressCircle;
use std::rc::Rc;

/// The ring that shows how full it is.
const RING: Pixels = px(60.);

/// What was asked for on the page.
pub(super) enum Asked {
    /// Enter was pressed in the label: all is to be saved.
    Save,
    /// Windows' window that formats is to be shown.
    Format,
}

/// The page of a drive.
pub(super) struct DrivePage {
    about: DriveAbout,
    label: Entity<InputState>,
    /// Whether Windows' window that formats is shown.
    formatting: bool,
    host: SharedHost,
    _heard: Subscription,
}

impl DrivePage {
    pub(super) fn new(about: DriveAbout, host: SharedHost, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let label = cx.new(|cx| InputState::new(window, cx).default_value(about.label.clone()));
        let heard = cx.subscribe(&label, |_, _, event: &InputEvent, cx| match event {
            InputEvent::PressEnter { .. } => cx.emit(Asked::Save),
            InputEvent::Change => cx.notify(),
            _ => {}
        });
        Self {
            about,
            label,
            formatting: false,
            host,
            _heard: heard,
        }
    }

    pub(super) fn letter(&self) -> char {
        self.about.letter
    }

    pub(super) fn set_formatting(&mut self, formatting: bool, cx: &mut Context<Self>) {
        self.formatting = formatting;
        cx.notify();
    }

    /// The box the label is typed in.
    #[cfg(test)]
    pub(super) fn label_input(&self) -> Entity<InputState> {
        self.label.clone()
    }

    /// The ring and the label.
    fn overview(&self, p: &FilesPalette) -> AnyElement {
        let percent = percent(&self.about);
        let letter = format!("({}:)", self.about.letter);
        let full = t!("{percent}% used", percent = percent);
        let ring = div()
            .id("fg-properties-ring")
            .test_support()
            .relative()
            .flex_none()
            .size(RING)
            .child(
                ProgressCircle::new("fg-properties-used")
                    .value(f32::from(percent))
                    .color(p.accent)
                    .accessibility_label(full)
                    .size(RING),
            )
            .child(
                row()
                    .absolute()
                    .inset_0()
                    .justify_center()
                    .text_size(size::XS)
                    .child(format!("{percent}%")),
            );
        let name = if self.about.can_be_named() {
            row_start()
                .id("fg-properties-name")
                .test_support()
                .gap(px(8.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Input::new(&self.label).aria_label(t!("Name"))),
                )
                .child(div().flex_none().text_color(p.text_secondary).child(letter))
        } else {
            let told = SharedString::from(format!("{} {letter}", self.about.label).trim_start().to_owned());
            row_start()
                .id("fg-properties-name")
                .role(Role::Heading)
                .aria_label(told.clone())
                .test_support()
                .child(told)
        };
        card(p)
            .p(px(12.))
            .child(
                row_start()
                    .gap(px(16.))
                    .child(ring)
                    .child(div().flex_1().min_w_0().child(name)),
            )
            .into_any_element()
    }

    /// How much is on it, and what it is made with.
    fn details(&self, p: &FilesPalette) -> AnyElement {
        let about = &self.about;
        card(p)
            .p(px(16.))
            .gap(px(8.))
            .child(text_line("used", t!("Used space"), in_full(about.used), p))
            .child(text_line("free", t!("Free space"), in_full(about.free), p))
            .child(text_line("capacity", t!("Capacity"), in_full(about.capacity), p))
            .child(divider(p))
            .child(text_line(
                "file-system",
                t!("File system"),
                about.file_system.clone().into(),
                p,
            ))
            .into_any_element()
    }

    /// What Windows can do with it. None for a drive it does nothing for.
    fn actions(&self, p: &FilesPalette, cx: &Context<Self>) -> Option<AnyElement> {
        let cleans = !self.about.network && !self.about.disc;
        let host = Rc::clone(&self.host);
        let clean = Button::new("fg-properties-clean-up")
            .label(t!("Clean up the drive"))
            .on_click(move |_, _, cx| host.clean_up(cx));
        let format = Button::new("fg-properties-format")
            .label(t!("Format the drive…"))
            .loading(self.formatting)
            .disabled(self.formatting)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(Asked::Format)));
        cleans.then(|| {
            card(p)
                .p(px(16.))
                .child(
                    row_start()
                        .gap(px(8.))
                        .flex_wrap()
                        .child(clean)
                        .when(self.about.can_be_formatted(), |row| row.child(format)),
                )
                .into_any_element()
        })
    }
}

/// How full `drive` is, in hundredths.
fn percent(drive: &DriveAbout) -> u8 {
    let hundredths = u128::from(drive.used) * 100 / u128::from(drive.capacity.max(1));
    u8::try_from(hundredths.min(100)).unwrap_or(100)
}

impl EventEmitter<Asked> for DrivePage {}

impl PageView for DrivePage {
    /// An empty label is one too: it takes the drive's away.
    fn is_changed(&self, cx: &App) -> bool {
        self.about.can_be_named() && *self.label.read(cx).value().trim() != self.about.label
    }

    fn save(&mut self, cx: &mut Context<Self>) -> Task<Saved> {
        let typed = self.label.read(cx).value().trim().to_owned();
        let host = Rc::clone(&self.host);
        let naming = host.set_label(&self.about.root, &typed, cx);
        cx.spawn(async move |this, cx| {
            if let Err(error) = naming.await {
                return Err(vec![Failure {
                    what: t!("Name"),
                    reason: reason(&error),
                }]);
            }
            this.update(cx, |this, cx| {
                this.about.label = typed;
                cx.notify();
            })
            .ok();
            Ok(())
        })
    }
}

impl Render for DrivePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let mut cards = vec![self.overview(&p), self.details(&p)];
        cards.extend(self.actions(&p, cx));
        parts::page("fg-properties-general", t!("General"), cards)
    }
}
