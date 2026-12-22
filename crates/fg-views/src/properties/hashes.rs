//! The page "Hashes" (`Views/Properties/HashesPage.xaml`): the checksums of a file, and whether one is the sum that was
//! pasted or that of another file.
//!
//! Nothing is read before the page is opened, and all sums that are missing come from one reading.

use super::parts::{self, card};
use super::readers::Readers;
use super::{PageView, Saved, reason};
use crate::sidebar::id_of;
use fg_properties::{About, Algorithm, HashError, expected, hash, matching};
use fg_theme::{FilesPalette, palette};
use glint_explorer::core_bridge;
use glint_explorer::platform::pickers::{self, Options};
use glint_explorer::state;
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_kit::theme::{self, size};
use glint_views::clipboard::CopyButton;
use gpui_kit::component::menu::DropdownMenu as _;
use gpui_kit::component::menu::PopupMenuItem;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// The columns of the list: the name, and the button that copies.
const NAMES: Rems = rems(6.);
const COPY: Pixels = px(32.);
const ROW: Pixels = px(40.);

/// Whether a sum is listed until someone chooses otherwise (`HashInfoItem.cs`: SHA384 and SHA512 aren't).
fn starts_shown(algorithm: Algorithm) -> bool {
    !matches!(algorithm, Algorithm::Sha384 | Algorithm::Sha512)
}

/// The settings' word for a sum that isn't as it starts: hidden, or, for the two that start so, shown. It stands
/// beside the folded parts of the home page.
fn word(algorithm: Algorithm) -> String {
    format!("files:hash:{}", algorithm.name())
}

fn is_shown(algorithm: Algorithm, cx: &App) -> bool {
    let turned = state::settings(cx).sidebar_folded.contains(&word(algorithm));
    turned != starts_shown(algorithm)
}

fn turn(algorithm: Algorithm, cx: &mut App) {
    let word = word(algorithm);
    state::update(cx, |settings| {
        let before = settings.sidebar_folded.len();
        settings.sidebar_folded.retain(|folded| *folded != word);
        if settings.sidebar_folded.len() == before {
            settings.sidebar_folded.push(word);
        }
    });
}

/// Why there are no sums. None for a reading that was stopped, which nobody waits for.
fn why(error: &HashError) -> Option<SharedString> {
    match error {
        HashError::InUse => Some(t!("Another app has the file open and lets nobody read it")),
        HashError::Changed => Some(t!("The file was changed while it was read")),
        HashError::Online => Some(t!("Hashes aren't available for online files")),
        HashError::Io(error) => Some(reason(error)),
        HashError::Stopped => None,
    }
}

/// How far a reading is, in hundredths of `size`.
fn percent(read: u64, size: u64) -> u8 {
    let hundredths = u128::from(read) * 100 / u128::from(size.max(1));
    u8::try_from(hundredths.min(100)).unwrap_or(100)
}

pub(super) struct HashesPage {
    path: PathBuf,
    size: u64,
    /// What is known already.
    sums: Vec<(Algorithm, String)>,
    /// What is being made now, and how much of the file is read.
    making: Option<(Vec<Algorithm>, u64)>,
    /// Its contents are only online: reading them would download it.
    online: bool,
    /// Why there are none.
    failed: Option<SharedString>,
    /// The sum to compare with.
    typed: Entity<InputState>,
    /// Whether the other file is read.
    comparing: bool,
    /// Why that has no sum.
    not_compared: Option<SharedString>,
    /// Set when nobody wants the other file's sum any more.
    stop: Arc<AtomicBool>,
    readers: Entity<Readers>,
    /// How often the file was written to since it was first read.
    writes: usize,
    _subscriptions: [Subscription; 2],
}

