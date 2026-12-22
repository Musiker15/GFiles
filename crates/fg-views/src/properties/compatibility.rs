//! The page "Compatibility" (`Views/Properties/CompatibilityPage.xaml`): how Windows runs an older program.

use super::parts::{self, card};
use super::{Failure, PageView, Saved, SharedHost, reason};
use crate::sidebar::id_of;
use fg_properties::{Colors, Compatibility, DpiBy, DpiFrom, Flag, Layers, Mode};
use fg_theme::{FilesPalette, palette};
use glint_kit::kit::prelude::*;
use glint_kit::t;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use std::path::PathBuf;

enum State {
    /// Nobody has opened the page yet.
    Closed,
    Reading,
    Failed(SharedString),
    Read {
        before: Compatibility,
        after: Layers,
    },
}

pub(super) struct CompatibilityPage {
    program: PathBuf,
    /// The window is about the program itself, and not about a shortcut to it.
    itself: bool,
    state: State,
    host: SharedHost,
}

/// One of several things that can be chosen, with its name.
type Choice<T> = (T, SharedString);

/// What `mode` is called. These are names, the same in every language.
fn mode_name(mode: Mode, layers: &Layers) -> SharedString {
    match mode {
        Mode::None => t!("None"),
        Mode::Vista => "Windows Vista".into(),
        Mode::VistaSp1 => "Windows Vista (Service Pack 1)".into(),
        Mode::VistaSp2 => "Windows Vista (Service Pack 2)".into(),
        Mode::Seven => "Windows 7".into(),
        Mode::Eight => "Windows 8".into(),
        // Windows' own word is all there is.
        Mode::Other => layers.other_mode().unwrap_or_default().to_owned().into(),
    }
}

fn colors_name(colors: Colors) -> SharedString {
    match colors {
        Colors::All => t!("No reduced color"),
        Colors::Eight => t!("8-bit (256) color"),
        Colors::Sixteen => t!("16-bit (65536) color"),
    }
}

fn dpi_from_name(from: DpiFrom) -> SharedString {
    match from {
        DpiFrom::None => t!("Do not adjust DPI"),
        DpiFrom::SignIn => t!("On Windows login"),
        DpiFrom::Start => t!("On this program start"),
    }
}

fn dpi_by_name(by: DpiBy) -> SharedString {
    match by {
        DpiBy::None => t!("Do not override DPI"),
        DpiBy::Advanced => t!("Advanced"),
        DpiBy::Application => t!("Application"),
        DpiBy::System => t!("System"),
        DpiBy::SystemEnhanced => t!("System (Enhanced)"),
    }
}

/// The word of `flag` in ids, and its name.
fn flag_name(flag: Flag) -> (&'static str, SharedString) {
    match flag {
        Flag::SmallScreen => ("small-screen", t!("Run in 640 × 480 screen resolution")),
        Flag::WholeScreen => ("whole-screen", t!("Disable full-screen optimizations")),
        Flag::Admin => ("admin", t!("Run as administrator")),
        Flag::Restart => ("restart", t!("Register this program for restart")),
    }
}

/// A card with a name and what sets it.
fn setting(name: SharedString, control: impl IntoElement, p: &FilesPalette) -> AnyElement {
    card(p)
        .child(
            row_start()
                .min_h(px(48.))
                .px(px(16.))
                .py(px(6.))
                .gap(px(12.))
                .child(div().flex_1().min_w_0().text_start().child(name))
                .child(control),
        )
        .into_any_element()
}

