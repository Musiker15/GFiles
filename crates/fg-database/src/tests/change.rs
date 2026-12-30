//! What is gathered before it is written, and the steps back.

use super::*;
use std::collections::BTreeMap;

fn row(number: i64) -> RowId {
    RowId::There(Key(vec![Value::Integer(number)]))
}

fn text(text: &str) -> Value {
    Value::Text(text.into())
}

fn set(of: i64, column: usize, before: &str, now: &str) -> Set {
    Set {
        row: row(of),
        column,
        before: text(before),
        now: text(now),
    }
}

fn now(changes: &Changes, of: &RowId, column: usize) -> Option<Value> {
    match changes.of("t")?.of(of)? {
        RowChange::Cells(cells) => cells.get(&column).map(|change| change.now.clone()),
        RowChange::Added(cells) => cells.get(&column).cloned(),
        RowChange::Deleted(_) => None,
    }
}

#[test]
fn a_cell_that_is_as_it_was_is_no_change() {
    let mut changes = Changes::default();
    changes.edit("t", vec![set(1, 0, "a", "a")], Vec::new());
    assert!(changes.is_empty() && !changes.can_undo());
    changes.edit("t", vec![set(1, 0, "a", "b")], Vec::new());
    // What the window takes for the content by now doesn't count.
    changes.edit("t", vec![set(1, 0, "b", "c")], Vec::new());
    assert_eq!((changes.count(), now(&changes, &row(1), 0)), (1, Some(text("c"))));
    changes.edit("t", vec![set(1, 0, "c", "a")], Vec::new());
    assert!(changes.is_empty(), "it is what the database has");
    assert_eq!(changes.tables().count(), 0);
    changes.undo();
    assert_eq!(now(&changes, &row(1), 0), Some(text("c")));
}

#[test]
fn a_row_is_known_as_it_was_when_it_was_changed_first() {
    let mut changes = Changes::default();
    let key = |of| match row(of) {
        RowId::There(key) => key,
        RowId::New(_) => unreachable!("it is there"),
    };
    changes.edit("t", vec![set(1, 0, "a", "b")], Vec::new());
    assert_eq!(changes.of("t").expect("a table").unseen(), [key(1)]);
    changes.saw("t", [(key(1), 5)]);
    changes.edit("t", vec![set(1, 1, "a", "b")], Vec::new());
    changes.saw("t", [(key(1), 6)]);
    let seen = |changes: &Changes| changes.of("t").and_then(|changes| changes.seen(&key(1)));
    assert_eq!(seen(&changes), Some(5));
    // Once it is as it was, someone else may change it before it is changed here again.
    changes.undo();
    changes.undo();
    changes.edit("t", vec![set(1, 0, "a", "c")], Vec::new());
    assert_eq!(seen(&changes), None);
    changes.saw("t", [(key(1), 7)]);
    assert_eq!(seen(&changes), Some(7));
}

#[test]
fn the_steps_of_a_table_that_is_another_one_are_forgotten() {
    let mut changes = Changes::default();
    changes.edit("t", vec![set(1, 0, "a", "b")], Vec::new());
    changes.edit("u", vec![set(1, 0, "a", "b")], Vec::new());
    changes.edit("t", vec![set(1, 0, "b", "a")], Vec::new());
    changes.edit("t", vec![set(2, 0, "a", "b")], Vec::new());
    changes.undo();
    changes.forget("t");
    assert!(!changes.can_redo());
    assert_eq!(changes.undo().as_deref(), Some("u"));
    assert!(!changes.can_undo());
}

#[test]
fn every_step_can_be_taken_back_and_again() {
    let mut changes = Changes::default();
    changes.edit(
        "t",
        vec![set(1, 0, "a", "b"), set(1, 1, "x", "y"), set(2, 0, "a", "b")],
        Vec::new(),
    );
    let new = changes.edit(
        "t",
        Vec::new(),
        vec![BTreeMap::from([(0, text("new"))]), BTreeMap::new()],
    );
    changes.delete("t", vec![(row(1), 7), (new[1].clone(), 0)]);
    let all = changes.of("t").cloned().expect("changes");
    assert_eq!(all.of(&row(1)), Some(&RowChange::Deleted(7)));
    assert_eq!(
        (changes.count(), all.added().collect::<Vec<_>>()),
        (3, vec![new[0].clone()])
    );
    // A row that is deleted can't be written in.
    changes.edit("t", vec![set(1, 0, "a", "z")], Vec::new());
    assert_eq!(changes.of("t"), Some(&all));

    assert_eq!(changes.undo().as_deref(), Some("t"));
    assert_eq!(now(&changes, &row(1), 1), Some(text("y")));
    assert_eq!(
        changes.of("t").map(|t| t.added().collect::<Vec<_>>()),
        Some(new.clone())
    );
    changes.undo();
    changes.undo();
    assert!(changes.is_empty() && !changes.can_undo() && changes.undo().is_none());
    while changes.redo().is_some() {}
    assert_eq!(changes.of("t"), Some(&all));
    // Another step ends what could be taken again.
    changes.undo();
    changes.revert("t", vec![row(2)]);
    assert!(!changes.can_redo());
    assert_eq!(now(&changes, &row(2), 0), None);
}

#[test]
fn keys_of_any_kind_tell_rows_apart() {
    let key = |value| RowId::There(Key(vec![value]));
    let keys = [
        key(Value::Integer(1)),
        key(Value::Real(1.0)),
        key(Value::Real(f64::NAN)),
        key(text("1")),
        key(Value::Blob(b"1".to_vec(), 1)),
        key(Value::Null),
    ];
    let mut changes = Changes::default();
    changes.delete("t", keys.iter().cloned().zip(0..).collect());
    changes.delete("t", keys.iter().cloned().zip(0..).collect());
    assert_eq!(changes.count(), keys.len());
}