impl Drop for HashesPage {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl HashesPage {
    pub(super) fn new(about: &About, readers: Entity<Readers>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let typed = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Enter a hash to compare")));
        let heard = cx.subscribe(&typed, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.not_compared = None;
                cx.notify();
            }
        });
        Self {
            path: about.path.clone(),
            size: about.size,
            sums: Vec::new(),
            making: None,
            online: about.online_only,
            failed: about.online_only.then(|| why(&HashError::Online)).flatten(),
            typed,
            comparing: false,
            not_compared: None,
            stop: Arc::new(AtomicBool::new(false)),
            // The file can be read again: what is missing is made.
            _subscriptions: [heard, cx.observe(&readers, |_, _, cx| cx.notify())],
            readers,
            writes: 0,
        }
    }

    /// The box the sum is typed in.
    #[cfg(test)]
    pub(super) fn typed_input(&self) -> Entity<InputState> {
        self.typed.clone()
    }

    /// Whether the file is read, or was.
    #[cfg(test)]
    pub(super) fn has_begun(&self) -> bool {
        self.making.is_some() || !self.sums.is_empty()
    }

    fn sum(&self, algorithm: Algorithm) -> Option<&str> {
        let known = self.sums.iter().find(|(of, _)| *of == algorithm);
        known.map(|(_, sum)| sum.as_str())
    }

    /// Makes what is shown or compared with and isn't known yet, unless something is being made.
    fn make_missing(&mut self, cx: &mut Context<Self>) {
        if self.making.is_some() || self.failed.is_some() {
            return;
        }
        let compared = expected(&self.typed.read(cx).value()).map(|(algorithm, _)| algorithm);
        let missing: Vec<Algorithm> = Algorithm::ALL
            .into_iter()
            .filter(|algorithm| is_shown(*algorithm, cx) || compared == Some(*algorithm))
            .filter(|algorithm| self.sum(*algorithm).is_none())
            .collect();
        if missing.is_empty() {
            return;
        }
        let Some(reading) = self.readers.update(cx, |readers, _| readers.begin()) else {
            return;
        };
        self.making = Some((missing.clone(), 0));
        let (path, writes) = (self.path.clone(), self.writes);
        let (says, heard) = async_channel::unbounded();
        let made = cx.background_spawn(async move {
            hash(&path, &missing, &reading.stop, &|read| {
                // Nobody listens any more only once the window is gone.
                says.try_send(read).ok();
            })
        });
        cx.spawn(async move |this, cx| {
            while let Ok(so_far) = heard.recv().await {
                let told = this.update(cx, |this, cx| {
                    if let Some((_, read)) = &mut this.making {
                        *read = so_far;
                    }
                    cx.notify();
                });
                if told.is_err() {
                    return;
                }
            }
            let made = made.await;
            this.update(cx, |this, cx| {
                this.making = None;
                match made {
                    // It is made again once the file is free.
                    Err(HashError::Stopped) => {}
                    _ if this.writes != writes => {}
                    Ok(sums) => this.sums.extend(sums),
                    Err(error) => {
                        // Sums of what the file was before would be no sums of what it is.
                        this.sums.clear();
                        this.online = matches!(error, HashError::Online);
                        this.failed = why(&error);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Asks for a file and puts its sum in the box.
    fn compare(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let options = Options::new()
            .title(t!("Compare file"))
            .owner(core_bridge::hwnd_of(window));
        let chosen = pickers::open_file(options);
        let stop = self.stop.clone();
        cx.spawn_in(window, async move |this, cx| {
            let summed = match chosen.await {
                Ok(None) => return,
                Ok(Some(path)) => {
                    let began = this.update(cx, |this, cx| {
                        this.comparing = true;
                        this.not_compared = None;
                        cx.notify();
                    });
                    if began.is_err() {
                        return;
                    }
                    let read = move || hash(path.as_ref(), &[Algorithm::Sha256], &stop, &|_| {});
                    let summed = cx.background_spawn(async move { read() }).await;
                    summed.map_err(|error| why(&error).unwrap_or_default())
                }
                Err(error) => Err(error.to_string().into()),
            };
            this.update_in(cx, |this, window, cx| {
                this.comparing = false;
                match summed {
                    Ok(sums) => {
                        let sum = sums.into_iter().next().map(|(_, sum)| sum).unwrap_or_default();
                        this.typed.update(cx, |typed, cx| typed.set_value(sum, window, cx));
                    }
                    Err(why) => this.not_compared = Some(why),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// What came of comparing: whether it matches, and how that is said.
    fn result(&self, cx: &App) -> Option<(Option<bool>, SharedString)> {
        if let Some(why) = &self.not_compared {
            return Some((Some(false), why.clone()));
        }
        let typed = self.typed.read(cx).value();
        if typed.trim().is_empty() || self.failed.is_some() {
            return None;
        }
        if let Some(algorithm) = matching(&typed, &self.sums) {
            return Some((Some(true), t!("Matches {hash}", hash = algorithm.name())));
        }
        let waits = expected(&typed).is_some_and(|(algorithm, _)| self.sum(algorithm).is_none());
        Some(if waits {
            (None, t!("Calculating…"))
        } else {
            (Some(false), t!("No matches found"))
        })
    }

    fn comparison(&self, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let t = theme::tokens(cx);
        let result = self.result(cx).map(|(matches, said)| {
            let (sign, color) = match matches {
                Some(true) => (Some(IconName::Check), t.success),
                Some(false) => (Some(IconName::X), t.destructive),
                None => (None, p.text_secondary),
            };
            row_start()
                .id("fg-properties-hash-result")
                .role(Role::Status)
                .aria_label(said.clone())
                .test_support()
                .gap(px(8.))
                .text_color(color)
                .children(sign.map(|sign| icon(sign).size(px(14.)).flex_none()))
                .child(div().flex_1().min_w_0().text_start().child(said))
        });
        card(p)
            .p(px(12.))
            .gap(px(8.))
            .child(
                row_start()
                    .gap(px(8.))
                    .child(
                        div()
                            .id("fg-properties-hash-typed")
                            .test_support()
                            .flex_1()
                            .min_w_0()
                            .child(
                                Input::new(&self.typed)
                                    .aria_label(t!("Enter a hash to compare"))
                                    .cleanable(true),
                            ),
                    )
                    .child(
                        Button::new("fg-properties-hash-compare")
                            .label(t!("Compare file"))
                            .loading(self.comparing)
                            .disabled(self.comparing || self.failed.is_some())
                            .on_click(cx.listener(|this, _, window, cx| this.compare(window, cx))),
                    ),
            )
            .children(result)
            .into_any_element()
    }

    /// A sum's row.
    fn row(&self, algorithm: Algorithm, p: &FilesPalette, cx: &App) -> AnyElement {
        let name = algorithm.name();
        let sum = self.sum(algorithm);
        let shown = match (sum, &self.making) {
            (Some(sum), _) => SharedString::from(sum.to_owned()),
            (None, Some((making, read))) if making.contains(&algorithm) => {
                t!("Calculating… {percent}%", percent = percent(*read, self.size))
            }
            (None, _) => t!("Calculating…"),
        };
        let copied = sum.unwrap_or_default().to_owned();
        row_start()
            .min_h(ROW)
            .gap(px(12.))
            .px(px(12.))
            .py(px(4.))
            .border_t_1()
            .border_color(p.divider)
            .child(div().w(NAMES).flex_none().text_start().child(name))
            .child(
                div()
                    .id(id_of("fg-properties-hash", name))
                    .role(Role::Label)
                    .aria_label(SharedString::from(format!("{name}: {shown}")))
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .text_start()
                    .map(|value| {
                        if sum.is_some() {
                            value.font_family(theme::mono_font(cx)).text_size(size::XS)
                        } else {
                            value.text_color(p.text_secondary)
                        }
                    })
                    .child(shown),
            )
            .child(div().w(COPY).flex_none().when(sum.is_some(), |cell| {
                cell.child(CopyButton::new(
                    id_of("fg-properties-hash-copy", name),
                    t!("Copy {what}", what = name),
                    t!("Couldn't copy the value"),
                    move |_| copied.clone(),
                ))
            }))
            .into_any_element()
    }

    /// The button that says which sums are listed.
    fn choice(cx: &Context<Self>) -> impl IntoElement {
        let this = cx.weak_entity();
        Button::new("fg-properties-hash-choose")
            .ghost()
            .small()
            .icon(IconName::ListChecks)
            .tooltip(t!("Select hashes to show"))
            .accessibility_label(t!("Select hashes to show"))
            .dropdown_menu(move |menu, _, cx| {
                Algorithm::ALL.into_iter().fold(menu, |menu, algorithm| {
                    let this = this.clone();
                    menu.item(
                        PopupMenuItem::new(algorithm.name())
                            .checked(is_shown(algorithm, cx))
                            .on_click(move |_, _, cx| {
                                turn(algorithm, cx);
                                this.update(cx, |_, cx| cx.notify()).ok();
                            }),
                    )
                })
            })
    }

    fn list(&self, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let rows: Vec<AnyElement> = Algorithm::ALL
            .into_iter()
            .filter(|algorithm| is_shown(*algorithm, cx))
            .map(|algorithm| self.row(algorithm, p, cx))
            .collect();
        card(p)
            .child(
                row_start()
                    .min_h(ROW)
                    .gap(px(12.))
                    .px(px(12.))
                    .text_color(p.text_secondary)
                    .child(div().w(NAMES).flex_none().text_start().child(t!("Algorithm")))
                    .child(div().flex_1().min_w_0().text_start().child(t!("Hash value")))
                    .child(div().flex_none().child(Self::choice(cx))),
            )
            .children(rows)
            .into_any_element()
    }

    /// Why there is no list. All but an online file can be tried again.
    fn failure(&self, why: &SharedString, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        card(p)
            .p(px(12.))
            .gap(px(8.))
            .items_start()
            .child(
                div()
                    .id("fg-properties-hash-failed")
                    .role(Role::Alert)
                    .aria_label(why.clone())
                    .test_support()
                    .text_start()
                    .child(why.clone()),
            )
            .when(!self.online, |card| {
                card.child(
                    Button::new("fg-properties-hash-again")
                        .label(t!("Try again"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.failed = None;
                            cx.notify();
                        })),
                )
            })
            .into_any_element()
    }
}

impl PageView for HashesPage {
    fn is_changed(&self, _: &App) -> bool {
        false
    }

    fn save(&mut self, _: &mut Context<Self>) -> Task<Saved> {
        Task::ready(Ok(()))
    }

    fn moved(&mut self, to: &[PathBuf], _: &mut Context<Self>) {
        if let [path] = to {
            self.path.clone_from(path);
        }
    }

    fn written(&mut self, cx: &mut Context<Self>) {
        self.sums.clear();
        self.writes += 1;
        if !self.online {
            self.failed = None;
        }
        cx.notify();
    }
}

impl Render for HashesPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The page is only drawn while it is open.
        self.make_missing(cx);
        let p = palette(cx);
        let below = match &self.failed {
            Some(why) => self.failure(why, &p, cx),
            None => self.list(&p, cx),
        };
        parts::page("fg-properties-hashes", t!("Hashes"), [self.comparison(&p, cx), below])
    }
}
