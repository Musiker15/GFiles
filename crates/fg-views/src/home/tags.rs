//! The part of the home page for the tags: a card for each, with the files that have it (`FileTagsWidget.xaml`).

use super::{GAP, HomeEvent, HomePage, Part, RADIUS, SMALL, TEXT};
use crate::hop;
use crate::sidebar::{find_marked, id_of, left_out};
use crate::sources::{can_open, opens_all};
use fg_theme::FilesPalette;
use glint_explorer::state;
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_model::marks::Label;

/// How many of the files with a tag are listed.
const MOST: usize = 8;
/// The least width of a card.
const CARD_LEAST: f32 = 220.;

/// What the page looks for: the search of each tag, whether hidden files are found too, and the folders left out.
pub(super) type LookedFor = (Vec<String>, bool, Vec<String>);

impl HomePage {
    /// Looks for the files of each tag, unless that is done or under way. Asked as the page is drawn, so nothing is
    /// looked for on a page that nobody sees; while the part is folded or not shown, a search that runs is ended.
    pub(super) fn follow_tags(&mut self, cx: &mut Context<Self>) {
        let wanted = (Part::Tags.is_shown(cx) && Part::Tags.is_open(cx)).then(|| {
            let settings = state::settings(cx);
            let queries = settings.labels.iter().map(|label| find_marked(label).query);
            (queries.collect::<Vec<_>>(), settings.show_hidden, left_out(settings))
        });
        if wanted == self.looked_for {
            return;
        }
        self.looking = None;
        self.looked_for.clone_from(&wanted);
        let Some((queries, hidden, left_out)) = wanted else {
            return;
        };
        self.marked.retain(|query, _| queries.contains(query));
        let sources = self.sources.clone();
        self.looking = Some(cx.spawn(async move |this, cx| {
            for query in queries {
                let found = sources.marked(&query, MOST, hidden, left_out.clone()).await;
                let complete = found.complete;
                let kept = this.update(cx, |this, cx| {
                    this.marked.insert(query, found);
                    cx.notify();
                });
                // Without instant search the next answer would be the same.
                if kept.is_err() || !complete {
                    return;
                }
            }
        }));
    }

    pub(super) fn tags(&self, window: &Window, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let labels = &state::settings(cx).labels;
        let missing = self.marked.values().any(|found| !found.complete);
        if missing || self.marked.is_empty() {
            let chips = labels.iter().map(|label| Self::chip(label, p, cx).bg(p.control));
            return col()
                .gap(GAP)
                .child(row_start().flex_wrap().gap(GAP).children(chips))
                .children(missing.then(|| Self::whats_missing(p, cx)))
                .into_any_element();
        }
        div()
            .grid()
            .grid_cols(Self::columns(CARD_LEAST, window, cx))
            .gap(GAP)
            .children(labels.iter().map(|label| self.card(label, p, cx)))
            .into_any_element()
    }

    /// A tag that searches for what has it.
    fn chip(label: &Label, p: &FilesPalette, cx: &Context<Self>) -> Div {
        let (hover, held) = (p.subtle_secondary, p.subtle_tertiary);
        let search = find_marked(label);
        let chip = row_start()
            .relative()
            .id(id_of("fg-home-label", &label.name))
            .role(Role::Button)
            .aria_label(label.name.clone())
            .tab_index(0)
            .hover(move |style| style.bg(hover))
            .active(move |style| style.bg(held))
            .focus_visible(move |style| style.bg(hover))
            .h(px(24.))
            .min_w_0()
            .px(px(8.))
            .gap(px(6.))
            .rounded(px(12.))
            .text_size(SMALL)
            .text_color(p.text)
            .child(div().flex_none().size(px(8.)).rounded_full().bg(rgb(label.color)))
            .child(div().min_w_0().truncate().child(label.name.clone()));
        let search = cx.listener(move |_, _, _, cx| cx.emit(HomeEvent::Search(search.clone())));
        div()
            .min_w_0()
            .rounded(px(12.))
            .child(hop::pressed(chip, label.name.clone(), search).test_support())
    }

    /// A tag with its files, the latest first.
    fn card(&self, label: &Label, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let found = self.marked.get(&find_marked(label).query);
        let entries = found.map_or(&[][..], |found| &found.entries);
        let lines = entries.iter().enumerate().filter(|(_, entry)| can_open(entry, cx));
        let lines = lines.map(|(at, entry)| {
            Self::line(
                id_of("fg-home-tagged", &format!("{}/{at}", label.name)),
                entry,
                false,
                p,
                cx,
            )
            .test_support()
        });
        let title = row_start()
            .p(px(4.))
            .gap(px(4.))
            .justify_between()
            .child(Self::chip(label, p, cx).font_weight(FontWeight::SEMIBOLD))
            .children((!entries.is_empty()).then(|| Self::all_of(label, p, cx)))
            .children((!entries.is_empty() && opens_all(cx)).then(|| Self::open_all(label, p, cx)));
        col()
            .id(id_of("fg-home-tag", &label.name))
            .role(Role::Group)
            .aria_label(label.name.clone())
            .test_support()
            .min_w_0()
            .rounded(RADIUS)
            .border_1()
            .border_color(p.card_stroke)
            .bg(p.control)
            .child(title)
            .when(!entries.is_empty(), |card| {
                card.child(col().p(px(4.)).border_t_1().border_color(p.card_stroke).children(lines))
            })
            .into_any_element()
    }

    /// The way to all the files of a tag.
    fn all_of(label: &Label, p: &FilesPalette, cx: &Context<Self>) -> impl IntoElement + use<> {
        let search = find_marked(label);
        Self::link(id_of("fg-home-label-all", &label.name), t!("Show all"), p)
            .aria_description(label.name.clone())
            .test_support()
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(HomeEvent::Search(search.clone()))))
    }

    /// Opens all the files of a tag.
    fn open_all(label: &Label, p: &FilesPalette, cx: &Context<Self>) -> impl IntoElement + use<> {
        let search = find_marked(label);
        Self::link(id_of("fg-home-label-open", &label.name), t!("Open all"), p)
            .aria_description(label.name.clone())
            .test_support()
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(HomeEvent::OpenAll(search.clone()))))
    }

    /// Why there are no files under the tags, and where that is changed.
    fn whats_missing(p: &FilesPalette, cx: &Context<Self>) -> impl IntoElement + use<> {
        row_start()
            .flex_wrap()
            .gap(GAP)
            .child(
                div()
                    .id("fg-home-tags-hint")
                    .test_support()
                    .text_size(TEXT)
                    .text_color(p.text_secondary)
                    .child(t!(
                        "The files under each tag come from instant search, which isn't ready."
                    )),
            )
            .child(
                Self::link("fg-home-tags-settings", t!("Set up instant search"), p)
                    .test_support()
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(HomeEvent::Settings(Some("instant-search"))))),
            )
    }

    /// A button that is only words.
    fn link(id: impl Into<ElementId>, words: SharedString, p: &FilesPalette) -> Stateful<Div> {
        let hover = p.subtle_secondary;
        row_start()
            .id(id)
            .role(Role::Button)
            .aria_label(words.clone())
            .tab_index(0)
            .flex_none()
            .h(px(24.))
            .px(px(8.))
            .rounded(RADIUS)
            .text_size(SMALL)
            .text_color(p.accent)
            .hover(move |style| style.bg(hover))
            .focus_visible(move |style| style.bg(hover))
            .child(words)
    }
}
