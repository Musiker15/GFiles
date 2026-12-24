//! The end of the status line in a repository (`UserControls/StatusBar.xaml:145-340`): what goes to the server and what
//! comes from there, and the branch, each with its menu. While Git does something, that is said there instead.

use super::hub::{self, Hub, Running, Shown, hub, off_the_window};
use super::{Act, ask_to_delete, check_out, do_it, editors, new_branch, underway};
use fg_git::{Branch, Repo};
use fg_theme::{FilesPalette, palette};
use fg_views::choices::choices;
use fg_views::hop;
use fg_views::settings::editor;
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_model::format::plural;
use glint_views::components::menus::{Entry, MenuViewEvent, Node, OpenMenu, Opens};
use gpui_kit::component::tooltip::Tooltip;
use std::path::PathBuf;

const HEIGHT: Pixels = px(24.);
const SIGN: Pixels = px(16.);
/// More of a branch's name would push out what else the line says.
const MOST_NAME: Pixels = px(220.);

/// What a row of the menus stands for.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Wish {
    Do(Act),
    Go(Branch),
    New,
    Delete(String),
}

/// The part of the status line of one pane.
pub(crate) struct GitLine {
    /// The folder of the pane.
    folder: PathBuf,
    menu: Option<OpenMenu>,
    /// Asks for the branches.
    asking: Option<Task<()>>,
    _hub: Subscription,
}

impl GitLine {
    pub(crate) fn new(cx: &mut Context<Self>) -> Self {
        let hub = hub(cx);
        Self {
            folder: PathBuf::new(),
            menu: None,
            asking: None,
            _hub: cx.observe(&hub, |_, _, cx| cx.notify()),
        }
    }

    /// Goes with `folder` from now on.
    pub(crate) fn follow(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        if self.folder != folder {
            self.folder = folder;
            (self.menu, self.asking) = (None, None);
            cx.notify();
        }
    }

    fn shown<'a>(&self, cx: &'a App) -> Option<&'a Shown> {
        hub::there_is(cx)?.of(&self.folder)
    }

    fn show(
        &mut self,
        rows: Vec<Node>,
        name: SharedString,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu = Some(OpenMenu::open(rows, name, at, Opens::Up, window, cx, Self::heard));
        cx.notify();
    }

    fn heard(&mut self, event: MenuViewEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        cx.notify();
        let MenuViewEvent::Chose(run) = event else { return };
        let Some(wish) = run.picked::<Wish>().cloned() else {
            return;
        };
        let Some((repo, from)) = self.shown(cx).map(|shown| (shown.look.repo.clone(), shown.name())) else {
            return;
        };
        match wish {
            Wish::Do(act) => do_it(repo, act, window, cx),
            Wish::Go(branch) => check_out(repo, from, branch, window, cx),
            Wish::New => new_branch::open(repo, from, window, cx),
            Wish::Delete(name) => ask_to_delete(repo, name, window, cx),
        }
    }

    fn open_actions(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let row = |label: SharedString, icon: IconName, act: Act| Entry::pick(label, icon, Wish::Do(act)).node();
        let rows = vec![
            row(t!("Fetch"), IconName::RefreshCw, Act::Fetch),
            row(t!("Pull"), IconName::ArrowDown, Act::Pull),
            row(t!("Push"), IconName::ArrowUp, Act::Push),
            row(t!("Sync"), IconName::ArrowUpDown, Act::Sync),
        ];
        self.show(rows, t!("Git"), at, window, cx);
    }

    /// Asks for the branches and shows them.
    fn open_branches(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(repo) = self.shown(cx).map(|shown| shown.look.repo.clone()) else {
            return;
        };
        let backend = hub(cx).read(cx).backend();
        let of: Repo = repo.clone();
        let asking = off_the_window(move || backend.branches(&of), cx);
        self.asking = Some(cx.spawn_in(window, async move |this, cx| {
            let found = asking.await;
            this.update_in(cx, |this, window, cx| {
                this.asking = None;
                match found {
                    Some(Ok(branches)) => this.show(rows_of(branches), t!("Manage branches"), at, window, cx),
                    Some(Err(error)) => super::tell(&t!("Manage branches"), &error, window, cx),
                    None => {}
                }
            })
            .ok();
        }));
    }

    fn button(id: &'static str, sign: IconName, label: SharedString, p: &FilesPalette) -> Stateful<Div> {
        let (hover, held, ring) = (p.subtle_secondary, p.subtle_tertiary, p.accent);
        row_start()
            .relative()
            .id(id)
            .role(Role::Button)
            .aria_label(label.clone())
            .tab_index(0)
            .flex_none()
            .h(HEIGHT)
            .px(px(8.))
            .gap(px(8.))
            .rounded(px(4.))
            .border_1()
            .border_color(transparent_black())
            .hover(move |style| style.bg(hover))
            .active(move |style| style.bg(held))
            .focus_visible(move |style| style.border_color(ring))
            .child(icon(sign).size(SIGN).flex_none())
            .child(div().max_w(MOST_NAME).truncate().child(label))
    }

    fn divider(p: &FilesPalette) -> Div {
        div().flex_none().w(px(1.)).h(px(18.)).bg(p.divider)
    }

    /// What Git does now, how far it is, and the way to end it.
    fn busy(running: &Running, p: &FilesPalette) -> AnyElement {
        let says = match &running.progress {
            // For translators: what Git does, then its own word for the step and how far that is.
            Some(progress) => t!(
                "{what}: {step}, {percent} %",
                what = running.name,
                step = progress.step,
                percent = progress.percent
            ),
            None => t!("{what}…", what = running.name),
        };
        let stop = running.clone();
        row_start()
            .gap(px(4.))
            .child(
                div()
                    .id("fg-git-busy")
                    .role(Role::Status)
                    .aria_label(says.clone())
                    .test_support()
                    .child(says),
            )
            .children(running.stops.then(|| {
                let button = Self::button("fg-git-stop", IconName::X, t!("Cancel"), p);
                hop::pressed(button, t!("Cancel"), move |_, _, _| stop.stop()).test_support()
            }))
            .into_any_element()
    }
}

