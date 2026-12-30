// Writes the winget and Scoop manifests for a release, from its installer's SHA-256.
// .github/workflows/packages.yml runs it when a release is published, and submits them.
//
// Usage: node scripts/packages.mjs <version> [setup.exe…] [--out <dir>]
// Without setups it downloads the one for x64 and the one for ARM from the release. The manifests land in
// <out>/winget/manifests/m/Musiker15/GFiles/<version>/ (winget-pkgs' layout, ready for
// `wingetcreate submit`) and <out>/scoop/gfiles.json; <out> defaults to
// release/v<version>/package-manifests.

import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { basename, join } from "node:path";
import { ARCHITECTURES, REPO, setupName } from "./lib/project.mjs";

const args = process.argv.slice(2);
const outIndex = args.indexOf("--out");
const outArg = outIndex >= 0 ? args.splice(outIndex, 2)[1] : undefined;
const [version, ...given] = args;
const out = outArg ?? join("release", `v${version}`, "package-manifests");
if (!/^\d+\.\d+\.\d+$/.test(version ?? "") || (outIndex >= 0 && !outArg)) {
    console.error("Usage: node scripts/packages.mjs <version> [setup.exe…] [--out <dir>]");
    process.exit(2);
}

const ID = "Musiker15.GFiles";
const SHORT = "A fast file manager for Windows with tabs, previews, tags, cloud and SFTP connections, and folders with a password.";
/** The setup for each architecture: { name, url, sha256 }. */
const setups = {};
for (const arch of Object.keys(ARCHITECTURES)) {
    const name = setupName(version, arch);
    const url = `${REPO}/releases/download/v${version}/${name}`;
    const file = given.find((path) => basename(path) === name);
    // The releases up to 0.4.0 have none for ARM.
    if (given.length && !file && arch !== "x64") continue;
    const data = file ? readFileSync(file) : await download(url);
    setups[arch] = { name, url, sha256: createHash("sha256").update(data).digest("hex").toUpperCase() };
}

async function download(url) {
    const response = await fetch(url);
    if (!response.ok) throw new Error(`${url}: ${response.status} ${response.statusText}`);
    return Buffer.from(await response.arrayBuffer());
}

// winget: what `wingetcreate new` writes, as a version, an installer and a default-locale manifest.
// The installer is crates/fg-app/installer's, per user. Its own switches: /S is silent, /P passive (no pages, a progress
// bar). AppsAndFeaturesEntries match what it registers.
const SCHEMA = "1.28.0";
const header = (type) => `# yaml-language-server: $schema=https://aka.ms/winget-manifest.${type}.${SCHEMA}.schema.json\n\nPackageIdentifier: ${ID}\nPackageVersion: ${version}\n`;
const footer = (type) => `ManifestType: ${type}\nManifestVersion: ${SCHEMA}\n`;
const winget = {
    [`${ID}.yaml`]: `${header("version")}DefaultLocale: en-US\n${footer("version")}`,
    [`${ID}.installer.yaml`]: `${header("installer")}InstallerType: nullsoft
Scope: user
InstallModes:
- interactive
- silent
- silentWithProgress
InstallerSwitches:
  Silent: /S
  SilentWithProgress: /P
UpgradeBehavior: install
AppsAndFeaturesEntries:
- DisplayName: GFiles
  Publisher: Musiker15
  ProductCode: GFiles
Installers:
${Object.entries(setups)
    .map(([arch, { url, sha256 }]) => `- Architecture: ${arch}\n  InstallerUrl: ${url}\n  InstallerSha256: ${sha256}\n`)
    .join("")}${footer("installer")}`,
    [`${ID}.locale.en-US.yaml`]: `${header("defaultLocale")}PackageLocale: en-US
Publisher: Musiker15
PublisherUrl: https://github.com/Musiker15
PublisherSupportUrl: ${REPO}/issues
Author: Musiker15
PackageName: GFiles
PackageUrl: ${REPO}
License: MIT
LicenseUrl: ${REPO}/blob/main/LICENSE
ShortDescription: "${SHORT}"
Description: |-
  GFiles is a fast file manager for Windows, with a window laid out like Files and built on the engine of Glint.
  It connects to SFTP, FTP and WebDAV servers and to clouds, converts files, and keeps files in folders encrypted with a password.
  It has tabs with several panes, folder sizes, previews, tags, archives that open like folders, Git, and themes of your own.
  Name searches use fd, or an opt-in NTFS index service that finds any file on any drive in milliseconds, and searches in files use ripgrep.
  File operations go through Windows' own shell engine, so the Recycle Bin, conflicts and permissions work as in File Explorer.
Moniker: gfiles
Tags:
- disk-usage
- explorer
- fd
- file-explorer
- file-manager
- folder-size
- git
- ripgrep
- search
ReleaseNotesUrl: ${REPO}/releases/tag/v${version}
${footer("defaultLocale")}`,
};

