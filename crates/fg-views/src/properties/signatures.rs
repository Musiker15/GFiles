//! The page "Signatures" (`Views/Properties/SignaturesPage.xaml`): who signed a file, each signature with whether it holds.
//!
//! Nothing is read before the page is opened.

use super::general::dated;
use super::parts::{self, card, text_line};
use super::readers::Readers;
use super::{PageView, Saved, SharedHost, reason};
use fg_properties::{About, Signature, SignedIn, signatures};
use fg_theme::{FilesPalette, palette};
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_kit::theme::{self, size};
use std::io::ErrorKind;
use std::path::PathBuf;

/// The sign that says whether it holds, and the one that folds.
const SIGN: Pixels = px(24.);
const CHEVRON: Pixels = px(12.);

enum State {
    /// It isn't read, or has to be again.
    Closed,
    Reading,
    /// Why it can't be.
    Failed(SharedString),
    Read(Vec<Signature>),
}

pub(super) struct SignaturesPage {
    path: PathBuf,
    /// Its contents are only online: reading them would download it.
    online: bool,
    state: State,
    /// Those whose certificate isn't shown, by their place in the list.
    folded: Vec<usize>,
    /// How often the file was written to since it was first read.
    writes: usize,
    readers: Entity<Readers>,
    host: SharedHost,
    _free: Subscription,
}

impl SignaturesPage {
    pub(super) fn new(about: &About, readers: Entity<Readers>, host: SharedHost, cx: &mut Context<Self>) -> Self {
        Self {
            path: about.path.clone(),
            online: about.online_only,
            state: if about.online_only {
                State::Failed(t!("Signatures aren't available for online files"))
            } else {
                State::Closed
            },
            folded: Vec::new(),
            writes: 0,
            // The file can be read again.
            _free: cx.observe(&readers, |_, _, cx| cx.notify()),
            readers,
            host,
        }
    }

