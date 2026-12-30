// Packs GFiles for the Microsoft Store as an MSIX package (crates/fg-app/msix/README.md): GFiles.exe and the instant search
// service, rg and fd, the notices, the Store's logos at every scale and AppxManifest.xml, laid out in a folder and packed by
// the Windows SDK's makeappx into release/v<version>/GFiles_<version>_x64.msix, or _arm64.msix with GFILES_ARCH=arm64. Nothing here signs it: the Store does.
//
// The identity is the one Partner Center gives the app, in crates/fg-app/msix/store.json. Until it is there, the package has
// a test identity, to try here and not for the Store (its name ends in _test).
//
// Usage: npm run msix [-- --no-build | --from <folder>] [--try | --untry] [--out <folder>]
//   --no-build  pack what the release build's folder holds (target/ui/release, built already)
//   --from      pack the programs of another folder, such as an unpacked setup, without building
//   --out       where the folder and the .msix go (default release/v<version>)
//   --try       a test package with an identity and a folder of its own, installed here from that folder: needs Developer
//               Mode, and starts from Start as the Store's would
//   --untry     uninstall that test package

import { spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { APP, ARCH, TARGET, appVersion, madeFor, root, targetDir } from "./lib/project.mjs";
import { COMMAND, PROGRAMS, buildRelease } from "./lib/release-build.mjs";
import { peArchitecture } from "./lib/pe-imports.mjs";
import { windows10Report } from "./lib/windows-imports.mjs";

const args = process.argv.slice(2);
const tryIt = args.includes("--try");
const option = (name) => (args.includes(name) ? resolve(args[args.indexOf(name) + 1]) : undefined);
const from = option("--from");
const files = join(root, "crates", "fg-app", "msix");

const fail = (message) => {
    console.error(`\n✗ ${message}`);
    process.exit(1);
};
const run = (cmd, cmdArgs, options = {}) => {
    const result = spawnSync(cmd, cmdArgs, { cwd: root, encoding: "utf8", ...options });
    if (result.error) fail(`${cmd}: ${result.error.message}`);
    if (result.status !== 0) fail(`${cmd} ${cmdArgs.join(" ")} failed:\n${(result.stdout ?? "").trim()}\n${(result.stderr ?? "").trim()}`.trim());
    return result;
};
const powershell = (script) => run("powershell", ["-NoProfile", "-NonInteractive", "-Command", script]);

// A test package's identity: never the Store's, so a copy tried here can't stand in its way.
const TEST = { name: `${APP}.Test`, publisher: `CN=${APP} Test`, publisherDisplayName: `${APP} (test)`, displayName: `${APP} (test)` };

if (args.includes("--untry")) {
    powershell(`Get-AppxPackage -Name '${TEST.name}' | Remove-AppxPackage`);
    console.log(`✓ The test package ${TEST.name} is uninstalled.`);
    process.exit(0);
}

const version = appVersion();
const store = JSON.parse(readFileSync(join(files, "store.json"), "utf8"));
const fromPartnerCenter = ["name", "publisher", "publisherDisplayName", "displayName"].every((key) => store[key]);
const test = tryIt || !fromPartnerCenter;
const identity = test ? { ...TEST, shortName: TEST.displayName } : { ...store, shortName: APP };
if (test && !tryIt) console.warn("! crates/fg-app/msix/store.json has no identity from Partner Center yet, so this is a test package, not one for the Store.");

// makeappx and makepri, from the newest Windows SDK.
const kits = "C:\\Program Files (x86)\\Windows Kits\\10\\bin";
const sdk = existsSync(kits)
    ? readdirSync(kits)
          .filter((v) => /^10\./.test(v) && existsSync(join(kits, v, "x64", "makeappx.exe")))
          .sort((a, b) => a.localeCompare(b, undefined, { numeric: true }))
          .pop()
    : undefined;
if (!sdk) fail("The Windows SDK (makeappx) isn't installed: Visual Studio's C++ tools bring it, or winget install Microsoft.WindowsSDK.10.0.26100");
const tool = (name) => join(kits, sdk, "x64", name);

if (!args.includes("--no-build") && !from) {
    console.log(`Building ${APP} and the instant search service (scripts/build-release.mjs)…`);
    try {
        buildRelease(Object.keys(PROGRAMS), targetDir());
    } catch (e) {
        fail(e.message);
    }
}

// The files the setup installs, but its uninstaller and the mark of an installed copy.
const out = option("--out") ?? join(root, "release", `v${version}`);
// A package tried here runs from its folder, so that one is its own.
const layout = join(out, tryIt ? "msix-try" : test ? "msix-test" : "msix");
rmSync(layout, { recursive: true, force: true });
for (const folder of ["Assets", COMMAND.folder]) mkdirSync(join(layout, folder), { recursive: true });
const built = from ?? join(targetDir(), "release");
const programs = [`${APP}.exe`, "glint-index.exe", "rg.exe", "fd.exe"];
for (const exe of programs) {
    // rg and fd are beside the build, else the official ones.
    const bundled = join(root, "crates", "glint", "binaries", exe.replace(/\.exe$/, `-${TARGET}.exe`));
    const source = [join(built, exe), bundled].find(existsSync);
    if (!source) fail(`${exe} isn't in ${built}: ${/^(rg|fd)/.test(exe) ? "node scripts/fetch-tools.mjs downloads it" : "build first (without --no-build)"}`);
    copyFileSync(source, join(layout, exe));
}
// From a build, or from a setup that was unpacked.
const command = join(COMMAND.folder, COMMAND.name);
const commandSource = [join(built, command), join(built, COMMAND.built)].find(existsSync);
if (!commandSource) fail(`${COMMAND.built} isn't in ${built}: build first (without --no-build)`);
copyFileSync(commandSource, join(layout, command));
programs.push(command);
for (const exe of programs) if (peArchitecture(join(layout, exe)) !== madeFor(exe)) fail(`${exe} isn't made for ${madeFor(exe)}.`);
// Windows 10 has to be able to start what's packed (scripts/lib/windows-imports.mjs).
const imports = windows10Report(programs.map((exe) => join(layout, exe)));
for (const warning of imports.warnings) console.log(`! ${warning}`);
if (imports.problems.length) fail(`Windows 10 might not start what the package carries:\n${imports.problems.map((p) => `  - ${p}`).join("\n")}`);
copyFileSync(join(root, "LICENSE"), join(layout, "LICENSE.txt"));
for (const notice of ["THIRD_PARTY_NOTICES.md", "THIRD_PARTY_LICENSES.md", "THIRD_PARTY_CRATES.md"]) copyFileSync(join(root, notice), join(layout, notice));

console.log("Drawing the logos…");
run("powershell", ["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File", join(root, "scripts", "msix-assets.ps1"), "-Source", join(files, "icon.png"), "-Out", join(layout, "Assets")]);

// Windows 10 2004, and for ARM the first Windows 11.
const minVersion = ARCH === "arm64" ? "10.0.22000.0" : "10.0.19041.0";
// Four numbers, the last 0: the Store keeps that one for itself. The first may be 0, whatever Microsoft's page about it
// says: Glint is in the Store as 0.27.0.0.
const xml = (text) => text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
let manifest = readFileSync(join(files, "AppxManifest.xml"), "utf8");
for (const [key, value] of Object.entries({ ...identity, version: `${version}.0`, architecture: ARCH, minVersion })) manifest = manifest.replaceAll(`{{${key}}}`, xml(value));
if (/\{\{\w+\}\}/.test(manifest)) fail(`AppxManifest.xml still has ${manifest.match(/\{\{\w+\}\}/)[0]}`);
writeFileSync(join(layout, "AppxManifest.xml"), manifest);

// resources.pri tells Windows which logo is for which scale and size.
const priConfig = join(out, "msix-priconfig.xml");
run(tool("makepri.exe"), ["createconfig", "/cf", priConfig, "/dq", "en-US", "/pv", "10.0.0", "/o"]);
// One index with every scale: makepri's config would split the scales out for a bundle's resource packages, which a single
// package doesn't have, so Windows would only find the 100% logos.
writeFileSync(priConfig, readFileSync(priConfig, "utf8").replace(/<packaging>[\s\S]*?<\/packaging>/, ""));
run(tool("makepri.exe"), ["new", "/pr", layout, "/cf", priConfig, "/mn", join(layout, "AppxManifest.xml"), "/of", join(layout, "resources.pri"), "/o"]);
rmSync(priConfig, { force: true });

const msix = join(out, `${APP}_${version}_${ARCH}${test ? "_test" : ""}.msix`);
run(tool("makeappx.exe"), ["pack", "/d", layout, "/p", msix, "/o"]);
console.log(`✓ ${msix}`);

if (tryIt) {
    // From its folder, as Developer Mode allows, so nothing has to sign it.
    powershell(`Add-AppxPackage -Register '${join(layout, "AppxManifest.xml")}' -ForceUpdateFromAnyVersion`);
    const family = powershell(`(Get-AppxPackage -Name '${TEST.name}').PackageFamilyName`).stdout.trim();
    console.log(`✓ Installed for trying: ${TEST.displayName} in Start, or explorer shell:AppsFolder\\${family}!${APP}. npm run msix -- --untry takes it out.`);
} else if (!test) {
    console.log("Next: npm run store (what would change), then npm run store -- --submit; or upload it on Partner Center's Packages page.");
}
