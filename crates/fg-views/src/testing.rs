//! A window with one of this crate's views on a fake disk, for the headless tests.

use glint_explorer::explorer::fake::FakeDisk;
use glint_explorer::explorer::{self, NavOptions};
use glint_kit::kit::prelude::{AppContext as _, ElementId, Entity, Render, Window};
use glint_model::location::Location;
use glint_views::testing;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{App, TestAppContext, VisualTestContext};

/// A window showing the view `build` makes, its explorer on `path` of `disk`, mirrored for right to left when `rtl`.
pub(crate) fn open<V: Render>(
    cx: &mut TestAppContext,
    disk: &FakeDisk,
    path: &str,
    rtl: bool,
    build: impl FnOnce(&mut Window, &mut gpui_kit::Context<V>) -> V + 'static,
) -> (VisualTestContext, Entity<V>) {
    cx.update(testing::init);
    // After the kit's start, which sets left to right whatever Windows speaks.
    testing::set_rtl(rtl);
    cx.update(|cx| explorer::init_with(cx, disk.source()));
    cx.update(fg_theme::init);
    // Lists behave as GFiles has them.
    cx.update(|cx| crate::choices::change(cx, |_| {}));
    let explorer = cx.update(|cx| explorer::explorer(cx));
    let task = explorer.update(cx, |e, cx| {
        e.navigate_task(Location::parse(path), NavOptions::default(), cx)
    });
    cx.foreground_executor().block_test(task);
    let (mut visual, view) = testing::open_window(cx, |window, cx: &mut App| cx.new(|cx| build(window, cx)));
    visual.update(|window, _| window.activate_window());
    frame(&mut visual);
    (visual, view)
}

/// Lets the explorer's work and a frame finish.
pub(crate) fn frame(visual: &mut VisualTestContext) {
    visual.run_until_parked();
    visual.update(TestWindowExt::render_frame);
}

/// Runs `act` on the explorer, then lets its work and a frame finish.
pub(crate) fn on_explorer(
    visual: &mut VisualTestContext,
    act: impl FnOnce(&mut explorer::Explorer, &mut gpui_kit::Context<explorer::Explorer>),
) {
    visual.update(|_, cx| explorer::explorer(cx).update(cx, act));
    frame(visual);
}

/// Whether the control with this id says it can't be used.
pub(crate) fn greyed(visual: &mut VisualTestContext, id: impl Into<ElementId>) -> bool {
    testing::by_id(visual, id).disabled() == Some(true)
}

/// A drive of the fake PC, 1000 GB with 400 GB free.
pub(crate) fn drive(path: &str, label: &str, kind: glint_core::fsx::DriveKind) -> glint_core::fsx::Drive {
    glint_core::fsx::Drive {
        path: path.into(),
        label: label.into(),
        kind,
        fs: "NTFS".into(),
        total: 1000 << 30,
        free: 400 << 30,
        usb: false,
        locked: false,
    }
}

/// Sources that answer from lists, or not at all until their gate opens.
#[derive(Default)]
pub(crate) struct FakeSources {
    pub(crate) disk: FakeDisk,
    pub(crate) pinned: std::rc::Rc<std::cell::RefCell<Vec<Location>>>,
    pub(crate) cloud: std::rc::Rc<std::cell::RefCell<Vec<crate::sources::CloudFolder>>>,
    /// Why `OneDrive` doesn't start. It does without one.
    pub(crate) no_one_drive: Option<String>,
    pub(crate) libraries: Vec<crate::sources::LibraryPlace>,
    pub(crate) recent: Vec<glint_model::entries::FileEntry>,
    /// The pinned folders and the recent files never come.
    pub(crate) silent: bool,
    /// What each search for a tag finds; one that isn't here finds nothing.
    pub(crate) marked: std::collections::HashMap<String, crate::sources::Marked>,
    /// Instant search doesn't run.
    pub(crate) no_index: bool,
    pub(crate) asked: Asked,
    /// What the looks through the network give, one after the other. One without a channel finds nothing.
    pub(crate) network: std::rc::Rc<std::cell::RefCell<std::collections::VecDeque<Looked>>>,
}

