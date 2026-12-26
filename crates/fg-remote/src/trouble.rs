//! What can go wrong, told apart by what rclone says, so the window can say what helps.

use std::io;

/// Why a connection doesn't work.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// rclone isn't installed.
    #[error("rclone isn't installed")]
    NoRclone,
    /// `WinFsp` isn't installed.
    #[error("WinFsp isn't installed")]
    NoWinFsp,
    /// The user name, the password or the key isn't right.
    #[error("the server refused the sign-in")]
    SignIn,
    /// The key file can't be read, or there is no private key in it.
    #[error("there is no private key in this file")]
    KeyFile,
    /// The key file has a password, and it isn't this one.
    #[error("the password doesn't open the key file")]
    KeyPassword,
    /// The server ended the sign-in before the right key came.
    #[error("the server stopped the sign-in after too many tries")]
    TooManyTries,
    /// The chosen key isn't one of the SSH agent's.
    #[error("the SSH agent doesn't have this key")]
    NotInAgent,
    /// The chosen file has no public key, or isn't there.
    #[error("there is no public key in this file")]
    NoPublicKey,
    /// The sign-in in the browser is no longer good, or there was none.
    #[error("the sign-in in the browser has run out")]
    SignInAgain,
    /// The key to the settings isn't in Credential Manager any more.
    #[error("Windows no longer has the key to this connection's password")]
    KeyIsGone,
    /// The server shows another key than before: its fingerprint now.
    #[error("the server has another key than before: {0}")]
    AnotherServerKey(String),
    /// rclone is too old to check a server's key.
    #[error("rclone is too old to check the server's key")]
    TooOld,
    /// There is no server of that name.
    #[error("there is no server of that name")]
    NoServer,
    /// It doesn't answer.
    #[error("the server doesn't answer")]
    NoAnswer,
    /// Its certificate isn't one that this PC trusts.
    #[error("this PC doesn't trust the server's certificate: {0}")]
    Certificate(String),
    /// The folder isn't there.
    #[error("the folder isn't there")]
    NoFolder,
    /// The drive letter is taken, or none is free.
    #[error("the drive letter is taken")]
    DriveTaken,
    /// There is already something in the folder's place.
    #[error("there is already something at {0}")]
    PlaceTaken(String),
    /// Another GFiles has it.
    #[error("another GFiles is using this connection")]
    InUse,
    /// This many files were changed here and haven't gone to the server yet.
    #[error("{0} files haven't gone to the server yet")]
    Unsent(usize),
    /// Somebody stopped it.
    #[error("stopped")]
    Stopped,
    /// Another thing rclone says.
    #[error("{0}")]
    Rclone(String),
    /// A download that didn't work.
    #[error(transparent)]
    Tool(#[from] glint_core::tools::Error),
    /// Windows' own reason.
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// What `said`, an error of rclone's, means.
pub(crate) fn from_rclone(said: &str) -> Error {
    let small = said.to_lowercase();
    let has = |all: &[&str]| all.iter().any(|one| small.contains(one));
    if has(&["host key mismatch", "knownhosts:"]) {
        let offered = said
            .split("fingerprint ")
            .nth(1)
            .and_then(|rest| rest.split([';', ' ']).next());
        return Error::AnotherServerKey(offered.unwrap_or_default().to_string());
    }
    if has(&["cannot find winfsp", "winfsp not found"]) {
        return Error::NoWinFsp;
    }
    if has(&[
        "invalid_grant",
        "empty token found",
        "couldn't fetch token",
        "token has been expired or revoked",
    ]) {
        return Error::SignInAgain;
    }
    if has(&["too many authentication failures"]) {
        return Error::TooManyTries;
    }
    if has(&["not found in the ssh-agent"]) {
        return Error::NotInAgent;
    }
    if has(&["failed to read public key", "failed to parse public key"]) {
        return Error::NoPublicKey;
    }
    if has(&["passphrase", "decryption password incorrect"]) {
        return Error::KeyPassword;
    }
    if has(&["failed to read private key", "failed to parse private key"]) {
        return Error::KeyFile;
    }
    if has(&[
        "unable to authenticate",
        "401 unauthorized",
        "530 ",
        "login incorrect",
        "login authentication failed",
        "couldn't read ssh agent",
        "invalid_access_token",
    ]) {
        return Error::SignIn;
    }
    if has(&["no such host", "name could not be resolved"]) {
        return Error::NoServer;
    }
    if has(&["x509:", "certificate"]) {
        return Error::Certificate(said.rsplit("x509: ").next().unwrap_or(said).to_string());
    }
    if has(&[
        "actively refused",
        "connection refused",
        "i/o timeout",
        "did not properly respond",
        "unreachable",
        "deadline exceeded",
    ]) {
        return Error::NoAnswer;
    }
    if has(&["directory not found", "404 not found"]) {
        return Error::NoFolder;
    }
    Error::Rclone(said.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_rclone_says_is_told_apart() {
        let of = |said: &str| from_rclone(said);
        let refused = "NewFs: couldn't connect SSH: ssh: handshake failed: ssh: unable to authenticate, attempted methods [none password], no supported methods remain";
        assert!(matches!(of(refused), Error::SignIn));
        let many = "NewFs: couldn't connect SSH: ssh: handshake failed: ssh: disconnect, reason 2: \"Too many authentication failures\"";
        assert!(matches!(of(many), Error::TooManyTries));
        assert!(matches!(
            of("private key not found in the ssh-agent"),
            Error::NotInAgent
        ));
        let missing =
            r"failed to read public key file: open C:\nothing.pub: The system cannot find the file specified.";
        assert!(matches!(of(missing), Error::NoPublicKey));
        assert!(matches!(
            of("failed to parse public key file: ssh: no key found"),
            Error::NoPublicKey
        ));
        let closed = "failed to parse private key file: ssh: this private key is passphrase protected";
        assert!(matches!(of(closed), Error::KeyPassword));
        let wrong = "failed to parse private key file: x509: decryption password incorrect";
        assert!(matches!(of(wrong), Error::KeyPassword));
        assert!(matches!(
            of("failed to parse private key file: ssh: no key found"),
            Error::KeyFile
        ));
        let other = "NewFs: couldn't connect SSH: ssh: handshake failed: sftp: host key mismatch for nas:22: server offered ssh-ed25519 key with fingerprint SHA256:CY1J; pinned fingerprints for this algorithm: SHA256:1PFP -- if";
        assert!(matches!(of(other), Error::AnotherServerKey(key) if key == "SHA256:CY1J"));
        let nowhere =
            "NewFs: failed to make FTP connection to \"x.invalid:21\": dial tcp: lookup x.invalid: no such host";
        assert!(matches!(of(nowhere), Error::NoServer));
        let closed = "dial tcp 127.0.0.1:1: connectex: No connection could be made because the target machine actively refused it.";
        assert!(matches!(of(closed), Error::NoAnswer));
        assert!(matches!(
            of("mount failed: cgofuse: cannot find winfsp"),
            Error::NoWinFsp
        ));
        assert!(matches!(
            of("oauth2: \"invalid_grant\" \"AADSTS70000\""),
            Error::SignInAgain
        ));
        assert!(
            matches!(of("tls: failed to verify certificate: x509: certificate signed by unknown authority"), Error::Certificate(why) if why == "certificate signed by unknown authority")
        );
        assert!(matches!(of(" else "), Error::Rclone(said) if said == "else"));
    }
}