/// The rows of the menu with `branches`: those of this PC, those of servers behind a row of their own, a new one, and
/// those that can be deleted.
fn rows_of(branches: Vec<Branch>) -> Vec<Node> {
    let go = |branch: &Branch| {
        let away = away(branch);
        let label = if away.is_empty() {
            branch.name.clone()
        } else {
            format!("{}  {away}", branch.name)
        };
        Entry::pick(label.into(), IconName::GitBranch, Wish::Go(branch.clone()))
            .checked(branch.current)
            .disabled(branch.current)
            .node()
    };
    let delete = |branch: &Branch| {
        Entry::pick(
            branch.name.clone().into(),
            IconName::Trash,
            Wish::Delete(branch.name.clone()),
        )
        .danger(true)
        .node()
    };
    let (servers, here): (Vec<Branch>, Vec<Branch>) = branches.into_iter().partition(|branch| branch.remote);
    let others: Vec<Node> = here.iter().filter(|branch| !branch.current).map(delete).collect();
    let mut rows = vec![Node::Heading(t!("Local"))];
    rows.extend(here.iter().map(go));
    rows.push(Node::Separator);
    rows.push(Entry::pick(t!("Create branch…"), IconName::Plus, Wish::New).node());
    let below = |label: SharedString, icon: IconName, items: Vec<Node>| Node::Menu {
        label,
        icon: Some(icon),
        disabled: items.is_empty(),
        items,
    };
    rows.push(below(t!("Remote"), IconName::Cloud, servers.iter().map(go).collect()));
    rows.push(below(t!("Delete branch"), IconName::Trash, others));
    rows
}

/// How far `branch` is from the server's: "↑2 ↓1".
fn away(branch: &Branch) -> String {
    let part = |sign: &str, count: u32| (count > 0).then(|| format!("{sign}{count}"));
    let parts = [part("↑", branch.ahead), part("↓", branch.behind)];
    parts.into_iter().flatten().collect::<Vec<_>>().join(" ")
}

impl Render for GitLine {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let line = row_start()
            .gap(px(4.))
            .children(self.menu.as_ref().map(OpenMenu::layer));
        let shown = self.shown(cx).cloned();
        // What is done with the repository, or makes one in this folder.
        let here = |running: &&Running| {
            let of_it = shown.as_ref().is_some_and(|shown| shown.look.repo.root == running.root);
            of_it || running.root == self.folder || running.root.parent() == Some(&self.folder)
        };
        if let Some(running) = hub::there_is(cx).and_then(Hub::running).filter(here) {
            return line.child(Self::divider(&p)).child(Self::busy(running, &p));
        }
        let editor = editor(cx).filter(|_| shown.is_some() || choices(cx).editor_everywhere);
        let open = editor.map(|(_, name)| {
            // The folder of the repository is what one works on, wherever in it one is.
            let folder = shown
                .as_ref()
                .map_or(&self.folder, |shown| &shown.look.repo.root)
                .clone();
            let name = t!("Open in {app}", app = name);
            let button = Self::button("fg-git-editor", IconName::Code, name.clone(), &p);
            let open = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                editors::open(folder.clone(), window, cx);
            };
            hop::pressed(button, name, open).test_support()
        });
        let Some(shown) = shown else {
            let line = line.when(open.is_some(), |line| line.child(Self::divider(&p)));
            return line.children(open);
        };
        let line = line.child(Self::divider(&p));
        let counts = shown
            .branch
            .as_ref()
            .filter(|branch| branch.upstream.is_some())
            .map(|branch| {
                let (out, new) = (
                    plural(branch.ahead as usize, "commit"),
                    plural(branch.behind as usize, "commit"),
                );
                let whole = t!("To send: {out}. To get: {new}.", out = out, new = new);
                (
                    SharedString::from(format!("{} / {}", branch.ahead, branch.behind)),
                    whole,
                )
            });
        let (short, whole) = counts.unwrap_or_else(|| (t!("Git"), t!("This branch isn't on a server.")));
        let at_top = |event: &ClickEvent| event.position() - point(px(0.), px(12.));
        let name = shown.name();
        let branch = shown.look.underway.map_or_else(
            || name.clone(),
            |what| t!("{branch} ({what})", branch = name.clone(), what = underway(what)),
        );
        let actions = Self::button("fg-git-actions", IconName::GitCompareArrows, short.clone(), &p)
            .aria_description(whole.clone())
            .tooltip(move |window, cx| Tooltip::new(whole.clone()).build(window, cx));
        let actions = hop::pressed(
            actions,
            short,
            cx.listener(move |this, event, window, cx| this.open_actions(at_top(event), window, cx)),
        );
        let branches = Self::button("fg-git-branch", IconName::GitBranch, branch.clone(), &p)
            .aria_description(t!("Manage branches"))
            .tooltip(|window, cx| Tooltip::new(t!("Manage branches")).build(window, cx));
        let branches = hop::pressed(
            branches,
            branch,
            cx.listener(move |this, event, window, cx| this.open_branches(at_top(event), window, cx)),
        );
        line.child(actions.test_support())
            .child(Self::divider(&p))
            .child(branches.test_support())
            .when(open.is_some(), |line| line.child(Self::divider(&p)))
            .children(open)
    }
}
