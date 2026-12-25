//! The dialog with all extensions: turns them on and off, updates and deletes them, and installs new ones, after it said
//! what they may do.

use super::{Extensions, language, reload, take, words};
use crate::parts::{group, note, warning_line};
use fg_extensions::{Address, Agreed, Error, Installed, Manifest, Reads, Ready, Store};
use fg_views::check_box::check_box;
use glint_core::host::async_runtime::spawn_blocking;
use glint_explorer::core_bridge;
use glint_explorer::platform::pickers::{self, Filter};
use glint_kit::kit::prelude::*;
use glint_kit::{t, theme};
use glint_views::dialogs::{self, Question};
use gpui_kit::ClipboardItem;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// It.
pub(crate) struct Dialog {
    /// The address of a new one.
    pub(crate) address: Entity<InputState>,
    /// One that was read, and waits for a yes.
    pub(crate) asking: Option<Asking>,
    /// The disk is being changed.
    working: bool,
    /// One is being read now. Set, it stops.
    reading: Option<Arc<AtomicBool>>,
    /// What was said last, and whether it went wrong.
    said: Option<(SharedString, bool)>,
    _typed: Subscription,
}

/// One that waits for a yes.
pub(crate) struct Asking {
    ready: Ready,
    may: Vec<May>,
    /// The one whose place it takes: its name with its version, and where it is from.
    instead: Option<(String, Option<String>)>,
}

impl Drop for Dialog {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Shows it.
pub(crate) fn show(window: &mut Window, cx: &mut App) -> Entity<Dialog> {
    // Another window may have changed them.
    reload(cx);
    let view = cx.new(|cx| Dialog::new(window, cx));
    dialogs::show(window, cx, t!("Extensions"), px(520.), view.clone());
    view
}

/// Where a new one is read from.
pub(crate) enum Source {
    /// A folder or a zip.
    Path(PathBuf),
    /// GitHub.
    Address(Address),
}

impl Source {
    /// The extension there.
    ///
    /// # Errors
    ///
    /// When there is none, or it can't be read.
    fn read(self, store: &Store, stop: &AtomicBool) -> Result<Ready, Error> {
        match self {
            Self::Path(path) => store.open(&path),
            Self::Address(address) => store.fetch(address, stop),
        }
    }
}

/// One thing an extension may do, and whether it is allowed that already.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct May {
    pub(crate) says: SharedString,
    /// It wasn't allowed this before.
    pub(crate) new: bool,
}

/// How many endings are named before the rest is only counted.
const NAMED: usize = 12;

/// What one with this `manifest` may do, all of it, with what matters most first. `old` is what someone agreed to until
/// now, if it is installed.
pub(crate) fn may(manifest: &Manifest, old: Option<&Agreed>) -> Vec<May> {
    let rights = &manifest.rights;
    let mut all = Vec::new();
    let mut say = |says: SharedString, had: &dyn Fn(&Agreed) -> bool| {
        let new = old.is_some_and(|old| !had(old));
        all.push(May { says, new });
    };
    match rights.read {
        Reads::Nothing => {}
        Reads::Selection => say(t!("Read the files and folders you select when you run it"), &|old| {
            old.rights.read >= Reads::Selection
        }),
        Reads::Folder => say(
            t!("Read everything in the folder you run it in, with all folders below"),
            &|old| old.rights.read >= Reads::Folder,
        ),
    }
    if !rights.hosts.is_empty() {
        let hosts = rights.hosts.iter().map(String::as_str).collect::<Vec<_>>().join(", ");
        say(
            t!(
                "Talk to these servers on the internet, and send them what it sees or reads: {hosts}",
                hosts = hosts
            ),
            &|old| rights.hosts.is_subset(&old.rights.hosts),
        );
    }
    if rights.write {
        say(
            t!("Make new files and folders in the folder you run it in, and rename what you select"),
            &|old| old.rights.write,
        );
    }
    if rights.clipboard {
        say(t!("Put text on the clipboard"), &|old| old.rights.clipboard);
    }
    if !manifest.commands.is_empty() {
        say(
            t!("See the names, places and sizes of what you select, and the folder you run it in"),
            &|_| true,
        );
    }
    let shows = Agreed::of(manifest).shows;
    if !shows.is_empty() {
        let named = shows.iter().take(NAMED).map(|ending| [".", ending].concat());
        let named = named.collect::<Vec<_>>().join(", ");
        let more = shows.len().saturating_sub(NAMED);
        let kinds = if more == 0 {
            named.into()
        } else {
            t!("{kinds} and {count} more", kinds = named, count = more)
        };
        say(
            t!(
                "Read files of these kinds to show them in the preview: {kinds}",
                kinds = kinds
            ),
            &|old| shows.is_subset(&old.shows),
        );
    }
    all
}

