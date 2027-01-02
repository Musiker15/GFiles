use super::*;
use crate::components::row_facts::{Media, Want, fake, init_with, shared};
use crate::explorer::fake::file;
use crate::testing;
use glint_model::entries::attr;

const DIR: &str = "dir:C:\\x";

fn author() -> PropId {
    PropId::new("System.Author").expect("a property")
}

fn title() -> PropId {
    PropId::new("System.Title").expect("a property")
}

fn entries(count: usize) -> Vec<FileEntry> {
    (0..count)
        .map(|i| file("C:\\x", &format!("f{i:04}"), 1, 1000))
        .collect()
}

fn app(cx: &mut TestAppContext, media: &Arc<fake::Media>) -> Entity<RowFacts> {
    cx.update(|cx| {
        testing::init(cx);
        init_with(cx, media.clone());
        shared(cx)
    })
}

fn want(props: &[PropId]) -> Want {
    Want {
        tags: false,
        media: Media::None,
        props: props.into(),
    }
}

fn says(facts: &Entity<RowFacts>, cx: &TestAppContext, entry: &FileEntry, id: PropId) -> Option<String> {
    facts.read_with(cx, |f, _| f.prop_of(DIR, entry, id).map(|value| value.text.to_string()))
}

#[gpui_kit::test]
fn only_rows_in_view_are_read_for_a_column(cx: &mut TestAppContext) {
    let media = Arc::<fake::Media>::default();
    media.say("C:\\x\\f0011", "System.Author", "Nour");
    let facts = app(cx, &media);
    let all = entries(1000);
    facts.update(cx, |f, cx| f.ask(DIR, &all[10..30], &want(&[author()]), cx));
    cx.run_until_parked();
    assert_eq!(media.prop_batches(), [20]);
    assert_eq!(says(&facts, cx, &all[11], author()).as_deref(), Some("Nour"));
    assert_eq!(says(&facts, cx, &all[12], author()), None);
    // Those read, with something or nothing, aren't read again. Another column reads only that.
    facts.update(cx, |f, cx| f.ask(DIR, &all[10..31], &want(&[author()]), cx));
    cx.run_until_parked();
    assert_eq!(media.prop_batches(), [20, 1]);
    facts.update(cx, |f, cx| f.ask(DIR, &all[10..31], &want(&[author(), title()]), cx));
    cx.run_until_parked();
    assert_eq!(media.prop_batches(), [20, 1, 21]);
    assert_eq!(media.prop_reads.lock().unwrap()[2].1, [title()]);
    // A file saved again is.
    let mut saved = all[11].clone();
    saved.modified += 1;
    assert_eq!(says(&facts, cx, &saved, author()), None);
    facts.update(cx, |f, cx| f.ask(DIR, [&saved], &want(&[author()]), cx));
    cx.run_until_parked();
    assert_eq!(says(&facts, cx, &saved, author()).as_deref(), Some("Nour"));
}

#[gpui_kit::test]
fn rows_scrolled_past_wait_behind_those_in_view(cx: &mut TestAppContext) {
    let media = Arc::<fake::Media>::default();
    let facts = app(cx, &media);
    let all = entries(5000);
    facts.update(cx, |f, cx| {
        for from in (0..5000).step_by(50) {
            f.ask(DIR, &all[from..from + 50], &want(&[author()]), cx);
        }
    });
    cx.run_until_parked();
    let read = media.props_read();
    assert_eq!(read.first().map(String::as_str), Some("f4900"), "the newest first");
    assert_eq!(read.len(), KEPT_ASKS, "what was only scrolled past isn't read");
    assert!(media.prop_batches().iter().all(|count| *count <= PROPS_BATCH));
    // Back there, it is.
    facts.update(cx, |f, cx| f.ask(DIR, &all[..50], &want(&[author()]), cx));
    cx.run_until_parked();
    assert_eq!(media.props_read().len(), KEPT_ASKS + 50);
}

