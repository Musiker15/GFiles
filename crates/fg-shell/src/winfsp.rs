//! `WinFsp`, the driver that shows a server or an open folder with a password as a folder of Windows: whether it is
//! there, and the card that installs it.

use crate::connections::words;
use crate::parts::{note, warning_line};
use fg_remote::winfsp;
use glint_core::host::ipc::Channel;
use glint_kit::kit::prelude::*;
use glint_kit::{t, theme};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// How installing it stands.
enum Setup {
    None,
    /// It is on its way until this is set.
    Running(Arc<AtomicBool>),
    Failed(SharedString),
}

/// The card that installs it. It stops what is on its way when it goes.
pub(crate) struct Card {
    why: SharedString,
    setup: Setup,
}

/// It is installed now.
pub(crate) struct Installed;

impl EventEmitter<Installed> for Card {}

impl Card {
    /// `why` says what it is needed for.
    pub(crate) fn new(why: SharedString, cx: &mut Context<Self>) -> Self {
        cx.on_release(|this, _| {
            if let Setup::Running(stop) = &this.setup {
                stop.store(true, Ordering::SeqCst);
            }
        })
        .detach();
        Self {
            why,
            setup: Setup::None,
        }
    }

    fn install(&mut self, cx: &mut Context<Self>) {
        let stop = Arc::new(AtomicBool::new(false));
        self.setup = Setup::Running(stop.clone());
        cx.notify();
        let installing =
            glint_core::host::async_runtime::spawn(
                async move { winfsp::install(&stop, &Channel::new(|_| Ok(()))).await },
            );
        cx.spawn(async move |this, cx| {
            let done = installing.await;
            this.update(cx, |this, cx| {
                this.setup = match done {
                    Ok(Ok(())) => {
                        cx.emit(Installed);
                        Setup::None
                    }
                    Ok(Err(error)) => Setup::Failed(words(&error)),
                    Err(error) => Setup::Failed(error.to_string().into()),
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Render for Card {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let running = matches!(self.setup, Setup::Running(_));
        let install = Button::new("fg-winfsp-install")
            .primary()
            .icon(IconName::Download)
            .label(t!("Install {name}", name = "WinFsp"))
            .loading(running)
            .disabled(running)
            .on_click(cx.listener(|this, _, _, cx| this.install(cx)));
        let page = Button::new("fg-winfsp-page")
            .link()
            .icon(IconName::ExternalLink)
            .label("github.com/winfsp/winfsp")
            .on_click(|_, _, cx| cx.open_url(winfsp::PAGE));
        col()
            .id("fg-needs-winfsp")
            .role(Role::Group)
            .aria_label(self.why.clone())
            .test_support()
            .gap(px(8.))
            .px(space(4.))
            .py(space(3.))
            .rounded(theme::size::RADIUS_LG)
            .border_1()
            .border_color(t.border)
            .bg(t.primary.opacity(0.05))
            .child(div().child(self.why.clone()))
            // Its licence asks for these words, and for the way to its page.
            .child(note(winfsp::NOTICE, cx))
            .children(match &self.setup {
                Setup::Failed(why) => Some(warning_line(why.clone(), cx)),
                _ => None,
            })
            .child(row_start().gap(px(8.)).child(install).child(page))
    }
}