impl CompatibilityPage {
    pub(super) fn new(program: PathBuf, itself: bool, host: SharedHost) -> Self {
        Self {
            program,
            itself,
            state: State::Closed,
            host,
        }
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        self.state = State::Reading;
        let read = self.host.compatibility(&self.program, cx);
        cx.spawn(async move |this, cx| {
            let read = read.await;
            this.update(cx, |this, cx| {
                this.state = match read {
                    Ok(before) => State::Read {
                        after: before.layers.clone(),
                        before,
                    },
                    Err(error) => State::Failed(reason(&error)),
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn change(&mut self, cx: &mut Context<Self>, how: impl FnOnce(&mut Layers)) {
        if let State::Read { after, .. } = &mut self.state {
            how(after);
            cx.notify();
        }
    }

    /// The card of what is one of `choices`, `now` being the one that is chosen.
    fn choose<T: Copy + PartialEq + 'static>(
        (key, name): (&'static str, SharedString),
        now: T,
        choices: Vec<Choice<T>>,
        set: fn(&mut Layers, T),
        p: &FilesPalette,
        cx: &Context<Self>,
    ) -> AnyElement {
        let chosen = choices
            .iter()
            .find(|(choice, _)| *choice == now)
            .map(|(_, name)| name.clone())
            .unwrap_or_default();
        let this = cx.weak_entity();
        let button = Button::new(id_of("fg-properties-compatibility", key))
            .outline()
            .label(chosen.clone())
            .dropdown_caret(true)
            .accessibility_label(SharedString::from(format!("{name}: {chosen}")))
            .dropdown_menu(move |menu, _, _| {
                choices.iter().cloned().fold(menu, |menu, (choice, name)| {
                    let this = this.clone();
                    menu.item(
                        PopupMenuItem::new(name)
                            .checked(choice == now)
                            .on_click(move |_, _, cx| {
                                this.update(cx, |this, cx| this.change(cx, |layers| set(layers, choice)))
                                    .ok();
                            }),
                    )
                })
            });
        setting(name, button, p)
    }

    /// The card that starts Windows' troubleshooter.
    fn troubleshoot(&self, p: &FilesPalette) -> AnyElement {
        let (host, program) = (self.host.clone(), self.program.clone());
        let button = Button::new("fg-properties-troubleshoot")
            .outline()
            .icon(IconName::ExternalLink)
            .label(t!("Run"))
            .accessibility_label(t!("Run compatibility troubleshooter"))
            .on_click(move |_, _, cx| host.troubleshoot(&program, cx));
        setting(t!("Run compatibility troubleshooter"), button, p)
    }

    fn settings(
        &self,
        before: &Compatibility,
        after: &Layers,
        p: &FilesPalette,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let mut cards = Vec::new();
        if before.for_everyone {
            let said = t!(
                "There are settings for all users as well, which also apply. Only the compatibility settings of Windows can change those."
            );
            let said = div()
                .id("fg-properties-compatibility-everyone")
                .role(Role::Note)
                .aria_label(said.clone())
                .test_support()
                .text_start()
                .child(said);
            cards.push(card(p).p(px(16.)).child(said).into_any_element());
        }
        if before.troubleshooter {
            cards.push(self.troubleshoot(p));
        }
        let mut modes: Vec<_> = Mode::ALL.map(|mode| (mode, mode_name(mode, after))).into();
        if after.other_mode().is_some() {
            modes.push((Mode::Other, mode_name(Mode::Other, after)));
        }
        cards.push(Self::choose(
            ("mode", t!("Compatibility mode")),
            after.mode,
            modes,
            |layers, mode| layers.mode = mode,
            p,
            cx,
        ));
        cards.push(Self::choose(
            ("colors", t!("Reduced color mode")),
            after.colors,
            Colors::ALL.map(|colors| (colors, colors_name(colors))).into(),
            |layers, colors| layers.colors = colors,
            p,
            cx,
        ));
        cards.extend(Flag::ALL.map(|flag| {
            let (key, name) = flag_name(flag);
            let switch = Switch::new(id_of("fg-properties-compatibility", key))
                .accessibility_label(name.clone())
                .checked(after.has(flag))
                .on_click(cx.listener(move |this, on: &bool, _, cx| this.change(cx, |layers| layers.set(flag, *on))));
            setting(name, switch, p)
        }));
        cards.push(Self::choose(
            ("dpi-from", t!("Use DPI settings of the main monitor")),
            after.dpi_from,
            DpiFrom::ALL.map(|from| (from, dpi_from_name(from))).into(),
            |layers, from| layers.dpi_from = from,
            p,
            cx,
        ));
        cards.push(Self::choose(
            ("dpi-by", t!("Override high DPI scaling behavior")),
            after.dpi_by,
            DpiBy::ALL.map(|by| (by, dpi_by_name(by))).into(),
            |layers, by| layers.dpi_by = by,
            p,
            cx,
        ));
        cards
    }
}

impl PageView for CompatibilityPage {
    fn is_changed(&self, _: &App) -> bool {
        matches!(&self.state, State::Read { before, after } if before.layers != *after)
    }

    fn save(&mut self, cx: &mut Context<Self>) -> Task<Saved> {
        let State::Read { after, .. } = &self.state else {
            return Task::ready(Ok(()));
        };
        let written = after.clone();
        let writing = self.host.set_layers(&self.program, &written, cx);
        cx.spawn(async move |this, cx| {
            if let Err(error) = writing.await {
                return Err(vec![Failure {
                    what: t!("Compatibility"),
                    reason: reason(&error),
                }]);
            }
            this.update(cx, |this, cx| {
                if let State::Read { before, .. } = &mut this.state {
                    before.layers = written;
                    cx.notify();
                }
            })
            .ok();
            Ok(())
        })
    }

    fn moved(&mut self, to: &[PathBuf], cx: &mut Context<Self>) {
        if let [path] = to
            && self.itself
        {
            // Windows knows a program by its path: under another name nothing is set for it yet.
            if !self.is_changed(cx) {
                self.state = State::Closed;
            }
            self.program.clone_from(path);
            cx.notify();
        }
    }
}

impl Render for CompatibilityPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The page is only drawn while it is open.
        if matches!(self.state, State::Closed) {
            self.read(cx);
        }
        let p = palette(cx);
        let cards = match &self.state {
            State::Closed | State::Reading => Vec::new(),
            State::Failed(reason) => {
                let said = div()
                    .id("fg-properties-compatibility-failed")
                    .role(Role::Alert)
                    .aria_label(reason.clone())
                    .test_support()
                    .text_start()
                    .child(reason.clone());
                vec![card(&p).p(px(12.)).child(said).into_any_element()]
            }
            State::Read { before, after } => self.settings(before, after, &p, cx),
        };
        parts::page("fg-properties-compatibility", t!("Compatibility"), cards)
    }
}
