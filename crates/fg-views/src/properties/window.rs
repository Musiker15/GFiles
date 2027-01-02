//! The window itself (`Views/Properties/MainPropertiesPage.xaml`): the title, the pages at the start, the page shown, and
//! Save and Cancel.

use super::compatibility::CompatibilityPage;
use super::customize::CustomizePage;
use super::details::{Cleared, DetailsPage};
use super::drive::{Asked, DrivePage};
use super::general::{Entered, Found, GeneralPage};
use super::hashes::HashesPage;
use super::library::LibraryPage;
use super::readers::Readers;
use super::security::{Item, SecurityPage};
use super::shortcut::ShortcutPage;
use super::signatures::SignaturesPage;
use super::streams::StreamsPage;
use super::{AnyPage, Asks, Failure, PageView as _, SharedHost, reason, save_begins, save_ended};
use crate::sidebar::id_of;
use fg_properties::{About, DriveAbout, LinkKind, Page, Subject, about, drive, pages};
use fg_theme::{FilesPalette, palette};
use glint_explorer::core_bridge;
use glint_kit::kit::prelude::*;
use glint_kit::theme::{self, size};
use glint_kit::{perf, t};
use glint_model::format::format_count;
use glint_views::dialogs::{self, Choice, Question};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

/// The title (`MainPropertiesPage.xaml:26`).
const TITLE: Pixels = px(36.);
const CLOSE: Pixels = px(46.);
/// The pages at the start: with their names, and as pictures alone in a narrow window.
const SIDE: Pixels = px(200.);
const SIDE_NARROW: Pixels = px(56.);
const NARROW: Pixels = px(600.);
const ITEM: Pixels = px(36.);
const PILL: Pixels = px(16.);
/// Save and Cancel (`MainPropertiesPage.xaml:104-138`).
const FOOT: Pixels = px(52.);
const BUTTON: Pixels = px(96.);
/// How many failures are told one by one.
const TOLD: usize = 5;

/// What was read of the window's items.
enum Read {
    Items(Found),
    Drive(DriveAbout),
    Nothing(String),
}

/// Whether the window goes once what is written is written, or the drive is formatted.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Leaving {
    No,
    /// It was closed meanwhile. It stays all the same where something couldn't be saved.
    Closed,
    /// The main window is gone, so it goes whatever becomes of what it saves.
    Alone,
}

/// A properties window's content.
pub struct PropertiesWindow {
    subject: Subject,
    host: SharedHost,
    /// Who reads the items now.
    readers: Entity<Readers>,
    general: Entity<GeneralPage>,
    /// What stands for it where the window is about a drive.
    drive: Option<Entity<DrivePage>>,
    /// The pages there are, in the order they are listed.
    pages: Vec<(Page, Rc<dyn AnyPage>)>,
    shown: Page,
    focus: FocusHandle,
    saving: bool,
    /// Whether Windows' window that formats the drive is over this one.
    formatting: bool,
    leaving: Leaving,
    failures: Vec<Failure>,
    /// When it was asked for, until what it is about is drawn.
    asked: Option<Instant>,
    _subscriptions: Vec<Subscription>,
}

impl PropertiesWindow {
    /// The properties of `subject`.
    pub fn new(subject: Subject, host: SharedHost, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let readers = cx.new(|_| Readers::default());
        let general = cx.new(|cx| GeneralPage::new(host.clone(), readers.clone(), cx));
        let focus = cx.focus_handle();
        let subscriptions = vec![
            cx.observe(&general, |_, _, cx| cx.notify()),
            cx.subscribe_in(&general, window, |this, _, _: &Entered, window, cx| {
                this.save(window, cx);
            }),
            window.observe_window_appearance(|_, cx| theme::on_appearance_changed(cx)),
            cx.observe_global_in::<theme::GlintTheme>(window, |_, window, cx| {
                window.set_background_appearance(theme::window_background(cx));
                cx.notify();
            }),
            // What had the keyboard is gone: Escape and Ctrl+S go on working.
            cx.on_focus_lost(window, |this, window, cx| {
                if !window.has_active_dialog(cx) {
                    this.focus.focus(window, cx);
                }
            }),
        ];
        let this = cx.weak_entity();
        window.on_window_should_close(cx, move |_, cx| this.update(cx, Self::may_close).unwrap_or(true));
        focus.focus(window, cx);
        let first: Rc<dyn AnyPage> = Rc::new(general.clone());
        let mut this = Self {
            subject,
            host,
            readers,
            pages: vec![(Page::General, first)],
            general,
            drive: None,
            shown: Page::General,
            focus,
            saving: false,
            formatting: false,
            leaving: Leaving::No,
            failures: Vec::new(),
            asked: None,
            _subscriptions: subscriptions,
        };
        this.read(window, cx);
        this
    }

