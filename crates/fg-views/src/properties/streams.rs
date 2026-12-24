//! The page "Data streams": what an NTFS file has beside its own contents, each piece with a name. Files puts them into
//! the list of a folder; here they are with the file they belong to.

use super::parts::{self, card, in_full};
use super::readers::Readers;
use super::{Failure, PageView, Saved, SharedHost, reason};
use fg_properties::{About, Stream, named_streams, remove_stream};
use fg_theme::{FilesPalette, palette};
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_kit::theme::size;
use glint_model::paths::into_text;
use glint_views::dialogs::{self, Question};
use std::path::PathBuf;

/// What Windows notes a download in.
const DOWNLOADED: &str = "Zone.Identifier";

pub(super) struct StreamsPage {
    path: PathBuf,
    streams: Vec<Stream>,
    failed: Option<Failure>,
    readers: Entity<Readers>,
    host: SharedHost,
}

impl StreamsPage {
    pub(super) fn new(about: &About, readers: Entity<Readers>, host: SharedHost) -> Self {
        Self {
            path: about.path.clone(),
            streams: about.streams.clone(),
            failed: None,
            readers,
            host,
        }
    }

    /// Reads which there are now.
    fn read(&self, cx: &Context<Self>) {
        let path = self.path.clone();
        let reading = cx.background_spawn(async move { named_streams(&path) });
        cx.spawn(async move |this, cx| {
            let streams = reading.await;
            this.update(cx, |this, cx| {
                this.streams = streams;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn ask_to_remove(stream: &Stream, window: &mut Window, cx: &mut Context<Self>) {
        let (page, stream) = (cx.weak_entity(), stream.clone());
        dialogs::confirm(
            window,
            cx,
            t!("Delete the data stream"),
            t!(
                "“{name}” is deleted at once, and Undo doesn't bring it back. The file itself stays.",
                name = into_text(&stream.name)
            ),
            t!("Delete"),
            Question::Danger,
            move |_, cx| {
                page.update(cx, |page, cx| page.remove(&stream, cx)).ok();
            },
        );
    }

    fn remove(&self, stream: &Stream, cx: &mut Context<Self>) {
        let (name, turn) = (stream.name.clone(), Readers::turn(&self.readers, cx));
        // The page is held until it is gone, whatever becomes of its window.
        let this = cx.entity();
        cx.spawn(async move |_, cx| {
            let turn = turn.await;
            let path = this.update(cx, |this, _| this.path.clone());
            let (at, named) = (path.clone(), name.clone());
            let removed = cx.background_spawn(async move { remove_stream(&at, &named) }).await;
            this.update(cx, |this, cx| {
                this.failed = removed.err().map(|error| Failure {
                    what: into_text(&name).into(),
                    reason: reason(&error),
                });
                this.host.clone().changed(&[path], cx);
                this.read(cx);
                cx.notify();
            });
            cx.update(|cx| turn.end(cx));
        })
        .detach();
    }

    fn row(at: usize, stream: &Stream, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let name: SharedString = into_text(&stream.name).into();
        let downloaded = stream.name.eq_ignore_ascii_case(DOWNLOADED);
        let about = downloaded.then(|| t!("Windows notes here that the file came from the internet."));
        let (opened, removed) = (stream.clone(), stream.clone());
        let button =
            |id: &'static str, label: SharedString| Button::new((id, at)).label(label).aria_description(name.clone());
        card(p)
            .child(
                row_start()
                    .gap(px(12.))
                    .p(px(16.))
                    .child(
                        col()
                            .id(("fg-properties-stream", at))
                            .role(Role::Label)
                            .aria_label(SharedString::from(format!("{name}, {}", in_full(stream.size))))
                            .test_support()
                            .flex_1()
                            .min_w_0()
                            .text_start()
                            .child(div().truncate().child(name.clone()))
                            .child(
                                div()
                                    .text_size(size::XS)
                                    .text_color(p.text_secondary)
                                    .child(in_full(stream.size)),
                            )
                            .children(
                                about.map(|about| div().text_size(size::XS).text_color(p.text_secondary).child(about)),
                            ),
                    )
                    .child(button("fg-properties-stream-open", t!("Open")).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.host.clone().open_stream(&this.path, &opened.name, cx);
                        },
                    )))
                    .child(
                        button("fg-properties-stream-delete", t!("Delete"))
                            .on_click(cx.listener(move |_, _, window, cx| Self::ask_to_remove(&removed, window, cx))),
                    ),
            )
            .into_any_element()
    }
}

/// A sentence in a card of its own.
fn says(id: &'static str, said: SharedString, role: Role, p: &FilesPalette) -> AnyElement {
    let said = div()
        .id(id)
        .role(role)
        .aria_label(said.clone())
        .test_support()
        .text_start()
        .child(said);
    card(p).p(px(16.)).child(said).into_any_element()
}

impl PageView for StreamsPage {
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
        self.read(cx);
    }
}

impl Render for StreamsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let failed = self.failed.as_ref().map(|failed| {
            let said = t!("{name}: {reason}", name = failed.what, reason = failed.reason);
            says("fg-properties-streams-failed", said, Role::Alert, &p)
        });
        let none = self.streams.is_empty().then(|| {
            let said = t!("This file has no data streams any more.");
            says("fg-properties-streams-none", said, Role::Status, &p)
        });
        let rows: Vec<AnyElement> = (self.streams.iter().enumerate())
            .map(|(at, stream)| Self::row(at, stream, &p, cx))
            .collect();
        let cards = failed.into_iter().chain(none).chain(rows);
        parts::page("fg-properties-streams", t!("Data streams"), cards)
    }
}
