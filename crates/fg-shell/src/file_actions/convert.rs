//! Making files into another kind on this PC: the dialog that asks into which, and how well, and the work it starts.

use super::extract::folder_name;
use crate::actions::explorer;
use fg_convert::{Family, Need, Options, Quality, Target};
use fg_views::check_box::check_box;
use glint_core::actions::{Output, Progress, Report};
use glint_core::archive::StageProgress;
use glint_explorer::core_bridge;
use glint_explorer::explorer::{Doing, Subject, UndoWhat};
use glint_kit::kit::prelude::*;
use glint_kit::{t, theme};
use glint_model::format::plural;
use glint_model::paths::into_text;
use glint_views::components::settings::CoreBackend;
use glint_views::dialogs::action_run::{Choice, Choices, Tooling, offer_undo};
use glint_views::dialogs::{self, cancel_button, last_line, main_action};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// Where what is made goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    /// Beside each file.
    Beside,
    /// Into a new folder beside them.
    Folder,
}

struct Convert {
    files: Vec<PathBuf>,
    family: Family,
    target: Target,
    options: Options,
    place: Place,
    /// What this PC lacks for it.
    missing: Missing,
    /// Counts the times it was looked for: only the last one's answer is taken.
    asked: usize,
    tools: Tooling,
    _installed: Option<Subscription>,
}

/// Opens the dialog for `files`.
pub(super) fn open(files: Vec<PathBuf>, window: &mut Window, cx: &mut App) {
    let Some(family) = fg_convert::shared_family(files.iter().map(PathBuf::as_path)) else {
        return;
    };
    let title = match files.as_slice() {
        [one] => t!(
            "Convert “{name}”",
            name = into_text(one.file_name().unwrap_or_default())
        ),
        many => t!("Convert {files}", files = plural(many.len(), "file")),
    };
    let view = cx.new(|cx| Convert::new(files, family, cx));
    dialogs::show(window, cx, title, px(560.), view);
}

/// What it takes that isn't on this PC.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Missing {
    /// It is still looked for.
    Unknown,
    Nothing,
    One(Need),
}

/// What `files` can become. What they all are already is only offered where it can come out smaller.
fn offered(files: &[PathBuf], family: Family) -> Vec<Target> {
    let same = |target: &Target| {
        files.iter().all(|file| {
            let ext = file.extension().map(|ext| into_text(ext).to_lowercase());
            ext.as_deref() == Some(target.ext())
        })
    };
    let again = |target: &Target| target.has_quality(family) || target.has_size(family);
    let all = Target::ALL.into_iter().filter(|target| target.fits(family));
    all.filter(|target| !same(target) || again(target)).collect()
}

/// The sizes offered for `family`: a picture's longer side, a video's shorter one.
const fn sizes(family: Family) -> &'static [u32] {
    match family {
        Family::Video => &[2160, 1440, 1080, 720, 480],
        _ => &[3840, 2560, 1920, 1280, 800],
    }
}

impl Convert {
    fn new(files: Vec<PathBuf>, family: Family, cx: &mut Context<Self>) -> Self {
        let first = offered(&files, family);
        let is_same = |target: &&Target| {
            let ext = files.first().and_then(|file| file.extension());
            ext.is_some_and(|ext| into_text(ext).eq_ignore_ascii_case(target.ext()))
        };
        // The kind they are already is offered, but rarely what is wanted.
        let target = first.iter().find(|target| !is_same(target)).or_else(|| first.first());
        let target = target.copied().unwrap_or(Target::Pdf);
        let core = cx.try_global::<core_bridge::Core>().map(|core| core.app.clone());
        let tools = Tooling::from_backend(core.map(|app| Arc::new(CoreBackend::new(app)) as Arc<_>), cx);
        let installed = tools.observe(cx, |this: &mut Self, cx| {
            this.look(cx);
            cx.notify();
        });
        let mut new = Self {
            files,
            family,
            target,
            options: Options::default(),
            place: Place::Beside,
            missing: Missing::Unknown,
            asked: 0,
            tools,
            _installed: installed,
        };
        new.look(cx);
        new
    }

