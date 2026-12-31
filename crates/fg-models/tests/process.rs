//! Models read in a real process of their own, which the example `model_worker` is here.

#![expect(clippy::missing_panics_doc, reason = "tests panic when they fail")]

use fg_models::{Error, Trouble, read_with};
use std::path::PathBuf;

/// The worker, which is an example of this crate.
fn worker() -> PathBuf {
    let own = std::env::current_exe().expect("this program");
    let mut places = own.ancestors().map(|above| above.join(r"examples\model_worker.exe"));
    let exe = places.find(|place| place.exists());
    exe.expect("cargo builds the examples for the tests")
}

/// A file called `name` with this `text`.
fn made(name: &str, text: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("fg-models-process-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder");
    let path = folder.join(name);
    std::fs::write(&path, text).expect("a file");
    path
}

#[test]
fn a_model_comes_out_of_its_process() {
    let path = made("Würfel é.obj", "v 0 0 0\nv 2 0 0\nv 2 5 0\nf 1 2 3\n");
    let model = read_with(&worker(), &path, || true).expect("it is one");
    assert_eq!((model.facts.triangles, model.facts.size), (1, [2., 0., 5.]));
    assert!(model.is_drawn());
    let none = read_with(&worker(), &path.with_file_name("none.obj"), || true).expect_err("it isn't there");
    assert!(matches!(none.trouble(), Some(Trouble::Io(Some(2), _))), "{none:?}");
    let _ = std::fs::remove_file(path);
}

#[test]
fn what_isnt_waited_for_ends() {
    // It takes long to find that all of it is in one place.
    let text = r#"{"scenes":[{"nodes":[0,0,0,0]}],"nodes":[{"mesh":0}],"meshes":[{"primitives":[{"attributes":{"POSITION":0}}]}],
        "accessors":[{"componentType":5126,"count":67108864,"type":"VEC3",
            "sparse":{"count":0,"indices":{"bufferView":0,"componentType":5121},"values":{"bufferView":0}}}],
        "bufferViews":[{"buffer":0,"byteLength":0}],"buffers":[{"uri":"data:;base64,"}]}"#;
    let path = made("much.gltf", text);
    let left = read_with(&worker(), &path, || false).expect_err("nobody waits");
    assert!(matches!(left, Error::Cancelled), "{left:?}");
    let _ = std::fs::remove_file(path);
    // A program that is no worker says nothing.
    let other = read_with(&std::env::current_exe().expect("this one"), &made("a.obj", ""), || true);
    assert!(matches!(other, Err(Error::Ended)), "{other:?}");
}