#[gpui_kit::test]
fn what_is_only_online_or_in_an_archive_is_not_asked(cx: &mut TestAppContext) {
    let media = Arc::<fake::Media>::default();
    let facts = app(cx, &media);
    let mut all = entries(5);
    for (entry, attrs) in all.iter_mut().zip([
        attr::OFFLINE,
        attr::RECALL_ON_DATA_ACCESS,
        attr::RECALL_ON_OPEN,
        attr::IN_ARCHIVE,
        attr::RECYCLED,
    ]) {
        entry.attrs = attrs;
    }
    facts.update(cx, |f, cx| {
        f.ask(DIR, &all, &want(&[author()]), cx);
        f.ask_all_props(DIR, &all, &[author()], cx);
    });
    cx.run_until_parked();
    assert_eq!(
        media.props_read(),
        ["f0004"],
        "one in the Recycle Bin is still there to read"
    );
    assert!(facts.read_with(cx, |f, _| f.has_all_props(DIR, &[author()])));
}

#[gpui_kit::test]
fn every_row_is_read_once_and_those_in_view_first(cx: &mut TestAppContext) {
    let media = Arc::<fake::Media>::default();
    let facts = app(cx, &media);
    let all = entries(350);
    facts.update(cx, |f, cx| {
        f.ask_all_props(DIR, &all, &[author()], cx);
        f.ask(DIR, &all[200..220], &want(&[author()]), cx);
        f.ask_all_props(DIR, &all, &[author()], cx);
    });
    assert!(!facts.read_with(cx, |f, _| f.has_all_props(DIR, &[author()])));
    cx.run_until_parked();
    assert!(facts.read_with(cx, |f, _| f.has_all_props(DIR, &[author()])));
    assert_eq!(media.prop_batches(), [20, 100, 100, 100, 30]);
    let mut read = media.props_read();
    assert_eq!(read[0], "f0200");
    read.sort();
    read.dedup();
    assert_eq!(read.len(), 350);
    // Listed again with one file saved again: only that is read.
    let mut again = all.clone();
    again[7].modified += 1;
    facts.update(cx, |f, cx| {
        f.listed_again(DIR, cx);
        f.ask_all_props(DIR, &again, &[author()], cx);
    });
    assert!(!facts.read_with(cx, |f, _| f.has_all_props(DIR, &[author()])));
    cx.run_until_parked();
    assert!(facts.read_with(cx, |f, _| f.has_all_props(DIR, &[author()])));
    assert_eq!(media.prop_batches().last(), Some(&1));
}

#[gpui_kit::test]
fn a_read_nobody_wants_any_more_stops_and_can_begin_again(cx: &mut TestAppContext) {
    let media = Arc::<fake::Media>::default();
    let (go, hold) = async_channel::bounded(1);
    *media.hold.lock().unwrap() = Some(hold);
    let facts = app(cx, &media);
    let all = entries(350);
    facts.update(cx, |f, cx| f.ask_all_props(DIR, &all, &[author()], cx));
    cx.run_until_parked();
    facts.update(cx, |f, _| f.keep_props(&[(DIR.to_string(), vec![author()])]));
    let stop = media.prop_reads.lock().unwrap()[0].2.clone();
    assert!(!stop.load(Ordering::Relaxed), "it is still wanted");
    facts.update(cx, |f, _| f.keep_props(&[(DIR.to_string(), vec![title()])]));
    assert!(stop.load(Ordering::Relaxed));
    go.try_send(()).expect("the read waits");
    cx.run_until_parked();
    assert_eq!(media.prop_batches(), [100], "nothing more is read");
    assert!(!facts.read_with(cx, |f, _| f.has_all_props(DIR, &[author()]) || f.reading()));
    facts.update(cx, |f, cx| f.ask_all_props(DIR, &all, &[author()], cx));
    cx.run_until_parked();
    assert_eq!(media.prop_batches(), [100, 100, 100, 100, 50]);
    assert!(facts.read_with(cx, |f, _| f.has_all_props(DIR, &[author()])));
}

