//! The buttons of the toolbar, as Files keeps them (`CustomToolbarItems`) and GFiles too: for each occasion what is
//! there, in order. It is one shape in both files, so that one reader does.

use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

/// The occasions, by Files' names, in the order they are listed. The first is always there. Of the others those are that
/// fit what is selected, and the last where none does.
pub const OCCASIONS: [&str; 11] = [
    ALWAYS,
    "ArchiveFiles",
    "BatchFiles",
    "PowerShellFiles",
    "ImageFiles",
    "MediaFiles",
    "FontFiles",
    "DriverFiles",
    "CertificateFiles",
    "RecycleBin",
    OTHERWISE,
];
/// The one that is always there.
pub const ALWAYS: &str = "AlwaysVisible";
/// The one for whatever no other one is for.
pub const OTHERWISE: &str = "OtherContexts";

/// What Files calls a line between two buttons.
const LINE: &str = "Separator";
/// An occasion has no more than this. A file with more is broken.
pub const MOST: usize = 100;

/// What a place in the toolbar holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stands {
    /// The button of a command, by its name.
    Command(String),
    /// The button of a menu with several, by the name of the group.
    Group(String),
    /// A line.
    Line,
}

/// One place in the toolbar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolItem {
    /// What it is.
    pub stands: Stands,
    /// Whether its picture is there.
    pub icon: bool,
    /// Whether its name is there.
    pub label: bool,
}

impl ToolItem {
    /// `stands` with a picture alone.
    #[must_use]
    pub fn new(stands: Stands) -> Self {
        Self {
            stands,
            icon: true,
            label: false,
        }
    }

    fn command(name: &str) -> Self {
        Self::new(Stands::Command(name.to_owned()))
    }

    fn group(name: &str) -> Self {
        Self::new(Stands::Group(name.to_owned())).named()
    }

    fn named(self) -> Self {
        Self { label: true, ..self }
    }
}

/// The buttons for each occasion. One without any may be missing.
pub type Toolbar = BTreeMap<String, Vec<ToolItem>>;

/// What Files has before anyone changes it (`Data/Items/ToolbarSections.cs`).
#[must_use]
pub fn first_toolbar() -> Toolbar {
    let named = |name: &str| ToolItem::command(name).named();
    let of = |occasion: &str, items: Vec<ToolItem>| (occasion.to_owned(), items);
    let mut always = vec![ToolItem::group("NewItem"), ToolItem::new(Stands::Line)];
    always.extend(
        [
            "CutItem",
            "CopyItem",
            "PasteItem",
            "Rename",
            "ShareItem",
            "DeleteItem",
            "OpenProperties",
        ]
        .map(ToolItem::command),
    );
    BTreeMap::from([
        of(ALWAYS, always),
        of("ArchiveFiles", vec![ToolItem::group("Extract")]),
        of("BatchFiles", vec![named("EditInNotepad")]),
        of("PowerShellFiles", vec![named("RunWithPowershell")]),
        of(
            "ImageFiles",
            vec![ToolItem::group("SetAs"), named("RotateLeft"), named("RotateRight")],
        ),
        of("MediaFiles", vec![named("PlayAll")]),
        of("FontFiles", vec![named("InstallFont")]),
        of("DriverFiles", vec![named("InstallInfDriver")]),
        of("CertificateFiles", vec![named("InstallCertificate")]),
        of(
            "RecycleBin",
            ["EmptyRecycleBin", "RestoreAllRecycleBin", "RestoreRecycleBin"]
                .map(named)
                .to_vec(),
        ),
    ])
}

/// The toolbar that `value` holds. None where it is none. An occasion that isn't known and a place that makes no sense
/// are passed over.
#[must_use]
pub fn read_toolbar(value: &Value) -> Option<Toolbar> {
    let all = value.as_object()?;
    let of = |occasion: &&str| {
        let items = all.get(*occasion)?.as_array()?;
        let items = items.iter().filter_map(item).take(MOST).collect();
        Some(((*occasion).to_owned(), items))
    };
    Some(OCCASIONS.iter().filter_map(of).collect())
}

fn item(value: &Value) -> Option<ToolItem> {
    let name = |key: &str| {
        value
            .get(key)?
            .as_str()
            .filter(|name| !name.is_empty())
            .map(String::from)
    };
    let flag = |key: &str, own: bool| value.get(key).and_then(Value::as_bool).unwrap_or(own);
    let stands = match (name("CommandCode"), name("CommandGroup")) {
        (Some(code), _) if code == LINE => return Some(ToolItem::new(Stands::Line)),
        (Some(code), _) => Stands::Command(code),
        (None, Some(group)) => Stands::Group(group),
        (None, None) => return None,
    };
    let label = flag("ShowLabel", false);
    // A button with neither would be nothing to see.
    let icon = flag("ShowIcon", true) || !label;
    Some(ToolItem { stands, icon, label })
}

/// `toolbar` as it is kept.
#[must_use]
pub fn write_toolbar(toolbar: &Toolbar) -> Value {
    let item = |item: &ToolItem| {
        let (key, name) = match &item.stands {
            Stands::Command(code) => ("CommandCode", code.as_str()),
            Stands::Group(group) => ("CommandGroup", group.as_str()),
            Stands::Line => ("CommandCode", LINE),
        };
        let mut all = Map::new();
        all.insert(key.into(), name.into());
        all.insert("ShowIcon".into(), item.icon.into());
        all.insert("ShowLabel".into(), item.label.into());
        Value::Object(all)
    };
    let all = toolbar.iter().map(|(occasion, items)| {
        let items: Vec<Value> = items.iter().map(item).collect();
        (occasion.clone(), json!(items))
    });
    Value::Object(all.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_toolbar_comes_back_as_it_was_kept() {
        let first = first_toolbar();
        assert_eq!(read_toolbar(&write_toolbar(&first)), Some(first));
        // Someone took everything out.
        let none = Toolbar::from([(ALWAYS.to_owned(), Vec::new())]);
        assert_eq!(read_toolbar(&write_toolbar(&none)), Some(none));
    }

    #[test]
    fn it_is_read_as_files_writes_it() {
        let read = read_toolbar(&json!({
            "AlwaysVisible": [
                {"CommandCode": null, "CommandGroup": "NewItem", "ShowIcon": true, "ShowLabel": true},
                {"CommandCode": "Separator", "CommandGroup": null, "ShowIcon": false, "ShowLabel": false},
                {"CommandCode": "CutItem", "ShowIcon": false, "ShowLabel": false},
                {"CommandCode": "CopyItem", "ShowIcon": false, "ShowLabel": true},
                {"CommandCode": ""}, 7, null, {},
            ],
            "ImageFiles": "none",
            "Tomorrow": [{"CommandCode": "CutItem"}],
        }));
        let cut = ToolItem::command("CutItem");
        let copy = ToolItem {
            icon: false,
            ..ToolItem::command("CopyItem").named()
        };
        let wanted = vec![ToolItem::group("NewItem"), ToolItem::new(Stands::Line), cut, copy];
        assert_eq!(read, Some(Toolbar::from([(ALWAYS.to_owned(), wanted)])));
        for none in [json!(null), json!([]), json!("x")] {
            assert_eq!(read_toolbar(&none), None);
        }
        let many = vec![json!({"CommandCode": "CutItem"}); 5000];
        let read = read_toolbar(&json!({ "AlwaysVisible": many })).unwrap();
        assert_eq!(read[ALWAYS].len(), MOST);
    }
}