// Scoop: extracts the NSIS setup with 7-Zip instead of running it, which also lays out NSIS' own files, so they're deleted.
// Without the setup's uninstall.exe the app knows it didn't come from the installer, and updates through Scoop: `scoop
// update gfiles` once it has quit, then it starts again (crates/glint-updater/src/scoop.rs), so Scoop's record stays
// right.
//
// Uninstalling it (not updating: Scoop's $cmd tells them apart) does what the setup's uninstaller does. The app put its
// entries into File Explorer running it through the `current` link, which updates keep, so that copy takes them out.
const uninstall = String.raw`
if ($cmd -eq 'uninstall') {
    # Win+E, folders and File Explorer's menu go back to what had them. If that fails, the uninstall stops here, leaving
    # GFiles where they can still run it.
    $gone = Start-Process -FilePath (Join-Path (Split-Path $dir) 'current\GFiles.exe') -ArgumentList '--remove-integration' -Wait -PassThru
    if ($gone.ExitCode -ne 0) { throw "GFiles couldn't give Win+E and folders back. Turn both off in its settings, then uninstall it again." }
    # The instant search service runs from Program Files. An installed Glint uses the same one.
    $glint = (Test-Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Glint') -or (Test-Path (Join-Path (Split-Path (Split-Path $dir)) 'glint'))
    if (-not $glint -and (Get-Service GlintIndex -ErrorAction SilentlyContinue)) {
        Start-Process "$dir\glint-index.exe" -ArgumentList uninstall -Verb RunAs -Wait
    }
}`;
const scoopSetup = (arch) => ({ url: `${setups[arch].url}#/dl.7z`, hash: setups[arch].sha256.toLowerCase() });
const scoop = {
    version,
    description: SHORT,
    homepage: REPO,
    license: "MIT",
    notes: [
        "GFiles updates itself through Scoop when you quit it (Settings > Info), or run 'scoop update gfiles'.",
        "What you turned on in its settings (Win+E, folders, instant search) is taken out by 'scoop uninstall' too.",
    ],
    architecture: {
        "64bit": scoopSetup("x64"),
        ...(setups.arm64 ? { arm64: scoopSetup("arm64") } : {}),
    },
    pre_install: "Remove-Item \"$dir\\`$PLUGINSDIR\", \"$dir\\uninstall.exe\" -Recurse -Force -ErrorAction SilentlyContinue",
    uninstaller: {
        script: uninstall.trim().split("\n"),
    },
    // The command for the terminal, which came with the same release as the setup for ARM. Scoop makes it known.
    ...(setups.arm64 ? { bin: String.raw`bin\gfiles.exe` } : {}),
    shortcuts: [["GFiles.exe", "GFiles"]],
    checkver: "github",
    autoupdate: {
        architecture: {
            "64bit": {
                url: `${REPO}/releases/download/v$version/GFiles_$version_x64-setup.exe#/dl.7z`,
            },
            arm64: {
                url: `${REPO}/releases/download/v$version/GFiles_$version_arm64-setup.exe#/dl.7z`,
            },
        },
    },
};

const wingetDir = join(out, "winget", "manifests", "m", "Musiker15", "GFiles", version);
const scoopDir = join(out, "scoop");
mkdirSync(wingetDir, { recursive: true });
mkdirSync(scoopDir, { recursive: true });
for (const [name, text] of Object.entries(winget)) writeFileSync(join(wingetDir, name), text);
writeFileSync(join(scoopDir, "gfiles.json"), `${JSON.stringify(scoop, null, 4)}\n`);
for (const { name, sha256 } of Object.values(setups)) console.log(`${name} SHA-256 ${sha256}`);
console.log(`winget: ${wingetDir}\nScoop:  ${join(scoopDir, "gfiles.json")}`);