    /// Shows `page`, once what it is about is read, where there is such a page.
    pub fn turn_to(&mut self, page: Page, cx: &mut Context<Self>) {
        self.shown = page;
        cx.notify();
    }

    /// Says when the window was asked for, to time how long it takes.
    pub fn asked_at(&mut self, at: Instant) {
        self.asked = Some(at);
    }

    /// Reads what the window is about.
    fn read(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let subject = self.subject.clone();
        let read = cx.background_spawn(async move { read(&subject) });
        cx.spawn_in(window, async move |this, cx| {
            let read = read.await;
            this.update_in(cx, |this, window, cx| this.show(read, window, cx)).ok();
        })
        .detach();
    }

    fn show(&mut self, read: Read, window: &mut Window, cx: &mut Context<Self>) {
        match read {
            Read::Items(found) => {
                self.add_pages(&found.about, window, cx);
                self.general.update(cx, |page, cx| page.show(found, window, cx));
            }
            Read::Drive(about) => {
                let (path, keeps_rights) = (about.root.clone(), about.keeps_rights);
                let host = self.host.clone();
                let page = cx.new(|cx| DrivePage::new(about, host, window, cx));
                cx.observe(&page, |_, _, cx| cx.notify()).detach();
                cx.subscribe_in(&page, window, |this, _, asked: &Asked, window, cx| match asked {
                    Asked::Save => this.save(window, cx),
                    Asked::Format => this.format(window, cx),
                })
                .detach();
                self.pages = vec![(Page::General, Rc::new(page.clone()))];
                self.drive = Some(page);
                if keeps_rights {
                    let (folder, drive) = (true, true);
                    let security = self.security(Item { path, folder, drive }, window, cx);
                    self.pages.push((Page::Security, security));
                }
            }
            Read::Nothing(reason) => {
                self.drive = None;
                self.pages = vec![(Page::General, Rc::new(self.general.clone()))];
                self.general.update(cx, |page, cx| page.fail(reason.into(), cx));
            }
        }
        // A formatted drive may have fewer.
        if !self.pages.iter().any(|(page, _)| *page == self.shown) {
            self.shown = Page::General;
        }
        cx.notify();
    }

    /// Has Windows show its window that formats the drive, and reads the drive again once that is closed. This one
    /// stays until then: Windows' would go with it, and leave the drive half done.
    fn format(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.drive.clone().filter(|_| !self.formatting) else {
            return;
        };
        self.formatting = true;
        page.update(cx, |page, cx| page.set_formatting(true, cx));
        save_begins(cx);
        let host = self.host.clone();
        let letter = page.read(cx).letter();
        let formatted = host.format(letter, window, cx);
        let (this, handle) = (cx.entity(), window.window_handle());
        cx.spawn(async move |_, cx| {
            formatted.await;
            let paths = this.update(cx, |this, _| {
                this.formatting = false;
                this.paths()
            });
            cx.update(|cx| host.changed(&paths, cx));
            handle
                .update(cx, |_, window, cx| {
                    this.update(cx, |this, cx| {
                        page.update(cx, |page, cx| page.set_formatting(false, cx));
                        if this.leaving == Leaving::No {
                            this.read(window, cx);
                        } else {
                            this.leave(window, cx);
                        }
                    });
                })
                .ok();
            cx.update(save_ended);
        })
        .detach();
    }

