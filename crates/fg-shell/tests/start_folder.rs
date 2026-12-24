//! Leaving the folder the app was started in. A test program of its own, as the current folder is the whole process's.

#![expect(clippy::missing_panics_doc, reason = "a test fails by a panic")]

/// Windows lets nobody rename a folder that a process has as its current one, and a program gets that folder from the one
/// that starts it: an app opened from GFiles kept GFiles' own folder from being replaced by a new version.
#[test]
fn the_folder_it_was_started_in_can_be_renamed() {
    let parent = std::env::temp_dir().join(format!("fg-start-folder-{}", std::process::id()));
    let (started, renamed) = (parent.join("GFiles"), parent.join("GFiles.old"));
    std::fs::create_dir_all(&started).expect("the folder is made");
    std::env::set_current_dir(&started).expect("the folder is the current one");
    std::fs::rename(&started, &renamed).expect_err("Windows holds on to the current folder");

    fg_shell::leave_the_start_folder();

    let home = std::env::home_dir().expect("a user has a folder");
    assert_eq!(std::env::current_dir().expect("a current folder"), home);
    std::fs::rename(&started, &renamed).expect("nothing holds on to the folder");
    std::fs::remove_dir_all(&parent).expect("the folder is removed");
}
