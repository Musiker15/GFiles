//! A mail in the pane: its links, and the files sent along with it.

use super::trail::in_pane;
use super::*;
use crate::components::file_list::pointer::STARTED;
use crate::components::preview::tests::{Env, setup};
use crate::platform::dragdrop::Offer;
use glint_core::doctext::{Attachment, Reading};
use glint_model::format::format_size;
use gpui_kit::point;
use gpui_kit::test::TestEventExt as _;
use std::cell::RefCell;
use std::path::PathBuf;

fn mail() -> Reading {
    let one = |address: &str, name: &str, size| Attachment {
        address: address.into(),
        name: name.into(),
        size,
    };
    Reading {
        text: "Hello\n\n[your bank](https://example.com/of-someone-else)\n".into(),
        attachments: vec![one("2", "offer.pdf", 2048), one("3", "lost.txt", 10)],
        is_sent: true,
        ..Reading::default()
    }
}

/// The pane on a mail with two files.
fn open_mail(cx: &mut TestAppContext) -> (Env, Entity<MarkdownPreview>) {
    let mut env = setup(cx);
    env.open_files("mails", &[("letter.eml", b"From: a")]);
    let path = env.path("letter.eml");
    env.fake.documents.borrow_mut().insert(path, Ok(mail()));
    env.select("letter.eml");
    let view = in_pane(&mut env);
    (env, view)
}

fn asked(env: &Env) -> Vec<String> {
    let of = format!(" of {}", env.path("letter.eml"));
    let log = env.fake.logged().into_iter();
    log.filter(|line| line.starts_with("attachment "))
        .map(|line| line.replace(&of, ""))
        .collect()
}

#[gpui_kit::test]
fn a_link_in_a_mail_is_shown_before_it_is_opened(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut env, view) = open_mail(cx);
    let leads = "https://example.com/of-someone-else";
    view.update_in(&mut env.visual, |v, window, cx| {
        let action = v.shown.links.action(leads);
        v.follow(&action, window, cx);
    });
    env.visual.run_until_parked();
    assert_eq!(env.visual.opened_url(), None);
    env.click("confirm-ok");
    assert_eq!(env.visual.opened_url().as_deref(), Some(leads));
}

#[gpui_kit::test]
fn a_file_of_a_mail_is_copied_out_once_it_is_pressed_and_opened(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (mut env, _view) = open_mail(cx);
    assert!(has(&mut env.visual, "Attachments"));
    assert!(has(&mut env.visual, &format!("offer.pdf: {}", format_size(2048))));
    assert_eq!(asked(&env).len(), 0, "nothing is copied before someone asks");
    // The copy leads to a folder, which shows that it was opened.
    env.disk.folder("C:\\opened", Vec::new());
    env.disk.on_open(r"C:\copies\offer.pdf", Some("C:\\opened"));
    env.click(("mail-attachment", 0usize));
    env.until("the copy is opened", |env| {
        env.disk.listed().iter().any(|folder| folder == "C:\\opened")
    });
    assert_eq!(asked(&env), ["attachment 2"]);
}

#[gpui_kit::test]
fn a_file_that_isnt_in_the_mail_any_more_says_so_and_is_tried_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut env, _view) = open_mail(cx);
    for tries in 1..=2 {
        env.click(("mail-attachment", 1usize));
        env.until("it says so", |env| testing::notices(&mut env.visual) == tries);
        assert_eq!(asked(&env).len(), tries);
    }
}

#[gpui_kit::test]
fn a_file_of_a_mail_can_be_dragged_out_as_a_copy(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut env, _view) = open_mail(cx);
    STARTED.with(RefCell::take);
    let mut dragged = |way: f32| {
        env.visual.update(|window, cx| {
            window.render_frame(cx);
            let from = window.find(("mail-attachment", 0usize)).bounds().center();
            let to = from + point(px(way), px(0.));
            window.pointer_down(from, MouseButton::Left, cx);
            window.pointer_move(to, Some(MouseButton::Left), cx);
            window.pointer_move(to + point(px(1.), px(0.)), Some(MouseButton::Left), cx);
            window.pointer_up(to + point(px(1.), px(0.)), MouseButton::Left, cx);
        });
        env.visual.run_until_parked();
        STARTED.with(RefCell::take)
    };
    assert_eq!(dragged(2.), [], "a press that isn't quite still");
    // Not the one that is opened, which can't be changed and goes with the app.
    let copy = PathBuf::from(r"C:\out\offer.pdf");
    assert_eq!(dragged(20.), [(vec![copy], Offer::CopyOnly)]);
    assert_eq!(asked(&env).len(), 1, "the copy that is there is used again");
}

/// The pane on a mail with these files.
fn open_with(cx: &mut TestAppContext, names: impl Iterator<Item = String>) -> Env {
    let mut env = setup(cx);
    env.open_files("mails", &[("letter.eml", b"From: a")]);
    let one = |(at, name): (usize, String)| Attachment {
        address: format!("{at}/{name}"),
        name,
        size: 1,
    };
    let mail = Reading {
        attachments: names.enumerate().map(one).collect(),
        ..mail()
    };
    env.fake.documents.borrow_mut().insert(env.path("letter.eml"), Ok(mail));
    env.select("letter.eml");
    in_pane(&mut env);
    env
}

#[gpui_kit::test]
fn a_mail_with_very_many_files_shows_some_and_counts_the_rest(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = open_with(cx, (0..2000).map(|nth| format!("{nth}.txt")));
    assert!(has(&mut env.visual, "and 1950 more"));
    env.visual.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(("mail-attachment", 49usize)).is_some());
        assert!(window.try_find(("mail-attachment", 50usize)).is_none());
    });
}

#[gpui_kit::test]
fn a_program_among_the_files_is_told_from_the_others(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let names = ["invoice.pdf.exe", "invoice.pdf"].map(str::to_owned);
    let mut env = open_with(cx, names.into_iter());
    let warns = "Its name ends in .exe: opening it runs it";
    assert!(has(&mut env.visual, &format!("invoice.pdf.exe: {warns}")));
    assert!(has(&mut env.visual, &format!("invoice.pdf: {}", format_size(1))));
}

#[gpui_kit::test]
fn a_link_to_a_host_in_other_letters_is_opened_as_it_is_asked_for(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut env, view) = open_mail(cx);
    view.update_in(&mut env.visual, |v, window, cx| {
        // The first letter is a Cyrillic one.
        let action = v.shown.links.action("https://\u{430}pple.com/a");
        v.follow(&action, window, cx);
    });
    env.visual.run_until_parked();
    let leads = "https://xn--pple-43d.com/a";
    // The dialog has the same address.
    env.click("confirm-ok");
    assert_eq!(env.visual.opened_url().as_deref(), Some(leads));
}