    /// Adds the pages that go with `about`.
    fn add_pages(&mut self, about: &[About], window: &mut Window, cx: &mut Context<Self>) {
        let general: Rc<dyn AnyPage> = Rc::new(self.general.clone());
        let Some(first) = about.first() else { return };
        self.pages = pages(&self.subject, about)
            .into_iter()
            .map(|page| -> (Page, Rc<dyn AnyPage>) {
                match page {
                    Page::General => (page, general.clone()),
                    Page::Signatures => {
                        let (readers, host) = (self.readers.clone(), self.host.clone());
                        let signatures = cx.new(|cx| SignaturesPage::new(first, readers, host, cx));
                        (page, Rc::new(signatures))
                    }
                    Page::Streams => {
                        let (readers, host) = (self.readers.clone(), self.host.clone());
                        let streams = cx.new(|_| StreamsPage::new(first, readers, host));
                        (page, Rc::new(streams))
                    }
                    Page::Security => {
                        let (path, folder) = (first.path.clone(), first.folder);
                        let drive = false;
                        (page, self.security(Item { path, folder, drive }, window, cx))
                    }
                    Page::Hashes => {
                        let readers = self.readers.clone();
                        let hashes = cx.new(|cx| HashesPage::new(first, readers, window, cx));
                        (page, Rc::new(hashes))
                    }
                    Page::Shortcut => {
                        let web = first.link == Some(LinkKind::Web);
                        let host = self.host.clone();
                        let shortcut = cx.new(|_| ShortcutPage::new(first.path.clone(), web, host));
                        cx.observe(&shortcut, |_, _, cx| cx.notify()).detach();
                        cx.subscribe_in(&shortcut, window, |this, _, _: &Entered, window, cx| {
                            this.save(window, cx);
                        })
                        .detach();
                        (page, Rc::new(shortcut))
                    }
                    Page::Library => {
                        let shows = first.library.clone().unwrap_or_default();
                        let host = self.host.clone();
                        let library = cx.new(|_| LibraryPage::new(first.path.clone(), shows, host));
                        cx.observe(&library, |_, _, cx| cx.notify()).detach();
                        (page, Rc::new(library))
                    }
                    Page::Details => {
                        let paths = about.iter().map(|item| item.path.clone()).collect();
                        let readers = self.readers.clone();
                        let details = cx.new(|_| DetailsPage::new(paths, readers));
                        cx.observe(&details, |_, _, cx| cx.notify()).detach();
                        cx.subscribe_in(&details, window, |this, _, _: &Entered, window, cx| {
                            this.save(window, cx);
                        })
                        .detach();
                        cx.subscribe_in(&details, window, |this, _, cleared: &Cleared, window, cx| {
                            this.failures.clone_from(&cleared.0);
                            let paths = this.paths();
                            this.host.clone().changed(&paths, cx);
                            if this.leaving != Leaving::No && this.may_go() {
                                this.leave(window, cx);
                            } else {
                                this.stay(cx);
                            }
                        })
                        .detach();
                        (page, Rc::new(details))
                    }
                    Page::Customization => {
                        let path = first.path.clone();
                        let customize = cx.new(|cx| CustomizePage::new(path, !first.folder, window, cx));
                        cx.observe(&customize, |_, _, cx| cx.notify()).detach();
                        (page, Rc::new(customize))
                    }
                    Page::Compatibility => {
                        let program = first.program.clone().unwrap_or_else(|| first.path.clone());
                        let (itself, host) = (program == first.path, self.host.clone());
                        let over = window.window_handle();
                        let compatibility = cx.new(|_| CompatibilityPage::new(program, itself, host, over));
                        cx.observe(&compatibility, |_, _, cx| cx.notify()).detach();
                        (page, Rc::new(compatibility))
                    }
                }
            })
            .collect();
    }

    /// The page with the rights of `item`.
    fn security(&self, item: Item, window: &mut Window, cx: &mut Context<Self>) -> Rc<dyn AnyPage> {
        let host = self.host.clone();
        let security = cx.new(|_| SecurityPage::new(item, host));
        cx.observe_in(&security, window, |this, security, window, cx| {
            cx.notify();
            // It was to go while the item was given to another owner.
            if this.leaving == Leaving::No || this.saving || security.read(cx).is_writing() {
                return;
            }
            if this.leaving == Leaving::Closed && security.read(cx).has_trouble() {
                // It couldn't be, which nobody would hear of.
                this.leaving = Leaving::No;
            } else {
                this.leave(window, cx);
            }
        })
        .detach();
        Rc::new(security)
    }

