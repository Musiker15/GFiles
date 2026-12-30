// Makes the files of a release: the installer, its update signature and latest.json for the app's updater,
// checked the way the app checks them. They land in release/v<version>/, with the installer also as
// GFiles-setup.exe, the name the Download links ask the latest release for. It publishes nothing.
//
// Releases are made by .github/workflows/release.yml (docs/releasing.md), which builds and packs in steps of its own and
// runs this with --installer. Without it, this does the whole build on this machine, to try one: the crates checked
// (cargo-deny, and THIRD_PARTY_CRATES.md current), GFiles.exe and the instant search service built, signed where signing
// is set up, and packed into the NSIS installer by makensis (scripts/gpui-installer.mjs).
//
// Usage: npm run release [-- --allow-dirty] [--out <folder>] [--sign-command "<command with %1>"]
//                         [--pubkey <file>] [--installer <setup.exe>] [--no-build]
//   --allow-dirty    release from a tree with uncommitted changes (a trial; a real release matches a commit)
//   --out <folder>   where the release goes (default release/v<version>)
//   --sign-command   code signing: a command line with %1 where a file's path goes (scripts/lib/codesign.mjs);
//                    the Azure variables below are the other way, and with neither nothing is code-signed
//   --pubkey <file>  a trial with a throwaway key: this public key (the .pub that `tauri signer generate`
//                    writes) in place of the app's (PUBLIC_KEY in crates/fg-shell/src/updates.rs). The result is signed
//                    with a key no installed copy trusts; verify-update.mjs checks it with this key. (GLINT_UPDATE_PUBKEY)
//   --installer      sign and lay out this setup program in place of building one. The checks and the build are
//                    then the release workflow's.
//   --no-build       use the GFiles.exe and glint-index.exe already in <target>/release (a build you made
//                    yourself, such as one with other cargo options) instead of running cargo
//
// Update signing: TAURI_SIGNING_PRIVATE_KEY (the key, or the path to it) and, if the key has one,
// TAURI_SIGNING_PRIVATE_KEY_PASSWORD (otherwise this asks for it once, before building). The instant search service is
// Glint's, and an installed one trusts Glint's key alone, so it gets no signature here.
// Code signing with Azure Artifact Signing: AZURE_SIGNING_ENDPOINT, AZURE_SIGNING_ACCOUNT and
// AZURE_SIGNING_PROFILE, signed in with `az login` or AZURE_CLIENT_ID, AZURE_CLIENT_SECRET and
// AZURE_TENANT_ID. Any other signing (a certificate in the Windows store, another tool): --sign-command.

import { spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { signCommandFor } from "./lib/codesign.mjs";
import { parsePublicKey } from "./lib/minisign.mjs";
import { APP, ARCH, ARCHITECTURES, KEY_PLACE, REPO, appVersion, latestName, root, setupName, targetDir, updatePubkey, usesCommittedPubkey } from "./lib/project.mjs";
import { PROGRAMS, buildRelease } from "./lib/release-build.mjs";
import { hasUpdateKey, signWithUpdateKey, unlockUpdateKey } from "./update-key.mjs";

const args = process.argv.slice(2);
const option = (name) => (args.includes(name) ? args[args.indexOf(name) + 1] : undefined);
const allowDirty = args.includes("--allow-dirty");
const prebuilt = option("--installer") ? resolve(option("--installer")) : undefined;

const fail = (message) => {
    console.error(`\n✗ ${message}`);
    process.exit(1);
};
const run = (cmd, cmdArgs, options = {}) => {
    const result = spawnSync(cmd, cmdArgs, { cwd: root, encoding: "utf8", ...options });
    if (result.error) fail(`${cmd}: ${result.error.message}`);
    return result;
};
if (option("--pubkey")) process.env.GLINT_UPDATE_PUBKEY = resolve(option("--pubkey"));

// 1. The version, from a committed tree.
let version;
try {
    version = appVersion();
} catch (e) {
    fail(e.message);
}
const changes = run("git", ["status", "--porcelain", "--untracked-files=no"]).stdout.trimEnd();
if (changes && !allowDirty) fail(`Commit your changes first, so the release matches a commit (or --allow-dirty for a trial):\n${changes}`);
const commit = run("git", ["rev-parse", "HEAD"]).stdout.trim();
const pushed = run("git", ["branch", "-r", "--contains", commit]).stdout.includes("origin/main");
console.log(`Releasing ${version} from ${commit.slice(0, 7)}${changes ? " (with uncommitted changes)" : ""}${pushed ? "" : " (not on origin/main yet: push it before publishing)"}`);

// The crates: no known vulnerability and licenses that can ship (cargo-deny, deny.toml), and
// THIRD_PARTY_CRATES.md, which the installer carries, current (cargo-about). A check whose tool isn't
// installed is skipped, and says what that leaves unchecked. The release workflow waits for CI, which runs them.
if (!prebuilt) {
    const deny = run("cargo", ["deny", "check"]);
    if (/no such (command|subcommand)/.test(deny.stderr)) {
        console.warn("! cargo-deny isn't installed (cargo install --locked cargo-deny), so SKIPPED: the crates' known vulnerabilities (RustSec) and where they come from.");
        // The licenses can still be checked against deny.toml's allow list, from the crates' Cargo.toml fields.
        const allowed = run(process.execPath, [join(root, "scripts", "licenses.mjs"), "--allowed"]);
        if (allowed.status) fail(allowed.stderr.trim());
        console.log(`  ${allowed.stdout.trim()} (licenses.mjs --allowed: the license fields only)`);
    } else if (deny.status) fail(`cargo deny found a problem with the crates (deny.toml):\n${deny.stderr.trim()}`);
    const licenses = run(process.execPath, [join(root, "scripts", "licenses.mjs"), "--check"]);
    if (licenses.status === 2) console.warn(`! SKIPPED: ${licenses.stderr.trim()}`);
    else if (licenses.status) fail(licenses.stderr.trim());
}

// 2. Update signing: the public key the app was built with and the private key work only together.
const pubkey = updatePubkey();
if (!parsePublicKey(pubkey)) fail(`The update key's public half isn't usable (${KEY_PLACE}, or GLINT_UPDATE_PUBKEY). docs/releasing.md says how to make the key.`);
if (!hasUpdateKey()) fail("Set TAURI_SIGNING_PRIVATE_KEY (the private key or its path): without it the app couldn't install this release.");
// The password, asked once and checked now rather than after the build.
try {
    unlockUpdateKey({ expectedPublicKey: pubkey });
} catch (e) {
    fail(`The update key can't sign: ${e.message}`);
}
if (!usesCommittedPubkey()) {
    console.warn("! A trial: signed with the key of GLINT_UPDATE_PUBKEY, not the committed one. No installed copy would take this update.");
}

// 3. Code signing: Azure Artifact Signing, your own command, or none.
const work = mkdtempSync(join(tmpdir(), "gfiles-release-"));
process.on("exit", () => rmSync(work, { recursive: true, force: true }));
let signCommand;
try {
    signCommand = await signCommandFor({ signCommand: option("--sign-command"), work });
} catch (e) {
    fail(e.message);
}
if (!signCommand && !prebuilt) console.warn("! Not code-signed, so SmartScreen warns about this installer.");

// 4. Build: GFiles.exe and the instant search service, then the installer, which signs what it packs.
let installer = prebuilt;
if (prebuilt) {
    if (!existsSync(prebuilt)) fail(`${prebuilt} doesn't exist.`);
} else {
    const target = targetDir();
    if (args.includes("--no-build")) {
        for (const exe of Object.values(PROGRAMS)) if (!existsSync(join(target, "release", exe))) fail(`${join(target, "release", exe)} isn't built (--no-build)`);
        console.log(`\nUsing the build in ${join(target, "release")} (--no-build).`);
    } else {
        console.log(`\nBuilding ${APP} and the instant search service (scripts/build-release.mjs)…`);
        try {
            buildRelease(Object.keys(PROGRAMS), target);
        } catch (e) {
            fail(e.message);
        }
    }

    installer = join(work, `${APP}-setup.exe`);
    const pack = run(process.execPath, [join(root, "scripts", "gpui-installer.mjs"), "--no-build", "--out", installer], {
        stdio: "inherit",
        env: { ...process.env, CARGO_TARGET_DIR: target, GLINT_SIGN_COMMAND: signCommand ?? "" },
    });
    if (pack.status || !existsSync(installer)) fail("The installer wasn't built");
}

// 5. The update the app downloads, checked the way the app checks it.
const out = resolve(option("--out") ?? join(root, "release", `v${version}`));
mkdirSync(out, { recursive: true });
const name = setupName(version);
copyFileSync(installer, join(out, name));
// The same installer without the version in its name. The Download links ask GitHub for the latest
// release's GFiles-setup.exe (…/releases/latest/download/GFiles-setup.exe) or GFiles-setup-arm64.exe, so every release
// needs one.
const latest = latestName();
copyFileSync(installer, join(out, latest));
const signature = await signWithUpdateKey(join(out, name), version);
const manifest = {
    version,
    notes: `${REPO}/releases/tag/v${version}`,
    pub_date: new Date().toISOString(),
    platforms: { [ARCHITECTURES[ARCH].feed]: { signature: readFileSync(signature, "utf8").trim(), url: `${REPO}/releases/download/v${version}/${name}` } },
};
writeFileSync(join(out, "latest.json"), `${JSON.stringify(manifest, null, 2)}\n`);
if (run(process.execPath, [join(root, "scripts", "verify-update.mjs"), join(out, "latest.json"), join(out, name)], { stdio: "inherit" }).status) {
    fail(`The update doesn't verify with the app's public key: is TAURI_SIGNING_PRIVATE_KEY the key that goes with ${KEY_PLACE}?`);
}
console.log(`\n✓ ${out} holds ${latest}, ${name} and its .sig, and latest.json.`);
