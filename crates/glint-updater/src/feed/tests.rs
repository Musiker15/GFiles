use super::*;
use crate::tests::{manifest_for, version};

#[test]
fn versions_compare_as_semver_says() {
    assert!(version("0.10.0") > version("0.9.5"));
    assert_eq!(version("v1.0.0"), version("1.0.0"));
    assert!(version("1.0.0") > version("1.0.0-beta.2"));
    assert!(version("1.0.0-beta.10") > version("1.0.0-beta.2"));
    assert!(version("1.0.0-beta") > version("1.0.0-alpha"));
    assert_eq!(version("1.0.0+build.5"), version("1.0.0"));
    assert!(version("2.0.0") > version("1.99.99"));
}

#[test]
fn versions_that_are_not_versions_do_not_parse() {
    for bad in ["", "v", "1.2", "1..2", "1.2.x", "latest", "1.0.0-", "1.0.0-a..b", "-1"] {
        assert!(parse_version(bad).is_none(), "{bad:?} parsed");
    }
}

#[test]
fn the_manifest_release_does_writes_is_read() {
    let release = parse_manifest(&manifest_for("0.10.0", "c2ln"), X64).expect("a manifest");
    assert_eq!(release.version, "0.10.0");
    assert_eq!(
        release.notes.as_deref(),
        Some("https://github.com/shadijhade/glint/releases/tag/v0.10.0")
    );
    let installer = release.installer.expect("an installer for windows-x86_64");
    assert_eq!(installer.signature, "c2ln");
    assert_eq!(
        installer.url,
        "https://github.com/shadijhade/glint/releases/download/v0.10.0/Glint_0.10.0_x64-setup.exe"
    );
}

#[test]
fn a_pc_with_an_arm_processor_gets_the_one_for_it_where_there_is_one() {
    let url = |text: &str, targets: &[&str]| {
        let release = parse_manifest(text, targets).expect("a manifest");
        release.installer.expect("an installer").url
    };
    let both = r#"{"version":"1.2.3","platforms":{
            "windows-x86_64":{"signature":"s","url":"https://x/x64.exe"},
            "windows-aarch64":{"signature":"s","url":"https://x/arm64.exe"}}}"#;
    assert_eq!(url(both, X64), "https://x/x64.exe");
    assert_eq!(url(both, ARM64), "https://x/arm64.exe");
    let old = r#"{"version":"1.2.3","platforms":{"windows-x86_64":{"signature":"s","url":"https://x/x64.exe"}}}"#;
    assert_eq!(url(old, ARM64), "https://x/x64.exe");
    let only_arm =
        r#"{"version":"1.2.3","platforms":{"windows-aarch64":{"signature":"s","url":"https://x/arm64.exe"}}}"#;
    assert!(parse_manifest(only_arm, X64).expect("read").installer.is_none());
}

#[test]
fn a_copy_for_x64_on_an_arm_pc_becomes_one_for_arm_unless_someone_went_back() {
    let (never, had): (fn() -> bool, fn() -> bool) = (|| false, || true);
    assert_eq!(targets_of(false, true, never), ARM64);
    assert_eq!(targets_of(false, true, had), X64);
    assert_eq!(targets_of(true, true, had), ARM64);
    assert_eq!(targets_of(false, false, never), X64);
}

#[test]
fn the_manifest_prefers_the_nsis_target_and_reads_the_dynamic_format() {
    let both = r#"{"version":"1.2.3","platforms":{
            "windows-x86_64":{"signature":"plain","url":"https://x/plain.exe"},
            "windows-x86_64-nsis":{"signature":"nsis","url":"https://x/nsis.exe"}}}"#;
    assert_eq!(
        parse_manifest(both, X64)
            .expect("read")
            .installer
            .expect("installer")
            .signature,
        "nsis"
    );
    let dynamic = r#"{"version":"v1.2.3","url":"https://x/a.exe","signature":"sig"}"#;
    let release = parse_manifest(dynamic, X64).expect("read");
    assert_eq!(release.version, "1.2.3");
    assert_eq!(release.installer.expect("installer").url, "https://x/a.exe");
}

#[test]
fn a_manifest_without_an_installer_for_this_pc_or_over_http_has_none() {
    let other = r#"{"version":"1.2.3","platforms":{"darwin-aarch64":{"signature":"s","url":"https://x/a.tar.gz"}}}"#;
    assert!(parse_manifest(other, X64).expect("read").installer.is_none());
    let insecure = r#"{"version":"1.2.3","platforms":{"windows-x86_64":{"signature":"s","url":"http://x/a.exe"}}}"#;
    assert!(parse_manifest(insecure, X64).expect("read").installer.is_none());
    let unsigned = r#"{"version":"1.2.3","platforms":{"windows-x86_64":{"signature":" ","url":"https://x/a.exe"}}}"#;
    assert!(parse_manifest(unsigned, X64).expect("read").installer.is_none());
}

#[test]
fn a_manifest_that_is_not_one_is_an_error() {
    assert!(parse_manifest("not json", X64).is_err());
    assert!(parse_manifest(r#"{"notes":"x"}"#, X64).is_err());
    assert!(parse_manifest(r#"{"version":"soon"}"#, X64).is_err());
}

#[test]
fn notes_that_are_an_address_are_not_shown_as_text() {
    assert_eq!(notes_text("https://github.com/shadijhade/glint/releases/tag/v1"), None);
    assert_eq!(notes_text("  "), None);
    assert_eq!(notes_text("Faster search\nBug fixes"), Some("Faster search\nBug fixes"));
}
