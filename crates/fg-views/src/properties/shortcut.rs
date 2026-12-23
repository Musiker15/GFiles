//! The page "Shortcut" (`Views/Properties/ShortcutPage.xaml`): where a shortcut or a web link leads, and with what.

use super::general::Entered;
use super::parts::{self, boxed_line, card, line, text_line};
use super::{Failure, PageView, Saved, SharedHost, reason};
use crate::check_box::check_box;
use fg_properties::{Link, Show, read_link, read_web_link, target_path, web_address, write_link, write_web_link};
use fg_theme::{FilesPalette, palette};
use glint_kit::kit::prelude::*;
use glint_kit::t;
use gpui_kit::component::radio::{Radio, RadioGroup};
use std::io;
use std::path::{Path, PathBuf};

/// What is in the file.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Contents {
    Link(Link),
    /// The address.
    Web(String),
}

impl Contents {
    /// # Errors
    ///
    /// When the file can't be read as what its name says it is.
    fn read(path: &Path, web: bool) -> io::Result<Self> {
        if web {
            read_web_link(path).map(Self::Web)
        } else {
            read_link(path).map(Self::Link)
        }
    }

    /// Writes to `path` what is another than in `before`.
    ///
    /// # Errors
    ///
    /// When the file can't be read or written.
    fn write(&self, path: &Path, before: &Self) -> io::Result<()> {
        match (before, self) {
            (Self::Link(before), Self::Link(after)) => write_link(path, before, after),
            (_, Self::Web(address)) => write_web_link(path, address),
            (Self::Web(_), Self::Link(_)) => Ok(()),
        }
    }

    /// What it leads to.
    fn kind(&self) -> SharedString {
        match self {
            Self::Web(_) => t!("Web link"),
            Self::Link(link) if link.to_folder => t!("Folder"),
            Self::Link(link) if link.leads_to_program() => t!("Application"),
            Self::Link(_) => t!("File"),
        }
    }
}

/// How a window that starts is called.
fn name_of(show: Show) -> SharedString {
    match show {
        Show::Normal => t!("Normal window"),
        Show::Minimized => t!("Minimized"),
        Show::Maximized => t!("Maximized"),
    }
}

/// What was read, and what stands in the controls.
struct Form {
    before: Contents,
    /// What the boxes held for it, in the order of [`boxes`](Self::boxes). They leave line breaks out.
    given: [SharedString; 3],
    /// The target, or the address.
    target: Entity<InputState>,
    arguments: Entity<InputState>,
    folder: Entity<InputState>,
    show: Show,
    as_admin: bool,
    _heard: Vec<Subscription>,
}

impl Form {
    fn new(before: Contents, window: &mut Window, cx: &mut Context<ShortcutPage>) -> Self {
        let link = match &before {
            Contents::Link(link) => link.clone(),
            Contents::Web(address) => Link {
                target: address.clone(),
                ..Link::default()
            },
        };
        let mut field = |text: String| {
            let input = cx.new(|cx| InputState::new(window, cx).default_value(text));
            let heard = cx.subscribe(&input, |_, _, event: &InputEvent, cx| match event {
                InputEvent::PressEnter { .. } => cx.emit(Entered),
                InputEvent::Change => cx.notify(),
                _ => {}
            });
            (input, heard)
        };
        let (target, target_heard) = field(link.target);
        let (arguments, arguments_heard) = field(link.arguments);
        let (folder, folder_heard) = field(link.folder);
        Self {
            before,
            given: [&target, &arguments, &folder].map(|input| input.read(cx).value()),
            target,
            arguments,
            folder,
            show: link.show,
            as_admin: link.as_admin,
            _heard: vec![target_heard, arguments_heard, folder_heard],
        }
    }

    /// What stands in the boxes: the target or the address, the arguments and the folder.
    fn boxes(&self, cx: &App) -> [SharedString; 3] {
        [&self.target, &self.arguments, &self.folder].map(|input| input.read(cx).value())
    }

