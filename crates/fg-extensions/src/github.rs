//! The address of an extension on GitHub, as someone copies it from the browser.

use crate::Error;
use crate::manifest::is_inside;
use std::fmt;

/// The server GitHub gives zips out from.
pub(crate) const ZIPS: &str = "codeload.github.com";

/// A repository, and which folder of it at which state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address {
    owner: String,
    repository: String,
    /// A branch, tag or commit. None for the branch GitHub shows.
    state: Option<String>,
    /// The folder with the extension. Empty for the first one that has a manifest.
    pub(crate) inside: String,
}

/// Whether `text` can be a name on GitHub, and nothing that means more in an address.
fn is_name(text: &str) -> bool {
    let fits = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
    !text.is_empty() && text.len() <= 100 && text.chars().all(fits) && !text.chars().all(|c| c == '.')
}

/// `text` with its `%20` and the like as what they stand for. None when they stand for no text.
fn decoded(text: &str) -> Option<String> {
    let mut parts = text.split('%');
    let mut bytes = parts.next()?.as_bytes().to_vec();
    for part in parts {
        let (code, rest) = part.split_at_checked(2)?;
        bytes.push(u8::from_str_radix(code, 16).ok()?);
        bytes.extend_from_slice(rest.as_bytes());
    }
    String::from_utf8(bytes).ok()
}

impl Address {
    /// Reads `https://github.com/owner/repository`, also with `/tree/branch/folder` behind it, or `owner/repository`.
    ///
    /// # Errors
    ///
    /// When it is something else.
    pub fn parse(text: &str) -> Result<Self, Error> {
        let text = text.trim().split(['?', '#']).next().unwrap_or("");
        let bare = ["https://", "http://"]
            .iter()
            .find_map(|scheme| text.strip_prefix(scheme));
        let rest = match bare {
            Some(rest) => {
                let rest = rest.strip_prefix("www.").unwrap_or(rest);
                rest.strip_prefix("github.com/").ok_or(Error::NotGitHub)?
            }
            None => text.strip_prefix("github.com/").unwrap_or(text),
        };
        let mut parts = rest.trim_end_matches('/').split('/');
        let (Some(owner), Some(repository)) = (parts.next(), parts.next()) else {
            return Err(Error::NotGitHub);
        };
        let repository = repository.strip_suffix(".git").unwrap_or(repository);
        let state = match (parts.next(), parts.next()) {
            (None, _) => None,
            (Some("tree"), Some(state)) => Some(state.to_owned()),
            _ => return Err(Error::NotGitHub),
        };
        // The browser writes a space as `%20`.
        let inside = decoded(&parts.collect::<Vec<_>>().join("/")).ok_or(Error::NotGitHub)?;
        let fits = is_name(owner) && is_name(repository) && state.as_deref().is_none_or(is_name);
        if !fits || (!inside.is_empty() && !is_inside(&inside)) {
            return Err(Error::NotGitHub);
        }
        Ok(Self {
            owner: owner.to_owned(),
            repository: repository.to_owned(),
            state,
            inside,
        })
    }

    /// Where its zip is.
    pub(crate) fn zip(&self) -> String {
        let state = self.state.as_deref().unwrap_or("HEAD");
        [
            "https://",
            ZIPS,
            "/",
            &self.owner,
            "/",
            &self.repository,
            "/zip/",
            state,
        ]
        .concat()
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "https://github.com/{}/{}", self.owner, self.repository)?;
        if let Some(state) = &self.state {
            write!(f, "/tree/{state}")?;
        }
        if !self.inside.is_empty() {
            let inside = self.inside.replace('%', "%25").replace(' ', "%20").replace('#', "%23");
            write!(f, "/{inside}")?;
        }
        Ok(())
    }
}