/// A property of an app's own, for this process's tests.
fn own() -> PropId {
    glint_core::props::also(glint_core::props::Own {
        everywhere: false,
        prefix: "Tests.Own.",
        known: Vec::new,
        here: |_| true,
        read: |_, _, _| Vec::new(),
    });
    PropId::new("Tests.Own.Status").expect("a property")
}

#[gpui_kit::test]
fn what_an_app_says_changed_is_read_again_and_shown_until_then(cx: &mut TestAppContext) {
    let media = Arc::<fake::Media>::default();
    media.say("C:\\x\\f0000", "Tests.Own.Status", "old");
    let facts = app(cx, &media);
    let all = entries(1);
    let props = [author(), own()];
    let ask = |cx: &mut TestAppContext| {
        facts.update(cx, |f, cx| f.ask(DIR, &all, &want(&props), cx));
        cx.run_until_parked();
    };
    ask(cx);
    media.say("C:\\x\\f0000", "Tests.Own.Status", "new");
    ask(cx);
    assert_eq!(says(&facts, cx, &all[0], own()).as_deref(), Some("old"));
    let before = facts.read_with(cx, |f, _| f.own_props_changed());
    facts.update(cx, RowFacts::refresh_own_props);
    assert_eq!(
        says(&facts, cx, &all[0], own()).as_deref(),
        Some("old"),
        "until it is read"
    );
    assert!(facts.read_with(cx, |f, _| f.own_props_changed()) > before);
    ask(cx);
    assert_eq!(says(&facts, cx, &all[0], own()).as_deref(), Some("new"));
    assert_eq!(
        media.prop_reads.lock().unwrap()[1].1,
        [own()],
        "the file itself isn't read again"
    );
}

#[gpui_kit::test]
fn only_the_rows_it_is_about_are_read_again(cx: &mut TestAppContext) {
    let media = Arc::<fake::Media>::default();
    for name in ["f0000", "f0001"] {
        media.say(&format!("C:\\x\\{name}"), "Tests.Own.Status", "old");
    }
    let facts = app(cx, &media);
    let all = entries(2);
    facts.update(cx, |f, cx| f.ask_all_props(DIR, &all, &[own()], cx));
    cx.run_until_parked();
    assert_eq!(media.prop_batches(), [2]);
    for name in ["f0000", "f0001"] {
        media.say(&format!("C:\\x\\{name}"), "Tests.Own.Status", "new");
    }
    let only = HashSet::from([PathBuf::from("C:\\x\\f0001")]);
    facts.update(cx, |f, cx| f.refresh_prop(own(), Some(&only), cx));
    assert!(
        !facts.read_with(cx, |f, _| f.has_all_props(DIR, &[own()])),
        "the rows are sorted again"
    );
    facts.update(cx, |f, cx| f.ask_all_props(DIR, &all, &[own()], cx));
    cx.run_until_parked();
    assert_eq!(media.prop_batches(), [2, 1]);
    let says = |cx: &TestAppContext, at: usize| says(&facts, cx, &all[at], own());
    assert_eq!(
        (says(cx, 0).as_deref(), says(cx, 1).as_deref()),
        (Some("old"), Some("new"))
    );
    // Of all of them, and of one that nobody asked for.
    facts.update(cx, |f, cx| f.refresh_prop(author(), None, cx));
    assert!(facts.read_with(cx, |f, _| f.has_all_props(DIR, &[own()])));
    facts.update(cx, |f, cx| f.refresh_prop(own(), None, cx));
    facts.update(cx, |f, cx| f.ask_all_props(DIR, &all, &[own()], cx));
    cx.run_until_parked();
    assert_eq!(says(cx, 0).as_deref(), Some("new"));
}