    /// The page `page`, which is a `P`.
    #[cfg(test)]
    fn page<P: 'static>(&self, page: Page) -> Entity<P> {
        let found = self.pages.iter().find(|(of, _)| *of == page).expect("it is listed");
        found.1.view().downcast().expect("it is one")
    }

    /// The box the sum to compare with is typed in.
    #[cfg(test)]
    pub(crate) fn hash_input(&self, cx: &App) -> Entity<InputState> {
        self.page::<HashesPage>(Page::Hashes).read(cx).typed_input()
    }

    /// Whether the file is read for its sums, or was.
    #[cfg(test)]
    pub(crate) fn makes_hashes(&self, cx: &App) -> bool {
        self.page::<HashesPage>(Page::Hashes).read(cx).has_begun()
    }

    /// Shows signatures of a test's own.
    #[cfg(test)]
    pub(crate) fn show_signatures(&self, signatures: Vec<fg_properties::Signature>, cx: &mut App) {
        let page = self.page::<SignaturesPage>(Page::Signatures);
        page.update(cx, |page, cx| page.show(signatures, cx));
    }

    /// Changes the rights that are edited.
    #[cfg(test)]
    pub(crate) fn edit_rights(&self, cx: &mut App, change: impl FnOnce(&mut super::security::Edited)) {
        let page = self.page::<SecurityPage>(Page::Security);
        page.update(cx, |page, cx| page.edit(cx, change));
    }

    /// The rights that are edited, once they are read.
    #[cfg(test)]
    pub(crate) fn rights(&self, cx: &App) -> Option<super::security::Edited> {
        let page = self.page::<SecurityPage>(Page::Security);
        page.read(cx).edited().cloned()
    }

    /// The box the property `key` is typed in.
    #[cfg(test)]
    pub(crate) fn detail_input(&self, key: &str, cx: &App) -> Entity<InputState> {
        let page = self.page::<DetailsPage>(Page::Details);
        page.read(cx).input(key).expect("it can be typed")
    }

    /// What the page of the details shows, once it is read.
    #[cfg(test)]
    pub(crate) fn detail_values(&self, cx: &App) -> Vec<(&'static str, SharedString)> {
        self.page::<DetailsPage>(Page::Details).read(cx).values(cx)
    }

    /// The box with the path of the file with the icons.
    #[cfg(test)]
    pub(crate) fn icons_input(&self, cx: &App) -> Entity<InputState> {
        self.page::<CustomizePage>(Page::Customization).read(cx).typed_input()
    }

    /// Which icon is chosen, if one is, and how many there are to choose from.
    #[cfg(test)]
    pub(crate) fn chosen_icon(&self, cx: &App) -> (Option<i32>, usize) {
        self.page::<CustomizePage>(Page::Customization).read(cx).chosen_of()
    }

    /// The boxes the target and the arguments of the shortcut are typed in.
    #[cfg(test)]
    pub(crate) fn shortcut_inputs(&self, cx: &App) -> (Entity<InputState>, Entity<InputState>) {
        let page = self.page::<ShortcutPage>(Page::Shortcut);
        page.read(cx).inputs().expect("it is read")
    }

    /// Puts a page of a test's own in the place of `page`.
    #[cfg(test)]
    pub(crate) fn add_page(&mut self, page: Page, view: Rc<dyn AnyPage>, cx: &mut Context<Self>) {
        self.pages.retain(|(of, _)| *of != page);
        self.pages.push((page, view));
        cx.notify();
    }

    /// The box the name is typed in.
    #[cfg(test)]
    pub(crate) fn name_input(&self, cx: &App) -> Entity<InputState> {
        match &self.drive {
            Some(drive) => drive.read(cx).label_input(),
            None => self.general.read(cx).name_input().expect("one item has a name"),
        }
    }

    /// Shows a drive of a test's own.
    #[cfg(test)]
    pub(crate) fn show_drive(&mut self, about: DriveAbout, window: &mut Window, cx: &mut Context<Self>) {
        self.show(Read::Drive(about), window, cx);
    }

    /// Set once nobody wants the folder's count any more.
    #[cfg(test)]
    pub(crate) fn stop(&self, cx: &App) -> std::sync::Arc<std::sync::atomic::AtomicBool> {
        self.readers.read(cx).stop()
    }

    /// How far saving is, for a test that waits for its end in vain.
    #[cfg(test)]
    pub(crate) fn how_it_goes(&self, cx: &App) -> String {
        let pages = self.pages.iter().filter(|(_, page)| page.is_changed(cx));
        let left: Vec<_> = pages.map(|(page, _)| page).collect();
        format!(
            "saving: {}, not saved: {left:?}, failed: {:?}",
            self.saving, self.failures
        )
    }

    /// Who reads the items now.
    #[cfg(test)]
    pub(crate) fn clone_readers(&self) -> Entity<Readers> {
        self.readers.clone()
    }

    /// What the window is about, which has another path once it was renamed.
    #[must_use]
    pub fn subject(&self) -> &Subject {
        &self.subject
    }

    /// Goes by the paths the first page has, and has the others do so.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let paths = self.general.read(cx).paths();
        if paths.is_empty() || paths == self.paths() {
            return;
        }
        for (page, view) in &self.pages {
            if *page != Page::General {
                view.moved(&paths, cx);
            }
        }
        self.subject = Subject::Items(paths);
    }

    /// The paths the window is about.
    fn paths(&self) -> Vec<PathBuf> {
        match &self.subject {
            Subject::Items(paths) => paths.clone(),
            Subject::Drive(root) => vec![root.clone()],
        }
    }

    /// Whether something isn't saved yet.
    #[must_use]
    pub fn is_changed(&self, cx: &App) -> bool {
        self.pages.iter().any(|(_, page)| page.is_changed(cx))
    }

    /// Whether the window may go now. While something is written or the drive is formatted, it goes once that is done.
    fn may_close(&mut self, cx: &mut Context<Self>) -> bool {
        let writing = self.pages.iter().any(|(_, page)| page.is_writing(cx));
        let busy = self.saving || self.formatting || writing;
        if self.leaving != Leaving::Alone {
            self.leaving = if busy { Leaving::Closed } else { Leaving::No };
        }
        !busy
    }

    /// Whether nobody has to be told any more what couldn't be saved.
    fn may_go(&self) -> bool {
        self.failures.is_empty() || self.leaving == Leaving::Alone
    }

    /// Something was written, not all of it maybe, and the window stays.
    fn stay(&mut self, cx: &mut Context<Self>) {
        self.leaving = Leaving::No;
        for (_, page) in &self.pages {
            page.written(cx);
        }
        cx.notify();
    }

    /// The main window is gone, and this one goes too, once what it is saving is saved or couldn't be.
    pub fn go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.leaving = Leaving::Alone;
        self.leave(window, cx);
    }

    /// Closes the window, once what it is saving is saved. It stays where something couldn't be, which is told then.
    pub fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.may_close(cx) {
            window.remove_window();
        }
    }

    /// What the pages have to ask before they are saved.
    pub(crate) fn questions(&self, cx: &App) -> Vec<Asks> {
        self.pages.iter().filter_map(|(_, page)| page.question(cx)).collect()
    }

    /// Saves all pages, once what they have to ask is answered.
    pub fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving || window.has_active_dialog(cx) || !self.is_changed(cx) {
            return;
        }
        let asks = self.questions(cx);
        let Some(first) = asks.first() else {
            self.save_now(window, cx);
            return;
        };
        let title = first.about.clone();
        let question = asks
            .iter()
            .map(|asks| asks.says.as_ref())
            .collect::<Vec<_>>()
            .join("\n\n");
        let this = cx.weak_entity();
        dialogs::choose(
            window,
            cx,
            title,
            question.into(),
            vec![Choice::leave("fg-properties-not-yet", t!("Cancel"))],
            Choice::new("fg-properties-sure", t!("Save"), move |window, cx| {
                this.update(cx, |this, cx| this.save_now(window, cx)).ok();
            }),
            Question::Danger,
        );
    }

    /// Saves all pages, General first, whose new name the others go by. Without a failure the window closes. Nothing
    /// reads the items meanwhile.
    fn save_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving || !self.is_changed(cx) {
            return;
        }
        self.saving = true;
        self.failures.clear();
        cx.notify();
        save_begins(cx);
        // The view is held until all is saved, whatever becomes of its window.
        let (this, handle) = (cx.entity(), window.window_handle());
        let (pages, host) = (self.pages.clone(), self.host.clone());
        let turn = Readers::turn(&self.readers, cx);
        cx.spawn(async move |_, cx| {
            let turn = turn.await;
            let mut failures = Vec::new();
            let mut again = false;
            // A protected file takes nothing more, so that waits until the other pages have written what they had.
            let mut protects = true;
            for (_, page) in &pages {
                cx.update(|cx| page.before_saving(cx)).await;
            }
            for (_, page) in &pages {
                if !cx.update(|cx| page.is_changed(cx)) {
                    continue;
                }
                let saved = cx.update(|cx| page.save(cx));
                if let Err(failed) = saved.await {
                    failures.extend(failed);
                    protects &= !cx.update(|cx| page.is_unwritten(cx));
                    again |= cx.update(|cx| page.may_try_again(cx));
                }
                this.update(cx, Self::follow);
            }
            for (_, page) in pages.iter().filter(|_| protects) {
                let saved = cx.update(|cx| page.protect(cx));
                failures.extend(saved.await.err().into_iter().flatten());
            }
            let (goes, paths) = this.update(cx, |this, cx| {
                this.saving = false;
                this.failures = failures;
                let goes = this.may_go();
                if !goes {
                    this.stay(cx);
                }
                (goes, this.paths())
            });
            cx.update(|cx| {
                turn.end(cx);
                host.changed(&paths, cx);
            });
            if goes {
                // Gone already where the app is ending.
                handle
                    .update(cx, |_, window, cx| this.update(cx, |this, cx| this.leave(window, cx)))
                    .ok();
            } else if again {
                handle
                    .update(cx, |_, window, cx| Self::ask_again(this.downgrade(), window, cx))
                    .ok();
            }
            cx.update(save_ended);
        })
        .detach();
    }

    /// Asks what to do about properties that couldn't be saved (`DynamicDialogFactory.GetFor_PropertySaveErrorDialog`).
    fn ask_again(this: WeakEntity<Self>, window: &mut Window, cx: &mut App) {
        let leaving = this.clone();
        dialogs::choose(
            window,
            cx,
            t!("Error"),
            t!("There was a problem saving some properties."),
            vec![
                Choice::leave("fg-properties-stay", t!("Cancel")),
                Choice::new("fg-properties-leave", t!("Close anyway"), move |window, cx| {
                    leaving.update(cx, |this, cx| this.leave(window, cx)).ok();
                }),
            ],
            Choice::new("fg-properties-retry", t!("Retry"), move |window, cx| {
                this.update(cx, |this, cx| this.save_now(window, cx)).ok();
            }),
            Question::Plain,
        );
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let pressed = &event.keystroke;
        if pressed.key == "escape" && !pressed.modifiers.modified() {
            cx.stop_propagation();
            self.leave(window, cx);
        } else if pressed.key == "s" && pressed.modifiers == Modifiers::secondary_key(cx) {
            cx.stop_propagation();
            self.save(window, cx);
        } else if self.below(cx).is_some()
            && ((pressed.key == "left" && pressed.modifiers == Modifiers::alt())
                || (pressed.key == "backspace" && !pressed.modifiers.modified()))
        {
            cx.stop_propagation();
            self.back(cx);
        }
    }

    /// The page that is shown, if it is one that lies below another.
    fn below(&self, cx: &App) -> Option<&Rc<dyn AnyPage>> {
        let (_, page) = self.pages.iter().find(|(page, _)| *page == self.shown)?;
        page.is_below(cx).then_some(page)
    }

    /// Goes to the page above the one that is shown.
    fn back(&mut self, cx: &mut Context<Self>) {
        if let Some(page) = self.below(cx).cloned() {
            page.back(cx);
            cx.notify();
        }
    }

    fn title(&self, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let t = theme::tokens(cx);
        let (over, on) = (t.destructive, t.destructive_foreground);
        let back = self.below(cx).is_some().then(|| {
            div().flex_none().pt(px(4.)).px(px(4.)).child(
                Button::new("fg-properties-back")
                    .ghost()
                    .w(px(40.))
                    .h(px(32.))
                    .icon(back_icon())
                    .accessibility_label(t!("Back"))
                    .tooltip(t!("Back"))
                    .on_click(cx.listener(|this, _, _, cx| this.back(cx))),
            )
        });
        row()
            .h(TITLE)
            .flex_none()
            .children(back)
            .child(
                row_start()
                    .id("fg-properties-title")
                    .role(Role::Heading)
                    .aria_label(t!("Properties"))
                    .test_support()
                    .window_control_area(WindowControlArea::Drag)
                    .flex_1()
                    .h_full()
                    .px(px(16.))
                    .text_size(size::XS)
                    .text_color(p.text)
                    .child(t!("Properties")),
            )
            .child(
                row()
                    .id("fg-properties-close")
                    .role(Role::Button)
                    .aria_label(t!("Close"))
                    .test_support()
                    .window_control_area(WindowControlArea::Close)
                    .w(CLOSE)
                    .h_full()
                    .justify_center()
                    .text_color(p.text)
                    .hover(move |style| style.bg(over).text_color(on))
                    .child(icon(IconName::X).size(px(14.))),
            )
            .into_any_element()
    }

    /// A page at the start of the window.
    fn item(&self, page: Page, changed: bool, narrow: bool, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let (key, sign, name) = signs(page);
        let shown = self.shown == page;
        let (hover, ring) = (p.subtle_secondary, p.accent);
        // The dot says it to who sees it.
        let said = if changed {
            t!("{page}, not saved yet", page = name)
        } else {
            name.clone()
        };
        let tip = name.clone();
        row_start()
            .id(id_of("fg-properties-page", key))
            .role(Role::Tab)
            .aria_label(said)
            .aria_selected(shown)
            .tab_index(0)
            .test_support()
            .relative()
            .h(ITEM)
            .gap(px(12.))
            .px(px(12.))
            .rounded(px(4.))
            .border_1()
            .border_color(transparent_black())
            .text_size(size::SM)
            .text_color(p.text)
            .when(shown, |item| item.bg(p.control))
            .hover(move |style| style.bg(hover))
            .focus_visible(move |style| style.border_color(ring))
            .child(icon(sign).size(px(16.)).flex_none())
            .when(!narrow, |item| {
                item.child(div().flex_1().min_w_0().text_start().truncate().child(name))
            })
            .when(narrow, |item| {
                item.tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
            })
            .when(changed, |item| {
                item.child(div().size(px(6.)).flex_none().rounded_full().bg(p.accent))
            })
            .when(shown, |item| {
                let pill = div()
                    .absolute()
                    .top((ITEM - PILL) / 2.)
                    .h(PILL)
                    .w(px(3.))
                    .rounded_full()
                    .bg(p.accent);
                item.child(if glint_kit::i18n::is_rtl() {
                    pill.right_0()
                } else {
                    pill.left_0()
                })
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.shown = page;
                cx.notify();
            }))
            .into_any_element()
    }

    /// The pages, whose arrow keys go from one to the next.
    fn side(&self, narrow: bool, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let items: Vec<AnyElement> = self
            .pages
            .iter()
            .map(|(page, view)| self.item(*page, view.is_changed(cx), narrow, p, cx))
            .collect();
        col()
            .id("fg-properties-pages")
            .role(Role::TabList)
            .aria_label(t!("Pages"))
            .test_support()
            .w(if narrow { SIDE_NARROW } else { SIDE })
            .flex_none()
            .h_full()
            .p(px(8.))
            .gap(px(4.))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                let at = this.pages.iter().position(|(page, _)| *page == this.shown).unwrap_or(0);
                let to = match event.keystroke.key.as_str() {
                    "up" => at.saturating_sub(1),
                    "down" => at + 1,
                    _ => return,
                };
                cx.stop_propagation();
                if let Some((page, _)) = this.pages.get(to) {
                    this.shown = *page;
                    cx.notify();
                }
            }))
            .children(items)
            .into_any_element()
    }

    /// What couldn't be saved, over the buttons.
    fn failed(&self, cx: &App) -> Option<AnyElement> {
        let t = theme::tokens(cx);
        (!self.failures.is_empty()).then(|| {
            col()
                .id("fg-properties-failures")
                .role(Role::Alert)
                .aria_label(t!("Not everything could be saved"))
                .test_support()
                .flex_none()
                .max_h(px(120.))
                .overflow_y_scroll()
                .px(px(12.))
                .py(px(8.))
                .gap(px(4.))
                .text_size(size::XS)
                .text_start()
                .text_color(t.destructive)
                .children(self.failures.iter().take(TOLD).enumerate().map(|(at, failure)| {
                    let said = SharedString::from(format!("{}: {}", failure.what, failure.reason));
                    div()
                        .id(("fg-properties-failure", at))
                        .role(Role::Label)
                        .aria_label(said.clone())
                        .test_support()
                        .child(said)
                }))
                .when(self.failures.len() > TOLD, |list| {
                    let more = t!("and {n} more", n = format_count(self.failures.len() - TOLD));
                    list.child(
                        div()
                            .id("fg-properties-more-failures")
                            .role(Role::Label)
                            .aria_label(more.clone())
                            .test_support()
                            .child(more),
                    )
                })
                .into_any_element()
        })
    }

    fn foot(&self, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let windows = match &self.subject {
            Subject::Items(paths) => paths.first().cloned(),
            Subject::Drive(root) => Some(root.clone()),
        };
        let host = self.host.clone();
        row_start()
            .h(FOOT)
            .flex_none()
            .px(px(12.))
            .gap(px(12.))
            .border_t_1()
            .border_color(p.card_stroke)
            .bg(p.card_secondary)
            .child(
                Button::new("fg-properties-windows")
                    .ghost()
                    .label(t!("Windows' properties"))
                    .on_click(move |_, window, cx| {
                        if let Some(path) = &windows {
                            host.windows_dialog(path, window, cx);
                        }
                    }),
            )
            .child(div().flex_1())
            .child(
                Button::new("fg-properties-save")
                    .primary()
                    .w(BUTTON)
                    .label(t!("Save"))
                    .loading(self.saving)
                    .disabled(self.saving || !self.is_changed(cx))
                    .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
            )
            .child(
                Button::new("fg-properties-cancel")
                    .w(BUTTON)
                    .label(t!("Cancel"))
                    .on_click(cx.listener(|this, _, window, cx| this.leave(window, cx))),
            )
            .into_any_element()
    }
}