    /// Looks for what the conversion takes.
    fn look(&mut self, cx: &mut Context<Self>) {
        self.asked += 1;
        let (asked, files, target) = (self.asked, self.files.clone(), self.target);
        let looking = cx.background_spawn(async move { fg_convert::missing(&files, target) });
        cx.spawn(async move |this, cx| {
            let missing = looking.await;
            this.update(cx, |this, cx| {
                if this.asked == asked {
                    this.missing = missing.map_or(Missing::Nothing, Missing::One);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn pick(&mut self, target: Target, cx: &mut Context<Self>) {
        self.target = target;
        // As large as the video it would hardly fit in memory.
        if target == Target::Gif && self.family == Family::Video && self.options.most.is_none() {
            self.options.most = Some(480);
        }
        self.missing = Missing::Unknown;
        self.look(cx);
        cx.notify();
    }

    fn can(&self) -> bool {
        self.missing == Missing::Nothing
    }

    fn go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can() {
            return;
        }
        let output = match self.place {
            Place::Beside => Output::Beside { suffix: String::new() },
            Place::Folder => Output::Folder {
                name: match self.files.as_slice() {
                    [one] => folder_name(one),
                    _ => t!("Converted").to_string(),
                },
            },
        };
        let (files, target, mut options) = (self.files.clone(), self.target, self.options);
        if !target.has_size(self.family) {
            options.most = None;
        }
        window.close_dialog(cx);
        start(files, target, options, output, window, cx);
    }

    fn sizes(&self, cx: &mut Context<Self>) -> Div {
        let mut all = vec![Choice::new(None, t!("As it is"))];
        all.extend(sizes(self.family).iter().map(|&most| {
            // For translators: how large a picture or video gets at most, in pixels.
            let label = t!("Up to {pixels} px", pixels = most);
            Choice::new(Some(most), label)
        }));
        let label = match self.family {
            Family::Video => t!("Height"),
            _ => t!("Longer side"),
        };
        let sizes = Choices::new("fg-convert-size", label.clone(), self.options.most)
            .options(all)
            .columns(3)
            .on_pick(cx.listener(|this, most, _, cx| {
                this.options.most = *most;
                cx.notify();
            }));
        group(label, sizes, cx)
    }

    /// What is missing, with the button that installs it.
    fn need(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = theme::tokens(cx).clone();
        let Missing::One(need) = self.missing else { return None };
        match need {
            Need::Tool(id) => {
                let why = match id {
                    "pandoc" => t!("GFiles converts documents with pandoc"),
                    _ => t!("GFiles converts this with FFmpeg"),
                };
                self.tools.card(id, why, IconName::Repeat, cx)
            }
            Need::Office => Some(
                div()
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(t!(
                        "Office or LibreOffice makes a PDF of these, and neither is installed."
                    ))
                    .into_any_element(),
            ),
        }
    }
}

/// `inner` under its name.
fn group(name: SharedString, inner: impl IntoElement, cx: &App) -> Div {
    let t = theme::tokens(cx);
    col()
        .gap(px(4.))
        .child(
            div()
                .text_size(theme::size::XS)
                .text_color(t.muted_foreground)
                .child(name),
        )
        .child(inner)
}

impl Render for Convert {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let can = self.can();
        main_action(cx, can, Self::go);
        let (family, target) = (self.family, self.target);
        let kinds = offered(&self.files, family);
        let kinds = kinds.into_iter().map(|kind| Choice::new(kind, kind.name())).collect();
        let kinds = Choices::new("fg-convert-to", t!("Convert to"), target)
            .options(kinds)
            .columns(4)
            .on_pick(cx.listener(|this, target, _, cx| this.pick(*target, cx)));
        let quality = target.has_quality(family).then(|| {
            let all = vec![
                Choice::new(Quality::Small, t!("Small file")),
                Choice::new(Quality::Good, t!("Balanced")),
                Choice::new(Quality::Best, t!("Best quality")),
            ];
            let choices = Choices::new("fg-convert-quality", t!("Quality"), self.options.quality)
                .options(all)
                .columns(3)
                .on_pick(cx.listener(|this, quality, _, cx| {
                    this.options.quality = *quality;
                    cx.notify();
                }));
            group(t!("Quality"), choices, cx)
        });
        let size = target.has_size(family).then(|| self.sizes(cx));
        let place = {
            let own = match self.files.as_slice() {
                [one] => folder_name(one),
                _ => t!("Converted").to_string(),
            };
            let all = vec![
                Choice::new(Place::Beside, t!("Beside the originals")),
                Choice::new(Place::Folder, t!("In the folder “{name}”", name = own)),
            ];
            let choices = Choices::new("fg-convert-place", t!("Save"), self.place)
                .options(all)
                .on_pick(cx.listener(|this, place, _, cx| {
                    this.place = *place;
                    cx.notify();
                }));
            group(t!("Save"), choices, cx)
        };
        col()
            .id("fg-convert")
            .role(Role::Group)
            .aria_label(t!("Convert"))
            .test_support()
            .gap(px(12.))
            .text_size(theme::size::SM)
            .text_start()
            .child(group(t!("Convert to"), kinds, cx))
            .children(quality)
            .children(size)
            .child(place)
            .children((family == Family::Picture && target.keeps_facts()).then(|| {
                check_box("fg-convert-facts")
                    .label(t!("Keep date, place and camera"))
                    .checked(self.options.facts)
                    .on_click(cx.listener(|this, on: &bool, _, cx| {
                        this.options.facts = *on;
                        cx.notify();
                    }))
            }))
            .children(self.need(cx))
            .child(last_line([
                cancel_button("fg-convert-cancel"),
                Button::new("fg-convert-go")
                    .primary()
                    .label(t!("Convert"))
                    .disabled(!can)
                    .on_click(cx.listener(|this, _, window, cx| this.go(window, cx))),
            ]))
    }
}

/// How far along it is, in thousandths: a long video alone would stay at nothing until it is done.
fn far(progress: &Progress) -> StageProgress {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "between 0 and 1000"
    )]
    let part = (progress.part.clamp(0., 1.) * 1000.) as u64;
    let of = |count: usize| u64::try_from(count).unwrap_or(0) * 1000;
    StageProgress {
        done: of(progress.done) + part,
        total: of(progress.total),
    }
}

fn start(files: Vec<PathBuf>, target: Target, options: Options, output: Output, window: &mut Window, cx: &mut App) {
    let subject = match files.as_slice() {
        [one] => Subject::One(into_text(one.file_name().unwrap_or_default())),
        many => Subject::Many(many.len()),
    };
    let work = move |stop: &AtomicBool, sink: &async_channel::Sender<StageProgress>| {
        fg_convert::convert(files, target, options, &output, stop, &|progress| {
            sink.try_send(far(&progress)).ok();
        })
        .map_err(|error| error.to_string())
    };
    let doing =
        glint_explorer::explorer::explorer(cx).update(cx, |e, cx| e.run_work(Doing::Converting(subject), work, cx));
    window
        .spawn(cx, async move |cx| {
            let Some(done) = doing.await else { return };
            cx.update(|window, cx| match done {
                Ok(report) => tell(&report, target, window, cx),
                Err(reason) => super::failed(&t!("Convert"), reason, window, cx),
            })
            .ok();
        })
        .detach();
}

/// Says what was made, with a way back, and why the rest wasn't.
fn tell(report: &Report, target: Target, window: &mut Window, cx: &mut App) {
    // The folder with a document's pictures is no file.
    let is_file = |made: &&String| PathBuf::from(made).extension().is_some_and(|ext| ext == target.ext());
    let made = report.made.iter().filter(is_file).count();
    if made > 0 {
        let done = t!("Made {files}", files = plural(made, "file"));
        offer_undo(report, UndoWhat::Convert(made), done, window, cx);
        let folders: std::collections::BTreeSet<PathBuf> = report
            .made
            .iter()
            .filter_map(|made| PathBuf::from(made).parent().map(PathBuf::from))
            .collect();
        for folder in folders {
            explorer(cx, |e, cx| e.reload_folder(&into_text(folder), cx));
        }
    }
    // What was stopped isn't a failure.
    if let Some((path, reason)) = report.failed.first().filter(|_| !report.stopped) {
        let title = match report.failed.len() {
            1 => t!("Couldn't convert “{name}”", name = glint_model::paths::base_name(path)),
            several => t!("Couldn't convert {files}", files = plural(several, "file")),
        };
        window.push_notification(Notification::error(reason.clone()).title(title), cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_file_is_already_is_offered_only_where_it_can_get_smaller() {
        let named = |names: &[&str]| names.iter().map(PathBuf::from).collect::<Vec<_>>();
        let png = offered(&named(&["a.png"]), Family::Picture);
        assert!(png.contains(&Target::Png) && png.contains(&Target::Jpeg));
        let flac = offered(&named(&["a.flac"]), Family::Sound);
        assert!(!flac.contains(&Target::Flac) && flac.contains(&Target::Mp3));
        assert!(offered(&named(&["a.flac", "b.mp3"]), Family::Sound).contains(&Target::Flac));
        assert!(!offered(&named(&["a.docx"]), Family::Text).contains(&Target::Docx));
    }

    #[test]
    fn a_long_video_moves_the_progress_while_it_runs() {
        let far = |done, part| {
            far(&Progress {
                done,
                total: 2,
                part,
                ..Progress::default()
            })
            .percent()
        };
        assert_eq!((far(0, 0.), far(0, 0.5), far(1, 0.5), far(2, 0.)), (0, 25, 75, 100));
    }
}
