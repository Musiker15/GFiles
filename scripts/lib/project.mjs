// What every release script needs to agree on, in one place: the app's name, where the repository is, the version
// (crates/fg-app's, the one GFiles.exe shows and the updater compares), the update key's public half and the Cargo
// target folder. The root Cargo.toml's [workspace.package] version is Glint's, which the instant search service compares.

import { existsSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";

/** The repository's root folder. */
export const root = resolve(import.meta.dirname, "..", "..");

/** Where releases are published. */
export const REPO = "https://github.com/Musiker15/GFiles";

/**
 * The processors a release is built for, by the name that its files have: Rust's name for it, and the one in latest.json
 * (crates/glint-updater/src/feed.rs).
 */
export const ARCHITECTURES = {
    x64: { target: "x86_64-pc-windows-msvc", feed: "windows-x86_64" },
    arm64: { target: "aarch64-pc-windows-msvc", feed: "windows-aarch64" },
};

/** The one that the scripts build and pack for: GFILES_ARCH, else this PC's. */
export const ARCH = process.env.GFILES_ARCH?.trim() || (process.arch === "arm64" ? "arm64" : "x64");
if (!ARCHITECTURES[ARCH]) throw new Error(`GFILES_ARCH is ${ARCH}, not one of ${Object.keys(ARCHITECTURES).join(", ")}.`);

/**
 * What a program in a release is made for. fd's release for ARM needs the Visual C++ runtime for ARM, which few PCs have, so
 * there it is the one for x64, which Windows translates.
 */
export const madeFor = (program) => (/(^|[\\/])fd\.exe$/.test(program) ? "x64" : ARCH);

/** Rust's name for it. */
export const TARGET = ARCHITECTURES[ARCH].target;

/** The app: its program is <APP>.exe, its setup <APP>_<version>_<architecture>-setup.exe, and latestName() for the links. */
export const APP = "GFiles";

/** The setup's name in the release of `version`. */
export const setupName = (version, arch = ARCH) => `${APP}_${version}_${arch}-setup.exe`;

/** The architecture in a setup's name. Undefined when it is no name of setupName. */
export const setupArch = (name) => Object.keys(ARCHITECTURES).find((arch) => name.endsWith(`_${arch}-setup.exe`));

// Those for x64 were there first, and links lead to them.
const suffix = (arch) => (arch === "x64" ? "" : `-${arch}`);

/** The setup's name in every release, for links that lead to the latest one. */
export const latestName = (arch = ARCH) => `${APP}-setup${suffix(arch)}.exe`;

/** The portable zip's name in every release. */
export const portableName = (arch = ARCH) => `${APP}-portable${suffix(arch)}.zip`;

/** The app's version. Its two crates have one of their own, which has to be the same, or this throws. */
export function appVersion() {
    const [app, shell] = ["fg-app", "fg-shell"].map((crate) => {
        const version = readFileSync(join(root, "crates", crate, "Cargo.toml"), "utf8").match(/\[package\][^[]*?\nversion\s*=\s*"(\d+\.\d+\.\d+)"/)?.[1];
        if (!version) throw new Error(`Couldn't read the version (x.y.z) from crates/${crate}/Cargo.toml.`);
        return version;
    });
    if (app !== shell) throw new Error(`crates/fg-app is ${app} and crates/fg-shell ${shell}: a release needs one version.`);
    return app;
}

/** Glint's version, in the root Cargo.toml's [workspace.package], or throws. The instant search service has it. */
export function workspaceVersion() {
    const manifest = readFileSync(join(root, "Cargo.toml"), "utf8");
    const version = manifest.match(/\[workspace\.package\][^[]*?\nversion\s*=\s*"(\d+\.\d+\.\d+)"/)?.[1];
    if (!version) throw new Error("Couldn't read [workspace.package] version (x.y.z) from Cargo.toml.");
    return version;
}

/** Where Cargo builds go: CARGO_TARGET_DIR, else target/ui (the folder this repository's builds use). */
export const targetDir = () => resolve(process.env.CARGO_TARGET_DIR ?? join(root, "target", "ui"));

/** The file whose PUBLIC_KEY the releases are signed with, which the app is built to trust. */
const KEY_FILE = join(root, "crates", "fg-shell", "src", "updates.rs");
/** The same for a person to find. */
export const KEY_PLACE = "PUBLIC_KEY in crates/fg-shell/src/updates.rs";

/**
 * The update key's public half, as the minisign box base64-encoded. Empty while there is no key. The committed one, unless GLINT_UPDATE_PUBKEY names another (a file, or the key itself): that is for dry
 * runs with a throwaway key, and what it signs is not an update any installed copy accepts.
 */
export function updatePubkey() {
    const given = process.env.GLINT_UPDATE_PUBKEY?.trim();
    if (given) return (existsSync(given) ? readFileSync(given, "utf8") : given).trim();
    const key = readFileSync(KEY_FILE, "utf8").match(/const PUBLIC_KEY: &str = "([^"]*)"/)?.[1];
    if (key === undefined) throw new Error(`Couldn't read ${KEY_PLACE}.`);
    return key;
}

/** Whether the public key in use is the committed one. */
export const usesCommittedPubkey = () => !process.env.GLINT_UPDATE_PUBKEY?.trim();
