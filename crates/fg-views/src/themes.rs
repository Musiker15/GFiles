//! Themes: what the colors are called, the dialog that makes one, and the files that carry them from one PC to another.

use crate::choices::{self, Coloring, Material, Theme, choices};
use fg_import::{Area, BIGGEST_FILE, Colors, NoTheme, PRESETS, color, theme_name, written};
use fg_theme::{hard_to_read, set_colors};
use glint_explorer::core_bridge;
use glint_explorer::platform::pickers::{self, Filter, Options};
use glint_kit::kit::prelude::*;
use glint_kit::{i18n, t, theme};
use glint_views::dialogs::{self, cancel_button, main_action};
use std::fmt::Write as _;
use std::io::Read as _;
use std::path::{Path, PathBuf};

const WIDTH: Pixels = px(620.);
/// How wide the box for a color is.
const BOX: Pixels = px(170.);
/// What a theme's file ends in.
const EXTENSION: &str = "gfiles-theme";

/// What a material is called.
#[must_use]
pub fn material_name(material: Material) -> SharedString {
    match material {
        Material::MicaAlt => t!("Mica Alt"),
        Material::Mica => t!("Mica"),
        Material::Acrylic => t!("Acrylic"),
        Material::ThinAcrylic => t!("Thin acrylic"),
    }
}

/// What the preset color with this word is called.
#[must_use]
pub fn preset_name(word: &str) -> Option<SharedString> {
    let preset = PRESETS.iter().find(|(one, ..)| *one == word)?;
    Some(i18n::translate(preset.1))
}

/// What a part of the window is called.
fn area_name(area: Area) -> SharedString {
    match area {
        Area::Window => t!("Window"),
        Area::AddressBar => t!("Address bar and the tab in front"),
        Area::Toolbar => t!("Toolbar"),
        Area::Sidebar => t!("Sidebar"),
        Area::Files => t!("Files"),
        Area::OtherFiles => t!("Files in the other panes"),
        Area::InfoPane => t!("Info pane and Shelf"),
    }
}

/// `name`, or with a number after it where a theme in `themes` has it already.
fn free_name(name: &str, themes: &[Theme]) -> String {
    let taken = |name: &str| themes.iter().any(|theme| theme.name == name);
    let name = if name.is_empty() {
        t!("My theme").to_string()
    } else {
        name.to_string()
    };
    if !taken(&name) {
        return name;
    }
    let numbered = (2..).map(|number| {
        let mut numbered = name.clone();
        // Writing to a text never fails.
        write!(numbered, " {number}").ok();
        numbered
    });
    numbered.into_iter().find(|name| !taken(name)).unwrap_or(name)
}

/// The person's theme that the window has, by its number.
pub(crate) fn chosen(cx: &App) -> Option<usize> {
    let choices = choices(cx);
    let Coloring::Own(name) = &choices.coloring else {
        return None;
    };
    choices.themes.iter().position(|theme| theme.name == *name)
}

/// Adds `theme`, with a name of its own, or puts it in place of number `at`. The window has it from now on.
fn keep(at: Option<usize>, mut theme: Theme, cx: &mut App) {
    choices::change(cx, |choices| {
        let place = at.filter(|at| *at < choices.themes.len());
        let mut others = choices.themes.clone();
        if let Some(at) = place {
            others.remove(at);
        }
        theme.name = free_name(&theme.name, &others);
        choices.coloring = Coloring::Own(theme.name.clone());
        match place {
            Some(at) => choices.themes[at] = theme,
            None => choices.themes.push(theme),
        }
    });
}

/// Takes the theme the window has away. The window has its usual colors then.
pub(crate) fn remove(cx: &mut App) {
    let Some(at) = chosen(cx) else { return };
    choices::change(cx, |choices| {
        choices.themes.remove(at);
        choices.coloring = Coloring::Usual;
    });
}

/// Why a file wasn't taken in.
#[derive(Debug)]
enum Refused {
    Unreadable(std::io::Error),
    TooBig,
    Theme(NoTheme),
}