impl Dialog {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let address = cx.new(|cx| InputState::new(window, cx).placeholder("https://github.com/…"));
        let typed = cx.subscribe_in(&address, window, |this, _, event: &InputEvent, _, cx| match event {
            InputEvent::Change => {
                this.said = None;
                cx.notify();
            }
            InputEvent::PressEnter { .. } => this.fetch(cx),
            _ => {}
        });
        Self {
            address,
            asking: None,
            working: false,
            reading: None,
            said: None,
            _typed: typed,
        }
    }

    fn stop(&mut self) {
        if let Some(stop) = self.reading.take() {
            stop.store(true, Ordering::SeqCst);
        }
    }

    fn says(&mut self, says: SharedString, wrong: bool, cx: &mut Context<Self>) {
        self.said = Some((says, wrong));
        cx.notify();
    }

    /// Has `work` change what is installed, off the window's thread, and shows how it went.
    fn change(&mut self, work: impl FnOnce(&Store) -> Result<(), Error> + Send + 'static, cx: &mut Context<Self>) {
        self.working = true;
        self.said = None;
        let store = cx.global::<Extensions>().store.clone();
        let changed = spawn_blocking(move || (work(&store), store.all()));
        cx.spawn(async move |this, cx| {
            let changed = changed.await;
            // Also when the dialog is closed by now.
            cx.update(|cx| {
                let said = match changed {
                    Ok((done, read)) => {
                        take(read, cx);
                        done.err().map(|error| words(&error))
                    }
                    Err(error) => Some(error.to_string().into()),
                };
                this.update(cx, |this, cx| {
                    this.working = false;
                    this.said = said.map(|says| (says, true));
                    cx.notify();
                })
                .ok();
            });
        })
        .detach();
        cx.notify();
    }

    fn fetch(&mut self, cx: &mut Context<Self>) {
        let typed = self.address.read(cx).value().to_string();
        match Address::parse(&typed) {
            Ok(address) => self.look_at(Source::Address(address), None, cx),
            Err(error) => self.says(words(&error), true, cx),
        }
    }

    /// Reads the one at `source`, and asks whether to install it. With `installed`, the version that is there, only if it
    /// is another.
    pub(crate) fn look_at(&mut self, source: Source, installed: Option<(String, String)>, cx: &mut Context<Self>) {
        self.stop();
        let stop = Arc::new(AtomicBool::new(false));
        self.reading = Some(stop.clone());
        self.said = None;
        let store = cx.global::<Extensions>().store.clone();
        let stops = stop.clone();
        let read = spawn_blocking(move || source.read(&store, &stops));
        cx.spawn(async move |this, cx| {
            let read = read.await;
            this.update(cx, |this, cx| {
                if stop.load(Ordering::SeqCst) {
                    return;
                }
                this.reading = None;
                match read {
                    Ok(Ok(ready)) => this.read(ready, installed, cx),
                    Ok(Err(error)) => this.says(words(&error), true, cx),
                    Err(error) => this.says(error.to_string().into(), true, cx),
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Asks whether to install `ready`.
    pub(crate) fn read(&mut self, ready: Ready, installed: Option<(String, String)>, cx: &mut Context<Self>) {
        if let Some((id, version)) = installed {
            if ready.manifest.id != id {
                return self.says(t!("There is another extension at its address now."), true, cx);
            }
            if ready.manifest.version == version {
                let name = ready.manifest.name.in_language(language());
                return self.says(t!("“{name}” is up to date.", name = name), false, cx);
            }
        }
        let own = cx.global::<Extensions>();
        let id = &ready.manifest.id;
        let old = own.store.agreed(id);
        let instead = old.is_some().then(|| {
            let there = own.all.iter().find(|one| one.manifest.id == *id);
            there.map_or_else(
                || (id.clone(), None),
                |one| {
                    let name = one.manifest.name.in_language(language());
                    let from = one.from.as_ref().map(ToString::to_string);
                    ([name, one.manifest.version.as_str()].join(" "), from)
                },
            )
        });
        self.asking = Some(Asking {
            may: may(&ready.manifest, old.as_ref()),
            instead,
            ready,
        });
        cx.notify();
    }

    /// Installs the one that was asked about.
    pub(crate) fn install(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(asking) = self.asking.take() else { return };
        self.address.update(cx, |address, cx| address.set_value("", window, cx));
        self.change(move |store| store.install(&asking.ready), cx);
    }

    /// Doesn't install it. Its copy is deleted off the window's thread.
    fn refuse(&mut self, cx: &mut Context<Self>) {
        if let Some(asking) = self.asking.take() {
            drop(spawn_blocking(move || drop(asking)));
        }
        cx.notify();
    }

    /// Lets the person choose a folder or a zip.
    fn browse(folder: bool, window: &mut Window, cx: &mut Context<Self>) {
        let options = pickers::Options::new()
            .title(t!("Choose the extension").to_string())
            .owner(core_bridge::hwnd_of(window));
        let picked = if folder {
            pickers::open_folder(options)
        } else {
            pickers::open_file(options.filter(Filter::new(t!("Zip files").to_string(), &["zip"])))
        };
        cx.spawn_in(window, async move |this, cx| {
            if let Some(path) = pickers::chosen(picked, cx).await {
                this.update(cx, |this, cx| this.look_at(Source::Path(path.into()), None, cx))
                    .ok();
            }
        })
        .detach();
    }

    fn ask_to_remove(id: String, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        dialogs::confirm(
            window,
            cx,
            t!("Remove the extension?"),
            t!("“{name}” is removed. Files it made stay.", name = name),
            t!("Remove"),
            Question::Danger,
            move |_, cx| {
                let id = id.clone();
                this.update(cx, |this, cx| this.change(move |store| store.remove(&id), cx))
                    .ok();
            },
        );
    }

    /// The row of `one`, number `at`.
    fn row(&self, at: usize, one: &Installed, cx: &Context<Self>) -> AnyElement {
        let manifest = &one.manifest;
        let busy = self.reading.is_some() || self.working;
        let name = manifest.name.in_language(language()).to_owned();
        let about = manifest.description.in_language(language()).to_owned();
        let more = [manifest.version.as_str(), manifest.author.as_str(), about.as_str()];
        let more = more
            .into_iter()
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        let button = |key: &'static str, sign: IconName, says: SharedString| {
            Button::new((key, at))
                .ghost()
                .small()
                .icon(sign)
                .accessibility_label(says.clone())
                .tooltip(says)
        };
        let (turned, removed, gone) = (manifest.id.clone(), manifest.id.clone(), name.clone());
        let update = one.from.clone().map(|address| {
            let now = (manifest.id.clone(), manifest.version.clone());
            button(
                "fg-extension-update",
                IconName::RefreshCw,
                t!("Look for an update of “{name}”", name = name),
            )
            .disabled(busy)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.look_at(Source::Address(address.clone()), Some(now.clone()), cx);
            }))
        });
        let remove = button(
            "fg-extension-remove",
            IconName::Trash,
            t!("Remove “{name}”", name = name),
        )
        .on_click(cx.listener(move |_, _, window, cx| Self::ask_to_remove(removed.clone(), &gone, window, cx)));
        row_start()
            .gap(px(6.))
            .py(px(4.))
            .child(
                check_box(("fg-extension-on", at))
                    .accessibility_label(t!("Use “{name}”", name = name))
                    .checked(one.on)
                    // The box agrees to nothing: only the question does.
                    .disabled(busy || one.wants_more)
                    .on_click(cx.listener(move |this, on: &bool, _, cx| {
                        let (id, on) = (turned.clone(), *on);
                        this.change(move |store| store.turn(&id, on), cx);
                    })),
            )
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().child(name))
                    .child(note(more, cx).truncate())
                    .children(one.wants_more.then(|| {
                        warning_line(
                            t!("Its files want more than you agreed to. Install it again to allow that."),
                            cx,
                        )
                    })),
            )
            .children(update)
            .child(remove)
            .into_any_element()
    }

    /// What the one that waits for a yes may do, with the two answers.
    fn question(asking: &Asking, cx: &Context<Self>) -> Div {
        let manifest = &asking.ready.manifest;
        let name = manifest.name.in_language(language()).to_owned();
        let title = t!("Install “{name}” {version}?", name = name, version = manifest.version);
        let of = |address: Option<String>| match address {
            Some(address) => t!("From {address}", address = address),
            None => t!("From your PC"),
        };
        let from = asking.ready.from.as_ref().map(ToString::to_string);
        let instead = asking.instead.as_ref().map(|(name, before)| {
            let says = t!("It takes the place of “{name}”.", name = name);
            if *before == from {
                return note(says, cx);
            }
            // Another one can call itself the same.
            let other = t!("That one is from somewhere else: {source}", source = of(before.clone()));
            warning_line([says.as_ref(), other.as_ref()].join(" ").into(), cx)
        });
        let rows = asking.may.iter().map(|one| {
            let says = if one.new {
                t!("New: {right}", right = one.says)
            } else {
                one.says.clone()
            };
            row_start()
                .items_start()
                .gap(px(6.))
                .child(div().flex_none().mt(px(2.)).child(icon(IconName::Check).size_3p5()))
                .child(div().flex_1().min_w_0().child(says))
        });
        let list = col()
            .id("fg-extension-may")
            .role(Role::Group)
            .aria_label(t!("It may"))
            .test_support()
            .max_h(px(260.))
            .overflow_y_scroll()
            .gap(px(4.))
            .children(rows);
        let cancel = Button::new("fg-extension-no")
            .ghost()
            .label(t!("Cancel"))
            .on_click(cx.listener(|this, _, _, cx| this.refuse(cx)));
        let install = Button::new("fg-extension-yes")
            .primary()
            .label(t!("Install"))
            .on_click(cx.listener(|this, _, window, cx| this.install(window, cx)));
        let about = manifest.description.in_language(language()).to_owned();
        col()
            .gap(px(12.))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
            .children((!about.is_empty()).then_some(about))
            .child(note(of(from), cx))
            .children(instead)
            .child(group(t!("It may"), list, cx))
            .child(note(
                t!("It can do nothing else. Nobody checked this extension for you: install it only if you trust where it is from."),
                cx,
            ))
            .child(dialogs::last_line([cancel, install]))
    }

    /// The ways to add one.
    fn adding(&self, cx: &Context<Self>) -> Div {
        let busy = self.reading.is_some() || self.working;
        let typed = !self.address.read(cx).value().trim().is_empty();
        let from_pc = |key: &'static str, label: SharedString, folder: bool| {
            Button::new(key)
                .small()
                .outline()
                .label(label)
                .disabled(busy)
                .on_click(cx.listener(move |_, _, window, cx| Self::browse(folder, window, cx)))
        };
        let stop = Button::new("fg-extension-stop")
            .small()
            .label(t!("Stop"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.stop();
                cx.notify();
            }));
        let fetch = Button::new("fg-extension-fetch")
            .primary()
            .label(t!("Continue"))
            .disabled(!typed)
            .on_click(cx.listener(|this, _, _, cx| this.fetch(cx)));
        let address = Input::new(&self.address).aria_label(t!("Address of a repository on GitHub"));
        col()
            .gap(px(8.))
            .child(group(
                t!("Address of a repository on GitHub"),
                row_start()
                    .gap(px(6.))
                    .child(div().flex_1().min_w_0().child(address))
                    .child(if busy { stop } else { fetch }),
                cx,
            ))
            .child(
                row_start()
                    .gap(px(6.))
                    .child(from_pc("fg-extension-folder", t!("From a folder…"), true))
                    .child(from_pc("fg-extension-zip", t!("From a zip file…"), false)),
            )
    }
}

