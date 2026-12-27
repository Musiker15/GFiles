//! Why something wasn't made, as the two processes say it to each other.

use serde::{Deserialize, Serialize};

/// It.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum What {
    /// It isn't a PDF, whatever its name says.
    NotPdf,
    /// It can't be read.
    Damaged,
    /// It needs a password.
    Password {
        /// One was given.
        wrong: bool,
    },
    /// It opens, but its author allows changes only with another password.
    Restricted,
    /// It is locked in a way that isn't known here.
    Unsupported,
    /// Its parts take more memory than one gets.
    TooBig,
    /// The new password has characters that no PDF can have in one.
    BadPassword,
    /// None of the pages asked for, or one that it doesn't have.
    NoPages,
    /// What was made isn't smaller.
    NotSmaller,
}

/// It, and of which of the files.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Trouble {
    pub(crate) what: What,
    /// Its place among the files.
    pub(crate) file: usize,
}
