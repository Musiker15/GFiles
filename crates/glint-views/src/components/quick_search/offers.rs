//! What Quick Search lists before the files: what the app around it offers, such as programs or the result of a sum.
//! Glint offers nothing itself.

use crate::kit::prelude::*;
use gpui_kit::RenderImage;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

/// The picture before an offer.
#[derive(Clone, Debug)]
pub enum OfferPicture {
    /// A sign, in the accent color.
    Sign(IconName),
    /// An icon.
    Image(Arc<RenderImage>),
}

/// What Enter does with an offer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OfferEnter {
    /// It is started, through [`Offering::start`].
    Start,
    /// [`Offer::copy`] goes to the clipboard.
    Copy,
}

/// Something that isn't a file.
#[derive(Clone, Debug)]
pub struct Offer {
    /// What the one who offers it knows it by.
    pub key: SharedString,
    /// What it is called.
    pub name: SharedString,
    /// The line under that.
    pub about: SharedString,
    /// What it is, at the end of the row.
    pub kind: SharedString,
    /// The picture before it.
    pub picture: OfferPicture,
    /// What Enter does.
    pub enter: OfferEnter,
    /// It can be started as administrator.
    pub elevates: bool,
    /// What Ctrl+C copies, if anything.
    pub copy: Option<SharedString>,
    /// The file that Alt+Enter shows, if there is one.
    pub file: Option<PathBuf>,
}

/// Who offers.
pub trait Offering {
    /// The window has come up: what is offered may have changed since.
    fn shown(&self, cx: &mut App);

    /// What is offered for `typed`, best first. It runs with each key and mustn't wait for anything.
    fn at_once(&self, typed: &str, cx: &mut App) -> Vec<Offer>;

    /// What has to be worked out for `typed` and goes before all else, if anything.
    fn worked_out(&self, typed: &str, cx: &mut App) -> Task<Option<Offer>>;

    /// Starts the offer that has `key`, as administrator if `elevated`. The window has been put away.
    fn start(&self, key: &str, elevated: bool, cx: &mut App);
}

/// Who offers in this app. Set again, it says that there is more to offer than before.
pub struct Offered(pub Rc<dyn Offering>);

impl Global for Offered {}

/// Who offers, if anyone does.
pub(super) fn offered(cx: &App) -> Option<Rc<dyn Offering>> {
    cx.try_global::<Offered>().map(|offered| offered.0.clone())
}
