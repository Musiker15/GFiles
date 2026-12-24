// What every release script needs to agree on, in one place: the app's name, where the repository is, the version
// (crates/fg-app's, the one GFiles.exe shows and the updater compares), the update key's public half and the Cargo
// target folder. The root Cargo.toml's [workspace.package] version is Glint's, which the instant search service compares.

import { existsSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";

/** The repository's root folder. */
export const root = resolve(import.meta.dirname, "..", "..");

/** Where releases are published. */
export const REPO = "https://github.com/Musiker15/GFiles";

/** The app: its program is <APP>.exe, its setup <APP>_<version>_x64-setup.exe, and <APP>-setup.exe for the links. */
export const APP = "GFiles";

/** The setup's name in the release of `version`. */
export const setupName = (version) => `${APP}_${version}_x64-setup.exe`;

/** The portable zip's name in every release. */
export const PORTABLE = `${APP}-portable.zip`;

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