/// A page's word, its picture and its name.
fn signs(page: Page) -> (&'static str, IconName, SharedString) {
    match page {
        Page::General => ("general", IconName::Info, t!("General")),
        Page::Signatures => ("signatures", IconName::Signature, t!("Signatures")),
        Page::Streams => ("streams", IconName::Layers, t!("Data streams")),
        Page::Security => ("security", IconName::Shield, t!("Security")),
        Page::Hashes => ("hashes", IconName::Hash, t!("Hashes")),
        Page::Shortcut => ("shortcut", IconName::ExternalLink, t!("Shortcut")),
        Page::Library => ("library", IconName::Library, t!("Library")),
        Page::Details => ("details", IconName::List, t!("Details")),
        Page::Customization => ("customization", IconName::Palette, t!("Customization")),
        Page::Compatibility => ("compatibility", IconName::AppWindow, t!("Compatibility")),
    }
}

/// Reads what `subject` is. An item that isn't there any more is left out where there are others.
fn read(subject: &Subject) -> Read {
    let paths = match subject {
        Subject::Items(paths) => paths,
        Subject::Drive(root) => {
            return match drive(root) {
                Ok(about) => Read::Drive(about),
                Err(error) => Read::Nothing(format!("{}: {}", root.display(), reason(&error))),
            };
        }
    };
    let mut found = Vec::with_capacity(paths.len());
    let mut why = String::new();
    for path in paths {
        match about(path) {
            Ok(item) => found.push(item),
            Err(error) => {
                why = format!("{}: {}", path.display(), reason(&error));
            }
        }
    }
    let Some(first) = found.first() else {
        return Read::Nothing(why);
    };
    Read::Items(Found {
        entry: core_bridge::entry_at(&first.path),
        about: found.into(),
    })
}