    /// What the controls say is to be in the file.
    fn after(&self, cx: &App) -> Contents {
        let [target, arguments, folder] = self.boxes(cx);
        let [had_target, had_arguments, had_folder] = &self.given;
        match &self.before {
            Contents::Web(_) => Contents::Web(target.trim().to_owned()),
            Contents::Link(before) => {
                // What wasn't touched stays to the letter, spaces at its ends too.
                let kept = |was: &String, had: &SharedString, now: &SharedString| {
                    let now = now.trim();
                    if now == had.trim() { was.clone() } else { now.to_owned() }
                };
                Contents::Link(Link {
                    target: kept(&before.target, had_target, &target),
                    arguments: kept(&before.arguments, had_arguments, &arguments),
                    folder: kept(&before.folder, had_folder, &folder),
                    show: self.show,
                    as_admin: self.as_admin,
                    ..before.clone()
                })
            }
        }
    }
}

enum State {
    /// Nobody has opened the page yet.
    Closed,
    Reading,
    Failed(SharedString),
    Read(Box<Form>),
}

pub(super) struct ShortcutPage {
    path: PathBuf,
    /// Whether it is a web link, `.url`.
    web: bool,
    state: State,
    host: SharedHost,
}

impl ShortcutPage {
    pub(super) fn new(path: PathBuf, web: bool, host: SharedHost) -> Self {
        Self {
            path,
            web,
            state: State::Closed,
            host,
        }
    }

    /// The box the target or the address is typed in, and that of the arguments.
    #[cfg(test)]
    pub(super) fn inputs(&self) -> Option<(Entity<InputState>, Entity<InputState>)> {
        match &self.state {
            State::Read(form) => Some((form.target.clone(), form.arguments.clone())),
            _ => None,
        }
    }

