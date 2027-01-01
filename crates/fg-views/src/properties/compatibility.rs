//! The page "Compatibility" (`Views/Properties/CompatibilityPage.xaml`): how Windows runs an older program.

use super::parts::{self, card};
use super::{Failure, PageView, Saved, SharedHost, reason};
use crate::sidebar::id_of;
use fg_properties::{Colors, Compatibility, DpiBy, DpiFrom, Flag, Layers, Mode, is_outdated, parse};
use fg_theme::{FilesPalette, palette};
use glint_kit::kit::prelude::*;
use glint_kit::t;
use gpui_kit::AnyWindowHandle;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use std::io;
use std::path::{Path, PathBuf};

enum State {
    /// Nobody has opened the page yet.
    Closed,
    Reading,
    Failed(SharedString),
    Read {
        before: Compatibility,
        after: Layers,
        /// Those for all users. None where they can't be read, and so can't be changed.
        everyone: Option<Layers>,
    },
}

/// Whose settings are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Whose {
    Mine,
    Everyones,
}

impl Whose {
    fn name(self) -> SharedString {
        match self {
            Self::Mine => t!("Only me"),
            Self::Everyones => t!("All users of this PC"),
        }
    }
}

pub(super) struct CompatibilityPage {
    program: PathBuf,
    /// The window is about the program itself, and not about a shortcut to it.
    itself: bool,
    state: State,
    whose: Whose,
    host: SharedHost,
    /// The window this is in, over which Windows asks for an administrator.
    over: AnyWindowHandle,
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
    pub(super) fn new(program: PathBuf, itself: bool, host: SharedHost, over: AnyWindowHandle) -> Self {
        Self {
            program,
            itself,
            state: State::Closed,
            whose: Whose::Mine,
            host,
            over,
        }
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        self.state = State::Reading;
        let read = self.host.compatibility(&self.program, cx);
        cx.spawn(async move |this, cx| {
            let read = read.await;
            this.update(cx, |this, cx| {
                if read.as_ref().is_ok_and(|read| read.for_everyone.is_none()) {
                    this.whose = Whose::Mine;
                }
                this.state = match read {
                    Ok(before) => State::Read {
                        after: before.layers.clone(),
                        everyone: before.for_everyone.clone(),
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

    /// Changes those that are shown.
    fn change(&mut self, how: impl FnOnce(&mut Layers)) {
        if let State::Read { after, everyone, .. } = &mut self.state {
            match self.whose {
                Whose::Mine => how(after),
                Whose::Everyones => {
                    if let Some(everyone) = everyone {
                        how(everyone);
                    }
                }
            }
        }
    }

    /// What is to be saved: what the user has, and what all have, each where it was changed.
    fn changed(&self) -> [Option<Layers>; 2] {
        let State::Read {
            before,
            after,
            everyone,
        } = &self.state
        else {
            return [None, None];
        };
        [
            (before.layers != *after).then(|| after.clone()),
            everyone.clone().filter(|_| before.for_everyone != *everyone),
        ]
    }

    /// `layers` were saved.
    fn kept(&mut self, whose: Whose, layers: &Layers, cx: &mut Context<Self>) {
        // As they would be read now: what was replaced is gone.
        let read = parse(&layers.to_string());
        if let State::Read {
            before,
            after,
            everyone,
        } = &mut self.state
        {
            match whose {
                Whose::Mine => {
                    if after == layers {
                        after.clone_from(&read);
                    }
                    before.layers = read;
                }
                Whose::Everyones => {
                    if everyone.as_ref() == Some(layers) {
                        *everyone = Some(read.clone());
                    }
                    before.for_everyone = Some(read);
                }
            }
            cx.notify();
        }
    }

    /// The card of what is one of `choices`, `now` being the one that is chosen.
    fn choose<T: Copy + PartialEq + 'static>(
        (key, name): (&'static str, SharedString),
        now: T,
        choices: Vec<Choice<T>>,
        set: fn(&mut Self, T),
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
                                this.update(cx, |this, cx| {
                                    set(this, choice);
                                    cx.notify();
                                })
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

    /// What there is to say of the settings that are shown, where `everyone` are those for all users.
    fn note(&self, everyone: &Layers, p: &FilesPalette) -> Option<AnyElement> {
        let said = match self.whose {
            Whose::Mine if *everyone == Layers::default() => return None,
            Whose::Mine => t!("There are settings for all users as well, which also apply."),
            Whose::Everyones => {
                t!("These apply to everyone who uses this PC. An administrator has to agree when they are saved.")
            }
        };
        let said = div()
            .id("fg-properties-compatibility-everyone")
            .role(Role::Note)
            .aria_label(said.clone())
            .test_support()
            .text_start()
            .child(said);
        Some(card(p).p(px(16.)).child(said).into_any_element())
    }

    fn settings(
        &self,
        before: &Compatibility,
        [mine, everyone]: [Option<&Layers>; 2],
        p: &FilesPalette,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let mut cards = Vec::new();
        if let Some(everyone) = everyone {
            cards.push(Self::choose(
                ("whose", t!("Settings for")),
                self.whose,
                [Whose::Mine, Whose::Everyones]
                    .map(|whose| (whose, whose.name()))
                    .into(),
                |this, whose| this.whose = whose,
                p,
                cx,
            ));
            cards.extend(self.note(everyone, p));
        }
        if before.troubleshooter {
            cards.push(self.troubleshoot(p));
        }
        let shown = match self.whose {
            Whose::Mine => mine,
            Whose::Everyones => everyone,
        };
        let Some(after) = shown else { return cards };
        let mut modes: Vec<_> = Mode::ALL.map(|mode| (mode, mode_name(mode, after))).into();
        if after.other_mode().is_some() {
            modes.push((Mode::Other, mode_name(Mode::Other, after)));
        }
        cards.push(Self::choose(
            ("mode", t!("Compatibility mode")),
            after.mode,
            modes,
            |this, mode| this.change(|layers| layers.mode = mode),
            p,
            cx,
        ));
        cards.push(Self::choose(
            ("colors", t!("Reduced color mode")),
            after.colors,
            Colors::ALL.map(|colors| (colors, colors_name(colors))).into(),
            |this, colors| this.change(|layers| layers.colors = colors),
            p,
            cx,
        ));
        cards.extend(Flag::ALL.map(|flag| {
            let (key, name) = flag_name(flag);
            let switch = Switch::new(id_of("fg-properties-compatibility", key))
                .accessibility_label(name.clone())
                .checked(after.has(flag))
                .on_click(cx.listener(move |this, on: &bool, _, cx| {
                    this.change(|layers| layers.set(flag, *on));
                    cx.notify();
                }));
            setting(name, switch, p)
        }));
        cards.push(Self::choose(
            ("dpi-from", t!("Use DPI settings of the main monitor")),
            after.dpi_from,
            DpiFrom::ALL.map(|from| (from, dpi_from_name(from))).into(),
            |this, from| this.change(|layers| layers.dpi_from = from),
            p,
            cx,
        ));
        cards.push(Self::choose(
            ("dpi-by", t!("Override high DPI scaling behavior")),
            after.dpi_by,
            DpiBy::ALL.map(|by| (by, dpi_by_name(by))).into(),
            |this, by| this.change(|layers| layers.dpi_by = by),
            p,
            cx,
        ));
        cards
    }
}

impl PageView for CompatibilityPage {
    fn is_changed(&self, _: &App) -> bool {
        self.changed().iter().any(Option::is_some)
    }

    fn save(&mut self, cx: &mut Context<Self>) -> Task<Saved> {
        let [mine, everyones] = self.changed();
        let before = match &self.state {
            State::Read { before, .. } => before.for_everyone.clone().unwrap_or_default(),
            _ => Layers::default(),
        };
        let (host, program, over) = (self.host.clone(), self.program.clone(), self.over);
        cx.spawn(async move |this, cx| {
            let mut failures = Vec::new();
            let mut failed = |what, reason| failures.push(Failure { what, reason });
            if let Some(mine) = mine {
                match cx.update(|cx| host.set_layers(&program, &mine, cx)).await {
                    Ok(()) => this
                        .update(cx, |this, cx| this.kept(Whose::Mine, &mine, cx))
                        .unwrap_or(()),
                    Err(error) => failed(t!("Compatibility"), reason(&error)),
                }
            }
            // Last, as Windows asks for an administrator, which may take a while.
            if let Some(everyones) = everyones {
                let setting = over.update(cx, |_, window, cx| {
                    host.set_layers_for_everyone(&program, &before, &everyones, window, cx)
                });
                let set = match setting {
                    Ok(setting) => setting.await,
                    Err(gone) => Err(io::Error::other(gone.to_string())),
                };
                match set {
                    Ok(()) => this
                        .update(cx, |this, cx| this.kept(Whose::Everyones, &everyones, cx))
                        .unwrap_or(()),
                    Err(error) if is_outdated(&error) => {
                        this.update(cx, |this, cx| {
                            this.state = State::Closed;
                            cx.notify();
                        })
                        .unwrap_or(());
                        failed(
                            t!("Compatibility for all users"),
                            t!("The settings have changed in the meantime. Check them and change them again."),
                        );
                    }
                    Err(error) => failed(t!("Compatibility for all users"), reason(&error)),
                }
            }
            if failures.is_empty() { Ok(()) } else { Err(failures) }
        })
    }

    /// Nothing of this is written to the program, so what protects that can be saved all the same.
    fn is_unwritten(&self, _: &App) -> bool {
        false
    }

    fn written(&mut self, cx: &mut Context<Self>) {
        // What wasn't saved stays to be saved.
        if !self.is_changed(cx) {
            self.state = State::Closed;
            cx.notify();
        }
    }

    fn moved(&mut self, to: &[PathBuf], cx: &mut Context<Self>) {
        if let [path] = to
            && self.itself
        {
            // Windows knows a program by its path: under another name nothing is set for it yet.
            let [_, everyones] = self.changed();
            // To the registry it is the same name then.
            let named = |path: &Path| path.to_str().map(str::to_lowercase);
            let same = named(path) == named(&self.program);
            if !self.is_changed(cx) {
                self.state = State::Closed;
            } else if let State::Read { before, everyone, .. } = &mut self.state
                && everyone.is_some()
                && !same
            {
                // The user's own come along. For all users there is nothing yet but what was changed here.
                before.for_everyone = Some(Layers::default());
                *everyone = Some(everyones.map(|layers| layers.known_only()).unwrap_or_default());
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
            State::Read {
                before,
                after,
                everyone,
            } => self.settings(before, [Some(after), everyone.as_ref()], &p, cx),
        };
        parts::page("fg-properties-compatibility", t!("Compatibility"), cards)
    }
}