impl Render for PropertiesWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if (self.drive.is_some() || self.general.read(cx).is_ready())
            && let Some(asked) = self.asked.take()
        {
            window.on_next_frame(move |_, _| perf::note("properties shown", perf::ms(asked)));
        }
        let p = palette(cx);
        let narrow = window.viewport_size().width < NARROW;
        let shown = self
            .pages
            .iter()
            .find(|(page, _)| *page == self.shown)
            .map(|(_, page)| page.view());
        let rtl = glint_kit::i18n::is_rtl();
        col()
            .id("fg-properties")
            .role(Role::Group)
            .aria_label(t!("Properties"))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .on_mouse_up(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|this, _, _, cx| this.back(cx)),
            )
            .relative()
            .size_full()
            .bg(theme::window_fill(cx))
            .text_color(p.text)
            .child(div().absolute().inset_0().bg(p.window))
            .child(self.title(&p, cx))
            .child(
                row_start()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .child(self.side(narrow, &p, cx))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .bg(p.file_area)
                            .border_t_1()
                            .border_color(p.card_stroke)
                            .map(|card| {
                                if rtl {
                                    card.rounded_tr(px(8.)).border_r_1()
                                } else {
                                    card.rounded_tl(px(8.)).border_l_1()
                                }
                            })
                            .child(div().flex_1().min_h_0().children(shown))
                            .children(self.failed(cx))
                            .child(self.foot(&p, cx)),
                    ),
            )
    }
}
