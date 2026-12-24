//! Names someone types: of branches, and where a repository is cloned from. They end up on a command line, so nothing
//! gets there that `git` would take for one of its options, or as a way to start a program.

/// Whether a branch can be called `name` (`git check-ref-format --branch`).
#[must_use]
pub fn is_branch_name(name: &str) -> bool {
    let forbidden = |letter: char| letter.is_ascii_control() || " ~^:?*[\\".contains(letter);
    let part = |part: &str| {
        let lock = part.strip_suffix(".lock").is_some();
        !part.is_empty() && !part.starts_with('.') && !lock
    };
    !name.starts_with('-')
        && !["@", "HEAD"].contains(&name)
        && !name.ends_with('.')
        && !name.contains("..")
        && !name.contains("@{")
        && !name.contains(forbidden)
        && name.split('/').all(part)
}

/// What to clone, from what someone typed or pasted: an address by `https`, `http`, `ssh` or `git`, one as in
/// `git@example.org:me/it.git`, and `github.com/me/it` with whatever a page of it has after that. `None` for anything
/// else, among it paths and the addresses that name a program.
#[must_use]
pub fn address(typed: &str) -> Option<String> {
    let typed = typed.trim();
    if typed.is_empty() || typed.starts_with('-') || typed.contains(|c: char| c.is_whitespace() || c.is_control()) {
        return None;
    }
    if let Some((scheme, rest)) = typed.split_once("://") {
        let known = ["https", "http", "ssh", "git"];
        let known = known.iter().any(|known| scheme.eq_ignore_ascii_case(known));
        // A host that begins with a dash would be an option of `ssh`.
        let host = rest.rsplit_once('@').map_or(rest, |(_, host)| host);
        if !known || rest.starts_with(['-', '/']) || host.starts_with('-') || !rest.contains('/') {
            return None;
        }
        return Some(of_a_page(typed).unwrap_or_else(|| typed.to_owned()));
    }
    if let Some((host, path)) = typed.split_once(':') {
        let (_, host) = host.split_once('@')?;
        let plain = !host.is_empty() && !host.starts_with('-') && !path.is_empty() && !path.starts_with([':', '-']);
        return plain.then(|| typed.to_owned());
    }
    of_a_page(&format!("https://{typed}"))
}

/// The repository that a page of GitHub or GitLab belongs to.
fn of_a_page(address: &str) -> Option<String> {
    let rest = address
        .strip_prefix("https://")
        .or_else(|| address.strip_prefix("http://"))?;
    let rest = rest.strip_prefix("www.").unwrap_or(rest);
    let mut parts = rest.split(['/', '?', '#']);
    let host = parts.next()?;
    let (owner, name) = (parts.next()?, parts.next()?);
    let known = ["github.com", "gitlab.com"]
        .iter()
        .any(|known| host.eq_ignore_ascii_case(known));
    // GitLab has groups in groups: more parts belong to the address there until its pages begin with `-`.
    let whole =
        host.eq_ignore_ascii_case("github.com") || parts.next().is_none_or(|next| next == "-" || next.is_empty());
    (known && whole && !owner.is_empty() && !name.is_empty()).then(|| format!("https://{host}/{owner}/{name}"))
}

/// The folder a repository from `address` is cloned into, called as Git does.
#[must_use]
pub fn name_of_address(address: &str) -> Option<String> {
    let last = address.trim_end_matches('/').rsplit(['/', ':']).next()?;
    let name = last.strip_suffix(".git").unwrap_or(last);
    let forbidden = |letter: char| letter.is_control() || "<>:\"/\\|?*".contains(letter);
    let good = !name.is_empty() && !name.contains(forbidden) && !name.ends_with(['.', ' ']) && !name.starts_with('-');
    good.then(|| name.to_owned())
}
