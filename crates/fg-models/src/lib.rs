//! 3D models to look at: STL, OBJ, 3MF, and glTF as text and packed (GLB).
//!
//! A model is read by a process of its own ([`read`]), which gets no more than so much memory and time and may write
//! nothing: what is in a file from the net can be made to do harm. What comes back is triangles alone, which are drawn on
//! the CPU ([`Model::draw`]). Nothing is loaded from the net, and of the files that a model names only those beside it.

#![forbid(unsafe_code)]
#![cfg_attr(
    test,
    expect(
        clippy::missing_panics_doc,
        clippy::missing_errors_doc,
        reason = "tests panic when they fail"
    )
)]

mod draw;
mod gltf;
mod obj;
mod run;
mod soup;
mod stl;
mod threemf;
mod trouble;
mod worker;

pub use draw::{Picture, View};
pub use run::{Error, TroubleError, read, read_with};
pub use soup::{Facts, MOST_TRIANGLES, Model, Unit};
pub use trouble::Trouble;
pub use worker::worker;

/// The endings of the files that may be a model.
pub const ENDINGS: [&str; 5] = ["stl", "obj", "3mf", "glb", "gltf"];
/// Those of them that are text.
pub const IN_TEXT: [&str; 2] = ["obj", "gltf"];