    fn read(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state = State::Reading;
        let (path, web) = (self.path.clone(), self.web);
        let read = cx.background_spawn(async move { Contents::read(&path, web) });
        cx.spawn_in(window, async move |this, cx| {
            let read = read.await;
            this.update_in(cx, |this, window, cx| {
                this.state = match read {
                    Ok(contents) => State::Read(Box::new(Form::new(contents, window, cx))),
                    Err(error) => State::Failed(reason(&error)),
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn change(&mut self, cx: &mut Context<Self>, how: impl FnOnce(&mut Form)) {
        if let State::Read(form) = &mut self.state {
            how(form);
            cx.notify();
        }
    }

    /// The card with the kind and the target.
    fn overview(form: &Form, p: &FilesPalette) -> AnyElement {
        let kind = text_line("shortcut-kind", t!("Shortcut type"), form.before.kind(), p);
        let target = match &form.before {
            Contents::Link(link) if link.target_fixed => {
                text_line("target", t!("Target"), isolate(link.target.clone()), p)
            }
            Contents::Link(_) => typed_line("target", t!("Target"), &form.target, p),
            Contents::Web(_) => typed_line("target", t!("Address"), &form.target, p),
        };
        card(p)
            .p(px(16.))
            .gap(px(8.))
            .child(kind)
            .child(target)
            .into_any_element()
    }

    /// The card with how it is started.
    fn start(&self, form: &Form, link: &Link, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let windows = RadioGroup::vertical("fg-properties-show")
            .children(
                Show::ALL
                    .into_iter()
                    .enumerate()
                    .map(|(at, show)| Radio::new(at).label(name_of(show))),
            )
            .selected_index(Show::ALL.iter().position(|show| *show == form.show))
            .on_change(cx.listener(|this, at: &usize, _, cx| {
                if let Some(show) = Show::ALL.get(*at) {
                    this.change(cx, |form| form.show = *show);
                }
            }));
        let whole = target_path(&link.target);
        let host = self.host.clone();
        card(p)
            .p(px(16.))
            .gap(px(8.))
            .child(typed_line("arguments", t!("Arguments"), &form.arguments, p))
            .child(typed_line("start-in", t!("Start in"), &form.folder, p))
            .child(line("show", t!("Start window"), windows, p))
            .when(link.leads_to_program(), |card| {
                card.child(
                    check_box("fg-properties-as-admin")
                        .label(t!("Run as administrator"))
                        .checked(form.as_admin)
                        .on_click(cx.listener(|this, on: &bool, _, cx| {
                            this.change(cx, |form| form.as_admin = *on);
                        })),
                )
            })
            .when(whole.is_absolute(), |card| {
                card.child(
                    row_start().child(
                        Button::new("fg-properties-open-location")
                            .label(t!("Open file location"))
                            .on_click(move |_, _, cx| host.reveal(&whole, cx)),
                    ),
                )
            })
            .into_any_element()
    }
}

/// A line whose value can be typed.
fn typed_line(key: &'static str, name: SharedString, input: &Entity<InputState>, p: &FilesPalette) -> AnyElement {
    boxed_line(key, name.clone(), Input::new(input).aria_label(name), parts::BOX, p)
}

impl EventEmitter<Entered> for ShortcutPage {}

impl PageView for ShortcutPage {
    fn is_changed(&self, cx: &App) -> bool {
        match &self.state {
            State::Read(form) => form.after(cx) != form.before,
            _ => false,
        }
    }

    fn save(&mut self, cx: &mut Context<Self>) -> Task<Saved> {
        let State::Read(form) = &self.state else {
            return Task::ready(Ok(()));
        };
        let refused = |what, reason| Task::ready(Err(vec![Failure { what, reason }]));
        let before = form.before.clone();
        let mut after = form.after(cx);
        match (&before, &mut after) {
            (Contents::Web(was), Contents::Web(address)) => match web_address(address, was) {
                Some(good) => *address = good.to_owned(),
                None => {
                    return refused(
                        t!("Address"),
                        t!("Only a web address can stand here, such as https://example.com"),
                    );
                }
            },
            (_, Contents::Link(link)) if link.target.is_empty() && !link.target_fixed => {
                return refused(t!("Target"), t!("A shortcut needs a target"));
            }
            _ => {}
        }
        let path = self.path.clone();
        let written = after.clone();
        let given = form.boxes(cx);
        let writing = cx.background_spawn(async move { written.write(&path, &before) });
        cx.spawn(async move |this, cx| {
            if let Err(error) = writing.await {
                return Err(vec![Failure {
                    what: t!("Shortcut"),
                    reason: reason(&error),
                }]);
            }
            this.update(cx, |this, cx| {
                this.change(cx, |form| {
                    form.before = after;
                    form.given = given;
                });
            })
            .ok();
            Ok(())
        })
    }

    fn moved(&mut self, to: &[PathBuf], _: &mut Context<Self>) {
        if let [path] = to {
            self.path.clone_from(path);
        }
    }
}

impl Render for ShortcutPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The page is only drawn while it is open.
        if matches!(self.state, State::Closed) {
            self.read(window, cx);
        }
        let p = palette(cx);
        let cards = match &self.state {
            State::Closed | State::Reading => Vec::new(),
            State::Failed(reason) => {
                let said = div()
                    .id("fg-properties-shortcut-failed")
                    .role(Role::Alert)
                    .aria_label(reason.clone())
                    .test_support()
                    .text_start()
                    .child(reason.clone());
                vec![card(&p).p(px(12.)).child(said).into_any_element()]
            }
            State::Read(form) => {
                let mut cards = vec![Self::overview(form, &p)];
                if let Contents::Link(link) = &form.before {
                    cards.push(self.start(form, link, &p, cx));
                }
                cards
            }
        };
        parts::page("fg-properties-shortcut", t!("Shortcut"), cards)
    }
}
