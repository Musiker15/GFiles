//! What the columns are called, those of Windows' properties among them.
//!
//! Windows knows more than a thousand properties, and says their names in the person's language. They are read once, in
//! the background, the first time a column of one is shown or all of them are offered.

use super::RowFacts;
use crate::i18n;
use crate::kit::prelude::*;
use glint_core::props::Known;
use glint_model::columns::ColumnId;
use glint_model::props::PropId;
use std::sync::Arc;

/// The properties Windows knows, as far as that has been asked.
#[derive(Default)]
pub(super) enum Names {
    #[default]
    Unasked,
    Asked,
    /// None where Windows didn't say.
    Read(Option<Arc<[Known]>>),
}

impl RowFacts {
    /// Reads the properties Windows knows, unless that was asked before.
    pub fn ask_catalog(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.names, Names::Unasked) {
            return;
        }
        self.names = Names::Asked;
        let read = self.source.catalog();
        let runner = self.runner;
        cx.spawn(async move |this, cx| {
            let known = runner.run(read).await.ok().filter(|known| !known.is_empty());
            this.update(cx, |this, cx| {
                this.names = Names::Read(known);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The properties Windows knows, once they are read.
    #[must_use]
    pub fn catalog(&self) -> Option<&Arc<[Known]>> {
        match &self.names {
            Names::Read(known) => known.as_ref(),
            Names::Unasked | Names::Asked => None,
        }
    }

    /// What Windows says of the property `id`.
    #[must_use]
    pub fn known(&self, id: PropId) -> Option<&Known> {
        self.catalog()?.iter().find(|known| known.name == id.name())
    }

    /// Whether Windows doesn't know the property `id`, such as one of a program that isn't installed any more. Until
    /// its names are read, it may.
    #[must_use]
    pub fn is_unknown(&self, id: PropId) -> bool {
        self.catalog().is_some() && self.known(id).is_none()
    }
}

/// What the column `id` is called.
#[must_use]
pub fn column_name(id: ColumnId, cx: &App) -> SharedString {
    let ColumnId::Property(prop) = id else {
        return i18n::translate(id.def().label);
    };
    let label = super::try_shared(cx).and_then(|facts| facts.read(cx).known(prop).map(|known| known.label.clone()));
    let own = || {
        glint_core::props::own(prop).and_then(|own| (own.known)().into_iter().find(|known| known.name == prop.name()))
    };
    let label = label.or_else(|| own().map(|known| known.label));
    // Until Windows has said it: the end of the name programs use.
    let short = || prop.name().rsplit('.').next().unwrap_or_default().to_owned();
    label.unwrap_or_else(short).into()
}
