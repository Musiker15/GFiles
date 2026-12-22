//! Files' tags as Glint's marks. Only a label has a color in Glint, and an item has one label and any number of tags:
//! each of Files' tags becomes a label, an item's first tag its label and the others its tags, by the same names.

use crate::{Source, Tag, Tagged, follow::follow};
use glint_core::host::async_runtime::{JoinError, spawn_blocking};
use glint_core::marks::{ImportOptions, ImportPlan, import_plan_of};
use glint_model::marks::lines::{Export, Line};
use glint_model::marks::{Label, Marks};
use glint_model::paths::into_text;
use std::collections::{HashMap, HashSet};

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
    /// For Glint's import.
    pub plan: ImportPlan,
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
    let tagged = source.tagged.clone().unwrap_or_default();
    let followed = spawn_blocking(move || follow(tagged)).await?;
    let Marked { export, unknown } = to_export(&source.tags, &followed.tagged);
    let options = ImportOptions {
        have,
        ..ImportOptions::default()
    };
    Ok(Planned {
        plan: import_plan_of(source.from.clone(), export, options).await?,
        no_longer: followed.no_longer,
        unknown,
    })
}
