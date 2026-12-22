//! Files' tags as Glint's marks. Only a label has a color in Glint, and an item has one label and any number of tags:
//! each of Files' tags becomes a label, an item's first tag its label and the others its tags, by the same names.

use crate::follow::{Followed, follow, root_of};
use crate::{Source, Tag, Tagged};
use glint_core::host::async_runtime::{JoinError, spawn_blocking};
use glint_core::marks::{At, ImportOptions, ImportPlan, Planned as PlanItem, import_plan_of};
use glint_model::marks::lines::{Export, Line};
use glint_model::marks::{Label, Marks};
use glint_model::paths::into_text;
use std::collections::{HashMap, HashSet};
use std::mem::take;
use std::path::Path;

/// Files' tags and what has them, as Glint's import takes them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Marked {
    /// Each line names its item by the whole path.
    pub export: Export,
    /// Items with a tag Files doesn't have any more.
    pub unknown: usize,
}

/// What importing the tags would do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Planned {
    /// For Glint's import. Each item is where the plan says and has the tag there, or its drive isn't connected.
    pub plan: ImportPlan,
    /// Items another program moved, found where they are now.
    pub moved: usize,
    /// Items that are gone. They get nothing.
    pub not_found: usize,
    /// Items in Files' list that have no tag any more.
    pub no_longer: usize,
    /// Items with a tag Files doesn't have any more.
    pub unknown: usize,
}

/// The marks each of `tagged` gets.
#[must_use]
pub fn to_export(tags: &[Tag], tagged: &[Tagged]) -> Marked {
    let mut labels: Vec<Label> = Vec::new();
    let mut names: HashMap<&str, String> = HashMap::new();
    for tag in tags {
        let name = tag.name.trim();
        if name.is_empty() {
            continue;
        }
        let same = labels
            .iter()
            .find(|label| label.name.to_lowercase() == name.to_lowercase());
        let name = same.map_or_else(|| name.to_owned(), |label| label.name.clone());
        if same.is_none() {
            labels.push(Label {
                name: name.clone(),
                color: tag.color,
                was: Vec::new(),
            });
        }
        names.entry(&tag.uid).or_insert(name);
    }

    let (mut lines, mut unknown) = (Vec::new(), 0);
    for item in tagged {
        let mut seen = HashSet::new();
        let mut has = item
            .uids
            .iter()
            .filter_map(|uid| names.get(uid.as_str()))
            .filter(|name| seen.insert(name.as_str()))
            .cloned();
        let label = has.next();
        let tags = has.collect();
        if item.uids.iter().any(|uid| !names.contains_key(uid.as_str())) {
            unknown += 1;
        }
        if label.is_some() {
            lines.push(Line {
                name: into_text(&item.path),
                marks: Marks {
                    label,
                    tags,
                    comment: None,
                },
                ..Line::default()
            });
        }
    }
    Marked {
        export: Export { labels, lines },
        unknown,
    }
}

/// Plans what `source`'s tags become next to the labels Glint has (`have`). What an item has already stays. Without
/// the list of tagged items only the labels come. Only reads.
///
/// # Errors
///
/// When the task fails.
pub async fn plan(source: &Source, have: Vec<Label>) -> Result<Planned, JoinError> {
    plan_with(source, have, follow).await
}

/// [`plan`] with what follows the items given.
///
/// # Errors
///
/// When the task fails.
pub(crate) async fn plan_with<F>(source: &Source, have: Vec<Label>, follow: F) -> Result<Planned, JoinError>
where
    F: Fn(Vec<Tagged>) -> Followed + Clone + Send + 'static,
{
    let mut again = true;
    loop {
        let (tagged, follow) = (source.tagged.clone().unwrap_or_default(), follow.clone());
        let followed = spawn_blocking(move || follow(tagged)).await?;
        let Marked { export, unknown } = to_export(&source.tags, &followed.tagged);
        let options = ImportOptions {
            have: have.clone(),
            ..ImportOptions::default()
        };
        let mut plan = import_plan_of(source.from.clone(), export, options).await?;
        // Nobody looked at the items of a drive that was silent.
        let unseen =
            |item: &PlanItem| root_of(Path::new(&item.path)).is_none_or(|root| followed.silent.contains(&root));
        // A disk that had to spin up answers by now.
        if take(&mut again) && plan.items.iter().any(|item| unseen(item) && item.at != At::Away) {
            continue;
        }
        let planned = plan.items.len();
        plan.items.retain(|item| match item.at {
            At::Away => true,
            At::Here => !unseen(item),
            // Where the index saw it go, which says nothing about its tag, or nowhere: whatever comes to that path
            // later would get the marks.
            At::Moved { .. } | At::Missing => false,
        });
        return Ok(Planned {
            not_found: followed.not_found + (planned - plan.items.len()),
            plan,
            moved: followed.moved,
            no_longer: followed.no_longer,
            unknown,
        });
    }
}