    /// Shows signatures of a test's own.
    #[cfg(test)]
    pub(super) fn show(&mut self, signatures: Vec<Signature>, cx: &mut Context<Self>) {
        self.writes += 1;
        self.state = State::Read(signatures);
        cx.notify();
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let Some(reading) = self.readers.update(cx, |readers, _| readers.begin()) else {
            return;
        };
        self.state = State::Reading;
        let (path, writes) = (self.path.clone(), self.writes);
        let read = cx.background_spawn(async move { signatures(&path, &reading.stop) });
        cx.spawn(async move |this, cx| {
            let read = read.await;
            this.update(cx, |this, cx| {
                if this.writes != writes {
                    return;
                }
                this.state = match read {
                    Ok(found) => State::Read(found),
                    // It is read once the file is free.
                    Err(error) if error.kind() == ErrorKind::Interrupted => State::Closed,
                    Err(error) => State::Failed(reason(&error)),
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn turn(&mut self, at: usize, cx: &mut Context<Self>) {
        if self.folded.contains(&at) {
            self.folded.retain(|folded| *folded != at);
        } else {
            self.folded.push(at);
        }
        cx.notify();
    }

    /// A signature's title, which folds what is under it.
    fn title(&self, at: usize, one: &Signature, open: bool, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let t = theme::tokens(cx);
        let (sign, color, holds) = if one.holds.is_ok() {
            (IconName::BadgeCheck, t.success, t!("Valid"))
        } else {
            (IconName::TriangleAlert, t.destructive, t!("Not valid"))
        };
        let signed_at = one.signed_at.map(dated);
        let said = [Some(one.signer.clone().into()), Some(holds), signed_at.clone()];
        let said: Vec<SharedString> = said.into_iter().flatten().collect();
        let (hover, ring) = (p.control_secondary, p.accent);
        let (path, place, host) = (self.path.clone(), one.place, self.host.clone());
        row_start()
            .gap(px(12.))
            .pr(px(16.))
            .child(
                row_start()
                    .id(("fg-properties-signature", at))
                    .role(Role::Button)
                    .aria_label(SharedString::from(said.join(", ")))
                    .aria_expanded(open)
                    .tab_index(0)
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .gap(px(12.))
                    .py(px(8.))
                    .px(px(16.))
                    .rounded(px(4.))
                    .border_1()
                    .border_color(transparent_black())
                    .hover(move |style| style.bg(hover))
                    .focus_visible(move |style| style.border_color(ring))
                    .child(icon(sign).size(SIGN).flex_none().text_color(color))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .text_start()
                            .child(one.signer.clone())
                            .children(
                                signed_at.map(|at| div().text_size(size::XS).text_color(p.text_secondary).child(at)),
                            ),
                    )
                    .child(
                        icon(if open {
                            IconName::ChevronUp
                        } else {
                            IconName::ChevronDown
                        })
                        .size(CHEVRON)
                        .flex_none()
                        .text_color(p.text_secondary),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.turn(at, cx))),
            )
            .child(
                Button::new(("fg-properties-certificate", at))
                    .label(t!("Details"))
                    .on_click(move |_, window, cx| host.show_certificate(&path, place, window, cx)),
            )
            .into_any_element()
    }

    fn signature(&self, at: usize, one: &Signature, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let open = !self.folded.contains(&at);
        let key = |name: &str| format!("signature-{name}-{at}");
        let why = one.holds.as_ref().err().map(|error| {
            let why = reason(error);
            div()
                .id(("fg-properties-signature-why", at))
                .role(Role::Label)
                .aria_label(why.clone())
                .test_support()
                .text_start()
                .text_color(theme::tokens(cx).destructive)
                .child(why)
        });
        let through = (one.place == SignedIn::Catalog).then(|| {
            let said = t!("Signed through a Windows catalog");
            div()
                .id(("fg-properties-signature-catalog", at))
                .role(Role::Label)
                .aria_label(said.clone())
                .test_support()
                .text_start()
                .text_color(p.text_secondary)
                .child(said)
        });
        let line = |name: &str, said: SharedString, value: SharedString| text_line(&key(name), said, value, p);
        card(p)
            .child(self.title(at, one, open, p, cx))
            .when(open, |card| {
                card.child(
                    col()
                        .gap(px(8.))
                        .p(px(16.))
                        .border_t_1()
                        .border_color(p.divider)
                        .children(why)
                        .children(through)
                        .child(line("version", t!("Version"), format!("V{}", one.version).into()))
                        .child(line("issuer", t!("Issued by"), one.issuer.clone().into()))
                        .child(line("signer", t!("Issued to"), one.signer.clone().into()))
                        .child(line("from", t!("Valid from"), dated(one.valid_from)))
                        .child(line("to", t!("Valid to"), dated(one.valid_to))),
                )
            })
            .into_any_element()
    }
}

/// What stands on the page where there is no signature.
fn message(said: SharedString, role: Role, p: &FilesPalette) -> AnyElement {
    card(p)
        .p(px(16.))
        .child(
            div()
                .id("fg-properties-signatures-message")
                .role(role)
                .aria_label(said.clone())
                .test_support()
                .text_start()
                .child(said),
        )
        .into_any_element()
}

impl PageView for SignaturesPage {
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
        if !self.online {
            self.writes += 1;
            self.state = State::Closed;
            cx.notify();
        }
    }
}

impl Render for SignaturesPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The page is only drawn while it is open.
        if matches!(self.state, State::Closed) {
            self.read(cx);
        }
        let p = palette(cx);
        let cards = match &self.state {
            State::Closed | State::Reading => vec![message(t!("Checking…"), Role::Status, &p)],
            State::Failed(why) => vec![message(why.clone(), Role::Alert, &p)],
            State::Read(found) if found.is_empty() => {
                vec![message(t!("No signature found"), Role::Status, &p)]
            }
            State::Read(found) => {
                let found = found.iter().enumerate();
                found.map(|(at, one)| self.signature(at, one, &p, cx)).collect()
            }
        };
        parts::page("fg-properties-signatures", t!("Signatures"), cards)
    }
}