impl Render for Dialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let said = self.said.clone().map(|(says, wrong)| {
            let line = if wrong {
                warning_line(says.clone(), cx)
            } else {
                note(says.clone(), cx)
            };
            div()
                .id("fg-extensions-said")
                .role(if wrong { Role::Alert } else { Role::Status })
                .aria_label(says)
                .test_support()
                .child(line)
        });
        let whole = col()
            .id("fg-extensions")
            .role(Role::Group)
            .aria_label(t!("Extensions"))
            .test_support()
            .gap(px(12.))
            .text_size(theme::size::SM)
            .text_start();
        if let Some(asking) = &self.asking {
            return whole.child(Self::question(asking, cx));
        }
        let own = cx.global::<Extensions>();
        let (all, wrong, log) = (own.all.clone(), own.wrong.clone(), own.log());
        let rows: Vec<AnyElement> = all.iter().enumerate().map(|(at, one)| self.row(at, one, cx)).collect();
        let none = rows.is_empty().then(|| note(t!("None installed"), cx));
        let wrong = wrong.into_iter().enumerate().map(|(at, (id, why))| {
            let remove = (!id.is_empty()).then(|| {
                let (gone, name) = (id.clone(), id.clone());
                Button::new(("fg-extension-broken", at))
                    .ghost()
                    .small()
                    .icon(IconName::Trash)
                    .accessibility_label(t!("Remove “{name}”", name = id))
                    .on_click(cx.listener(move |_, _, window, cx| Self::ask_to_remove(gone.clone(), &name, window, cx)))
            });
            let says = [id.as_str(), why.as_ref()].into_iter().filter(|text| !text.is_empty());
            let says = says.collect::<Vec<_>>().join(": ");
            row_start()
                .gap(px(6.))
                .child(div().flex_1().min_w_0().child(warning_line(says.into(), cx)))
                .children(remove)
        });
        let wrong: Vec<Div> = wrong.collect();
        let copies = (!log.is_empty()).then(|| {
            Button::new("fg-extension-log")
                .small()
                .ghost()
                .label(t!("Copy what the last one wrote down"))
                .on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(log.clone())))
        });
        let border = theme::tokens(cx).border;
        whole
            .child(note(
                t!("Extensions add commands to the menus and show more kinds of files in the preview. Each runs shut off from the rest of your PC and may only do what it said before you installed it."),
                cx,
            ))
            .child(
                col()
                    .id("fg-extensions-list")
                    .max_h(px(260.))
                    .overflow_y_scroll()
                    .children(rows)
                    .children(none)
                    .children(wrong),
            )
            .children(said)
            .children(copies)
            .child(div().h(px(1.)).bg(border))
            .child(self.adding(cx))
    }
}
