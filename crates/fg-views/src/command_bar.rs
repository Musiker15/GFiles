//! Files' command bar: the card over the page with what can be done to the folder and to what is selected in it. A
//! button sends Glint's own action to what has the keyboard, as its key would, and is greyed out by Glint's rules.
//! Measures are Files v4.4's (`UserControls/Toolbar.xaml:57-91`) and `WinUI`'s command bar.

use fg_theme::palette;
use glint_explorer::explorer;
use glint_kit::kit::prelude::*;
use glint_kit::{actions, t};
use glint_views::components::command_bar::{Facts, keyed};

/// `AppBarThemeCompactHeight` (`CommandBar_themeresources.xaml:72`).
const HEIGHT: Pixels = px(48.);
/// A button in it: that height less `AppBarButtonInnerBorderMargin` (6 px above and below, 2 px beside).
const BUTTON: Pixels = px(36.);
const BUTTON_GAP: Pixels = px(4.);
const SIGN: Pixels = px(16.);
/// The card's corners (`Toolbar.xaml:57-63`).
const RADIUS: Pixels = px(8.);

/// The command bar of a window.
pub struct FilesCommandBar {
    _explorer: Subscription,
}

/// One button: its sign, its name, the key it stands for, and whether it can be used now.
struct Command {
    id: &'static str,
    sign: IconName,
    /// The name with the key in it, for the tooltip.
    tip: SharedString,
    label: SharedString,
    action: Box<dyn Action>,
    enabled: bool,
}

impl Command {
    fn button(self) -> Button {
        let action = self.action;
        Button::new(self.id)
            .ghost()
            .h(BUTTON)
            .icon(icon(self.sign).size(SIGN))
            .accessibility_label(self.label)
            .tooltip(self.tip)
            .disabled(!self.enabled)
            .on_click(move |_, window, cx| window.dispatch_action(action.boxed_clone(), cx))
    }
}

impl FilesCommandBar {
    /// The bar for the tab shown (`explorer::init` must have run).
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let explorer = explorer::explorer(cx);
        Self {
            _explorer: cx.observe(&explorer, |_, _, cx| cx.notify()),
        }
    }

    /// The buttons after New folder, in Files' order.
    fn commands(facts: &Facts) -> [Command; 5] {
        let some = facts.selected > 0;
        let writable = !facts.access.read_only;
        [
            Command {
                id: "fg-cut",
                sign: IconName::Scissors,
                tip: keyed("Cut ({0})", &[&actions::Cut]),
                label: t!("Cut"),
                action: Box::new(actions::Cut),
                enabled: some && writable,
            },
            Command {
                id: "fg-copy",
                sign: IconName::Copy,
                tip: keyed("Copy ({0})", &[&actions::Copy]),
                label: t!("Copy"),
                action: Box::new(actions::Copy),
                enabled: some,
            },
            Command {
                id: "fg-paste",
                sign: IconName::ClipboardPaste,
                tip: keyed("Paste ({0})", &[&actions::Paste]),
                label: t!("Paste"),
                action: Box::new(actions::Paste),
                enabled: facts.can_make() && writable,
            },
            Command {
                id: "fg-rename",
                sign: IconName::PenLine,
                tip: keyed("Rename ({0})", &[&actions::Rename]),
                label: t!("Rename"),
                action: Box::new(actions::Rename),
                enabled: some && writable,
            },
            Command {
                id: "fg-delete",
                sign: IconName::Trash,
                tip: keyed("Delete ({0})", &[&actions::Delete]),
                label: t!("Delete"),
                action: Box::new(actions::Delete),
                // In the Recycle Bin, read-only otherwise, Delete is for good, and allowed.
                enabled: some && (writable || facts.access.bin),
            },
        ]
    }
}

impl Render for FilesCommandBar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let settings = glint_explorer::state::settings(cx);
        let facts = Facts::read(explorer::explorer(cx).read(cx), false, settings);
        let new = Command {
            id: "fg-new-folder",
            sign: IconName::FolderPlus,
            tip: keyed("New folder ({0})", &[&actions::NewFolder]),
            label: t!("New folder"),
            action: Box::new(actions::NewFolder),
            enabled: facts.can_make() && !facts.access.read_only,
        };
        row_start()
            .id("fg-command-bar")
            .role(Role::Toolbar)
            .aria_label(t!("Commands"))
            .test_support()
            .flex_none()
            .w_full()
            .h(HEIGHT)
            .px(px(6.))
            .gap(BUTTON_GAP)
            .rounded(RADIUS)
            .bg(p.card_secondary)
            .border_1()
            .border_color(p.card_stroke)
            .child(new.button().label(t!("New folder")))
            .child(div().flex_none().w(px(1.)).h(px(20.)).mx(px(4.)).bg(p.divider))
            .children(Self::commands(&facts).map(|command| command.button().w(px(40.))))
    }
}