impl Refused {
    fn words(&self) -> SharedString {
        match self {
            Self::Unreadable(error) => error.to_string().into(),
            Self::TooBig | Self::Theme(NoTheme::Other) => {
                t!("This file is no theme of {app}", app = glint_model::i18n::app_name())
            }
            Self::Theme(NoTheme::Empty) => t!("There are no colors in it"),
        }
    }
}

/// The theme in the file at `path`. One without a name is called like its file.
///
/// # Errors
///
/// When it can't be read, or is no theme.
fn read(path: &Path) -> Result<Theme, Refused> {
    let mut bytes = Vec::new();
    let file = std::fs::File::open(path).map_err(Refused::Unreadable)?;
    file.take(BIGGEST_FILE + 1)
        .read_to_end(&mut bytes)
        .map_err(Refused::Unreadable)?;
    if bytes.len() as u64 > BIGGEST_FILE {
        return Err(Refused::TooBig);
    }
    let mut theme = Theme::read_file(&bytes).map_err(Refused::Theme)?;
    if theme.name.is_empty() {
        theme.name = path
            .file_stem()
            .and_then(|name| name.to_str())
            .map(theme_name)
            .unwrap_or_default();
    }
    Ok(theme)
}

fn files() -> Filter {
    Filter::new(t!("Themes"), &[EXTENSION, "json"])
}

/// Asks for a theme's file and takes it in.
pub(crate) fn take_in(window: &mut Window, cx: &mut App) {
    let options = Options::new()
        .title(t!("Take in a theme"))
        .filter(files())
        .owner(core_bridge::hwnd_of(window));
    let picked = pickers::open_file(options);
    window
        .spawn(cx, async move |cx| {
            let Some(path) = pickers::chosen(picked, cx).await else {
                return;
            };
            let read = cx.background_spawn(async move { read(Path::new(&path)) }).await;
            cx.update(|window, cx| match read {
                Ok(theme) => keep(None, theme, cx),
                Err(refused) => {
                    let failed = Notification::error(refused.words()).title(t!("Couldn't take in the theme"));
                    window.push_notification(failed, cx);
                }
            })
            .ok();
        })
        .detach();
}