#[gpui_kit::test]
fn what_changes_while_it_is_read_is_read_once_more(cx: &mut TestAppContext) {
    let media = Arc::<fake::Media>::default();
    let (go, hold) = async_channel::bounded(1);
    *media.hold.lock().unwrap() = Some(hold);
    media.say("C:\\x\\f0000", "Tests.Own.Status", "old");
    let facts = app(cx, &media);
    let all = entries(1);
    let ask = |cx: &mut TestAppContext| facts.update(cx, |f, cx| f.ask(DIR, &all, &want(&[own()]), cx));
    ask(cx);
    cx.run_until_parked();
    facts.update(cx, RowFacts::refresh_own_props);
    ask(cx);
    let changed = facts.read_with(cx, |f, _| f.own_props_changed());
    go.try_send(()).expect("the read waits");
    cx.run_until_parked();
    assert!(
        facts.read_with(cx, |f, _| f.own_props_changed()) > changed,
        "the rows ask again"
    );
    ask(cx);
    cx.run_until_parked();
    assert_eq!(media.prop_batches(), [1, 1]);
}

/// All rows are read, and what `only` says changes meanwhile.
fn changed_meanwhile(only: Option<&HashSet<PathBuf>>, batches: [usize; 2], cx: &mut TestAppContext) {
    {
        let media = Arc::<fake::Media>::default();
        let (go, hold) = async_channel::bounded(1);
        *media.hold.lock().unwrap() = Some(hold);
        let facts = app(cx, &media);
        let all = entries(3);
        let whole = |cx: &TestAppContext| facts.read_with(cx, |f, _| f.has_all_props(DIR, &[own()]));
        facts.update(cx, |f, cx| f.ask_all_props(DIR, &all, &[own()], cx));
        cx.run_until_parked();
        // Twice, as two folders are measured one after the other.
        facts.update(cx, |f, cx| f.refresh_prop(own(), only, cx));
        facts.update(cx, |f, cx| f.refresh_prop(own(), only, cx));
        go.try_send(()).expect("the read waits");
        cx.run_until_parked();
        assert!(!whole(cx), "{batches:?}");
        facts.update(cx, |f, cx| f.ask_all_props(DIR, &all, &[own()], cx));
        cx.run_until_parked();
        assert!(whole(cx));
        assert_eq!(media.prop_batches(), batches);
    }
}

#[gpui_kit::test]
fn a_list_reads_what_changed_while_it_was_read_once_more(cx: &mut TestAppContext) {
    changed_meanwhile(Some(&HashSet::from([PathBuf::from("C:\\x\\f0001")])), [3, 1], cx);
}

#[gpui_kit::test]
fn a_list_reads_all_once_more_if_all_changed_while_it_was_read(cx: &mut TestAppContext) {
    changed_meanwhile(None, [3, 3], cx);
}

#[gpui_kit::test]
fn a_row_that_was_told_twice_is_still_read_for_the_whole_list(cx: &mut TestAppContext) {
    let media = Arc::<fake::Media>::default();
    let facts = app(cx, &media);
    let all = entries(3);
    let only = HashSet::from([PathBuf::from("C:\\x\\f0001")]);
    facts.update(cx, |f, cx| {
        f.ask(DIR, &all, &want(&[own()]), cx);
    });
    cx.run_until_parked();
    facts.update(cx, |f, cx| {
        f.refresh_prop(own(), Some(&only), cx);
        f.ask_all_props(DIR, &all, &[own()], cx);
        f.refresh_prop(own(), Some(&only), cx);
    });
    cx.run_until_parked();
    facts.update(cx, |f, cx| f.ask_all_props(DIR, &all, &[own()], cx));
    cx.run_until_parked();
    assert!(facts.read_with(cx, |f, _| f.has_all_props(DIR, &[own()])));
    let stale = facts.read_with(cx, |f, _| {
        let kept = &f.stores.get(DIR).expect("it was read").props;
        kept.read.values().filter(|read| !read.stale.is_empty()).count()
    });
    assert_eq!(stale, 0);
}