/// What a look through the network gives.
pub(crate) type Looked = async_channel::Receiver<Result<glint_win::shell::network::Device, String>>;

/// What a page asked its sources for, in order.
pub(crate) type Asked = std::rc::Rc<std::cell::RefCell<Vec<String>>>;

impl crate::sources::Sources for FakeSources {
    fn devices(&self) -> Looked {
        self.asked.borrow_mut().push("devices".into());
        let next = self.network.borrow_mut().pop_front();
        next.unwrap_or_else(|| async_channel::unbounded().1)
    }

    fn pin(&self, place: &Location, on: bool) -> explorer::Fut<Result<(), String>> {
        let text = place.text();
        self.asked
            .borrow_mut()
            .push(format!("{} {text}", if on { "pin" } else { "unpin" }));
        if text.contains("refused") {
            return Box::pin(std::future::ready(Err("no".into())));
        }
        let mut pinned = self.pinned.borrow_mut();
        pinned.retain(|one| one != place);
        if on {
            pinned.push(place.clone());
        }
        Box::pin(std::future::ready(Ok(())))
    }
    fn pinned(&self) -> explorer::Fut<Option<Vec<Location>>> {
        self.asked.borrow_mut().push("pinned".into());
        if self.silent {
            return Box::pin(std::future::pending());
        }
        Box::pin(std::future::ready(Some(self.pinned.borrow().clone())))
    }

    fn cloud(&self) -> explorer::Fut<Vec<crate::sources::CloudFolder>> {
        Box::pin(std::future::ready(self.cloud.borrow().clone()))
    }

    fn start_one_drive(&self, signed_in: bool) -> explorer::Fut<Result<(), String>> {
        self.asked.borrow_mut().push(format!("start OneDrive, {signed_in}"));
        let answer = self.no_one_drive.clone().map_or(Ok(()), Err);
        if answer.is_ok() {
            for folder in self
                .cloud
                .borrow_mut()
                .iter_mut()
                .filter(|folder| folder.path.is_some())
            {
                folder.off = false;
            }
        }
        Box::pin(std::future::ready(answer))
    }

    fn libraries(&self) -> explorer::Fut<Vec<crate::sources::LibraryPlace>> {
        self.asked.borrow_mut().push("libraries".into());
        Box::pin(std::future::ready(self.libraries.clone()))
    }

    fn folders(&self, location: &Location, hidden: bool) -> explorer::Fut<Option<Vec<(String, Location)>>> {
        crate::sources::folders_in(&*self.disk.source(), location, hidden)
    }

    fn recent(&self) -> explorer::Fut<Vec<glint_model::entries::FileEntry>> {
        self.asked.borrow_mut().push("recent".into());
        if self.silent {
            return Box::pin(std::future::pending());
        }
        let mut recent = self.recent.clone();
        let forgotten = self.disk.forgotten().concat();
        recent.retain(|entry| !forgotten.iter().any(|gone| std::path::Path::new(gone) == &*entry.path));
        if self.asked.borrow().iter().any(|asked| asked == "clear") {
            recent.clear();
        }
        Box::pin(std::future::ready(recent))
    }

    fn clear_recent(&self) -> explorer::Fut<Result<(), String>> {
        self.asked.borrow_mut().push("clear".into());
        Box::pin(std::future::ready(Ok(())))
    }

    fn marked(&self, query: &str, _: usize, _: bool, exclude: Vec<String>) -> explorer::Fut<crate::sources::Marked> {
        self.asked.borrow_mut().push(query.to_string());
        self.asked.borrow_mut().push(format!("without {}", exclude.join(", ")));
        let mut found = self.marked.get(query).cloned().unwrap_or_default();
        found.complete = !self.no_index;
        Box::pin(std::future::ready(found))
    }
}

/// Chooses the row `name` of the menu that is open, by typing it. A row with a menu of its own opens that.
pub(crate) fn choose(visual: &mut VisualTestContext, name: &str) {
    for letter in name.chars() {
        visual.update(|window, cx| TestWindowExt::input(window, &letter.to_string(), cx));
    }
    frame(visual);
    testing::press(visual, "enter");
    frame(visual);
}
