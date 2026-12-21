//! GFiles.exe's icon and version info (resources/gfiles.rc), after `crates/glint/build.rs`. rg.exe and fd.exe get next
//! to the exe by building Glint, which copies them there.

use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=resources/gfiles.rc");
    println!("cargo:rerun-if-changed=resources/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("cargo sets OUT_DIR"));
    let resources = PathBuf::from("resources");
    let version = std::env::var("CARGO_PKG_VERSION").expect("cargo sets the version");
    // FILEVERSION wants four numbers: "0.10.0" becomes 0,10,0,0.
    let mut numbers = version
        .split(['.', '-', '+'])
        .map(|part| part.parse::<u16>().unwrap_or(0))
        .chain(std::iter::repeat(0));
    let [major, minor, patch] = [(); 3].map(|()| numbers.next().unwrap_or(0));
    let header =
        format!("#define GFILES_FILE_VERSION {major},{minor},{patch},0\n#define GFILES_VERSION_TEXT \"{version}\"\n");
    std::fs::write(out.join("gfiles-version.h"), header).expect("gfiles-version.h is written");
    embed_resource::compile(
        resources.join("gfiles.rc"),
        embed_resource::ParamsIncludeDirs([out.as_path(), resources.as_path()]),
    )
    .manifest_optional()
    .expect("resources/gfiles.rc compiles");
}