/// Asks where the theme the window has is to be saved, and saves it.
pub(crate) fn save_as_file(window: &mut Window, cx: &mut App) {
    let Some(theme) = chosen(cx).and_then(|at| choices(cx).themes.get(at).cloned()) else {
        return;
    };
    // What a name of a file can't have in it.
    let name: String = theme
        .name
        .chars()
        .map(|c| if r#"\/:*?"<>|"#.contains(c) { '-' } else { c })
        .collect();
    let options = Options::new()
        .title(t!("Save the theme as a file"))
        .filter(files())
        .owner(core_bridge::hwnd_of(window));
    let picked = pickers::save_file(options, &format!("{name}.{EXTENSION}"));
    window
        .spawn(cx, async move |cx| {
            let Some(path) = pickers::chosen(picked, cx).await else {
                return;
            };
            let saving = async move { std::fs::write(PathBuf::from(path), theme.file()) };
            if let Err(error) = cx.background_spawn(saving).await {
                cx.update(|window, cx| {
                    let failed = Notification::error(error.to_string()).title(t!("Couldn't save the theme"));
                    window.push_notification(failed, cx);
                })
                .ok();
            }
        })
        .detach();
}

/// The dialog that makes a theme, or changes one. The window has its colors as they are typed.
pub(crate) struct ThemeDialog {
    at: Option<usize>,
    name: Entity<InputState>,
    /// The boxes of each part, for a light window and for a dark one.
    boxes: Vec<(Area, [Entity<InputState>; 2])>,
    _typed: Vec<Subscription>,
}

/// Opens the dialog for theme number `at`, or for a new one that begins with what the window has.
pub(crate) fn open(at: Option<usize>, window: &mut Window, cx: &mut App) -> Entity<ThemeDialog> {
    let view = cx.new(|cx| ThemeDialog::new(at, window, cx));
    // However it is left, the window has what is chosen again.
    cx.observe_release(&view, |_, cx| choices::change(cx, |_| {})).detach();
    let title = if at.is_some() {
        t!("Change theme")
    } else {
        t!("New theme")
    };
    dialogs::show(window, cx, title, WIDTH, view.clone());
    let name = view.read(cx).name.clone();
    name.update(cx, |name, cx| name.focus(window, cx));
    view
}

impl ThemeDialog {
    fn new(at: Option<usize>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let now = choices(cx);
        let was = match at.and_then(|at| now.themes.get(at)) {
            Some(theme) => theme.clone(),
            None => Theme {
                name: free_name("", &now.themes),
                ..now.coloring.theme(&now.themes)
            },
        };
        let mut typed = Vec::new();
        let mut input = |text: String, hint: SharedString, cx: &mut Context<Self>| {
            let input = cx.new(|cx| InputState::new(window, cx).placeholder(hint).default_value(text));
            typed.push(cx.subscribe_in(&input, window, Self::on_typed));
            input
        };
        let name = input(was.name.clone(), SharedString::default(), cx);
        let boxes = Area::ALL
            .into_iter()
            .map(|area| {
                let text = |colors: Colors| colors.get(area).map(written).unwrap_or_default();
                let pair = [was.light, was.dark].map(|colors| input(text(colors), t!("Usual"), cx));
                (area, pair)
            })
            .collect();
        Self {
            at,
            name,
            boxes,
            _typed: typed,
        }
    }

    fn on_typed(&mut self, _: &Entity<InputState>, event: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            InputEvent::Change => self.show(cx),
            InputEvent::PressEnter { .. } => self.save(window, cx),
            _ => {}
        }
    }

    /// Gives the window what is typed so far.
    fn show(&self, cx: &mut Context<Self>) {
        let theme = self.theme(cx);
        set_colors(cx, theme.light, theme.dark);
        cx.notify();
    }

    /// What is typed so far. A box with something else than a color counts as empty.
    fn theme(&self, cx: &App) -> Theme {
        let mut theme = Theme {
            name: theme_name(&self.name.read(cx).value()),
            ..Theme::default()
        };
        for (area, [light, dark]) in &self.boxes {
            theme.light.set(*area, color(&light.read(cx).value()));
            theme.dark.set(*area, color(&dark.read(cx).value()));
        }
        theme
    }

    /// Whether a box has something in it that is no color.
    fn is_wrong(input: &Entity<InputState>, cx: &App) -> bool {
        let text = input.read(cx).value();
        !text.trim().is_empty() && color(&text).is_none()
    }

    fn can_save(&self, cx: &App) -> bool {
        let theme = self.theme(cx);
        let wrong = self
            .boxes
            .iter()
            .flat_map(|(_, pair)| pair)
            .any(|input| Self::is_wrong(input, cx));
        !wrong && !theme.name.is_empty() && (!theme.light.is_empty() || !theme.dark.is_empty())
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.can_save(cx) {
            keep(self.at, self.theme(cx), cx);
            window.close_dialog(cx);
        }
    }

    fn color_box(input: &Entity<InputState>, label: SharedString, cx: &App) -> Div {
        let tokens = theme::tokens(cx);
        let color = color(&input.read(cx).value());
        let wrong = Self::is_wrong(input, cx);
        row_start()
            .w(BOX)
            .gap(px(6.))
            .child(
                div()
                    .flex_none()
                    .size(px(20.))
                    .rounded(px(4.))
                    .border_1()
                    .border_color(tokens.border)
                    .when_some(color, |swatch, color| swatch.bg(fg_theme::argb(color))),
            )
            .child(
                div()
                    .flex_1()
                    .rounded(px(4.))
                    .when(wrong, |holder| holder.border_1().border_color(tokens.destructive))
                    .child(Input::new(input).small().aria_label(label)),
            )
    }

    /// The parts of the window, each with its two boxes.
    fn table(&self, cx: &App) -> impl IntoElement + use<> {
        let head = |name: SharedString| div().w(BOX).child(name);
        let lines = self.boxes.iter().map(|(area, [light, dark])| {
            let name = area_name(*area);
            let label = |mode: SharedString| i18n::join(&[name.to_string(), mode.to_string()], i18n::Separator::Dot);
            row_start()
                .gap(px(12.))
                .child(div().flex_1().min_w_0().child(name.clone()))
                .child(Self::color_box(light, label(t!("Light")).into(), cx))
                .child(Self::color_box(dark, label(t!("Dark")).into(), cx))
        });
        let lines: Vec<Div> = lines.collect();
        col()
            .gap(px(6.))
            .child(
                row_start()
                    .gap(px(12.))
                    .text_size(theme::size::XS)
                    .child(div().flex_1())
                    .child(head(t!("Light")))
                    .child(head(t!("Dark"))),
            )
            .children(lines)
    }
}

impl Render for ThemeDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let can = self.can_save(cx);
        main_action(cx, can, Self::save);
        let tokens = theme::tokens(cx);
        let (muted, warning) = (tokens.muted_foreground, tokens.warning);
        let theme = self.theme(cx);
        let hard = hard_to_read(theme.light, theme.dark);
        let hint = |text: SharedString, color: Hsla| div().text_size(theme::size::XS).text_color(color).child(text);
        col()
            .id("fg-theme")
            .role(Role::Group)
            .aria_label(t!("Theme"))
            .test_support()
            .gap(px(14.))
            .text_size(theme::size::SM)
            .child(Input::new(&self.name).aria_label(t!("Name")))
            .child(self.table(cx))
            .child(hint(
                t!("#RRGGBB, or #AARRGGBB with how much of it covers what is behind, from 00 to FF"),
                muted,
            ))
            .children(hard.then(|| hint(t!("Some text will be hard to read on these colors"), warning)))
            .child(dialogs::last_line([
                cancel_button("fg-theme-cancel"),
                Button::new("fg-theme-save")
                    .primary()
                    .label(t!("Save"))
                    .disabled(!can)
                    .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
            ]))
    }
}

#[cfg(test)]
impl ThemeDialog {
    /// Types a name, and a color for a part of a dark window.
    pub(crate) fn type_in(&self, name: &str, area: Area, color: &str, window: &mut Window, cx: &mut Context<Self>) {
        let pair = &self
            .boxes
            .iter()
            .find(|(one, _)| *one == area)
            .expect("every part has boxes")
            .1;
        for (input, text) in [(&self.name, name), (&pair[1], color)] {
            let text = text.to_string();
            input.update(cx, |input, cx| input.set_value(text, window, cx));
        }
        self.show(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_theme_is_read_from_a_file_and_the_rest_refused() {
        let folder = std::env::temp_dir().join(format!("gfiles-themes-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = |name: &str, text: &str| {
            let path = folder.join(name);
            std::fs::write(&path, text).unwrap();
            path
        };
        let good = file(
            "Night.gfiles-theme",
            r##"{"gfiles-theme": 1, "dark": {"window": "#102030"}}"##,
        );
        assert_eq!(read(&good).unwrap().name, "Night", "it is called like its file");
        assert!(matches!(
            read(&file("a.json", "{}")),
            Err(Refused::Theme(NoTheme::Other))
        ));
        let long = " ".repeat(usize::try_from(BIGGEST_FILE).unwrap() + 1);
        assert!(matches!(read(&file("b.json", &long)), Err(Refused::TooBig)));
        assert!(matches!(read(&folder.join("gone")), Err(Refused::Unreadable(_))));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_name_that_is_taken_gets_a_number() {
        let theme = |name: &str| Theme {
            name: name.into(),
            ..Theme::default()
        };
        let all = [theme("Night"), theme("Night 2")];
        assert_eq!(free_name("Night", &all), "Night 3");
        assert_eq!(free_name("Day", &all), "Day");
    }
}
