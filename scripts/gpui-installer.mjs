// Builds GFiles' setup program: crates/fg-app/installer/installer.nsi packed by makensis, written to
// <target>/release/bundle/GFiles-setup.exe (target/ui/release/bundle/GFiles-setup.exe with the usual
// CARGO_TARGET_DIR).
//
// It builds GFiles.exe (scripts/lib/release-build.mjs), gathers what the installer carries into one folder
// (GFiles.exe, the command for the terminal in bin, rg.exe and fd.exe beside it, the license and the notices, and the instant search service when there is
// one), and runs makensis. It does not sign, publish or install anything: code signing and the updater's signature belong
// to the release pipeline (see "Signing" below and crates/fg-app/installer/README.md).
//
// Usage: node scripts/gpui-installer.mjs [--dry-run] [--exe <GFiles.exe>] [--no-build] [--out <file>]
//                                        [--service <glint-index.exe> | --no-service] [--signed]
//
//   --dry-run     checks that everything the installer packs is there (and where makensis is), prints what it
//                 would build and the makensis command, and builds nothing. Exit code 1 if something's missing.
//   --exe <path>  packs this GFiles.exe instead of building one (a debug build, to try the installer without a
//                 release build). The installer gets the workspace version either way.
//   --no-build    packs target/<profile>/GFiles.exe as it is, without running cargo.
//   --out <path>  where to write the setup (default <target>/release/bundle/GFiles-setup.exe).
//   --service     the instant search service to carry (default: glint-index.exe in <target>/release, which
//                 `node scripts/build-release.mjs glint-index` writes); --no-service leaves it out. An installed service takes
//                 an update by itself only with Glint's signature, so it asks for administrator approval to take this one.
//   --signed      the programs were code-signed already (by the release workflow), so they are packed as they are.
//
// Environment: CARGO_TARGET_DIR (default <repo>/target/ui), MAKENSIS (a makensis.exe to use).
//
// Signing: set GLINT_SIGN_COMMAND to a command line with %1 where a file's path goes, such as
// `signtool sign /fd SHA256 /a "%1"`; it is then run on GFiles.exe, rg.exe, fd.exe and the service
// before they are packed, on the uninstaller (makensis's !uninstfinalize) and on the finished setup, and then
// checks that everything it signed carries a valid signature. Left unset, nothing is signed and the setup says
// so. The script never reads a key: the command does whatever the person who runs the release has set it up to
// do.

import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync } from "node:fs";
import { delimiter, join, resolve } from "node:path";
import { checkSignatures } from "./lib/codesign.mjs";
import { APP, ARCH, TARGET, appVersion, madeFor, root } from "./lib/project.mjs";
import { COMMAND, buildRelease, setDates, sourceDate } from "./lib/release-build.mjs";
import { peArchitecture } from "./lib/pe-imports.mjs";
import { windows10Report } from "./lib/windows-imports.mjs";

const args = process.argv.slice(2);
const flag = (name) => args.includes(name);
const option = (name) => (args.includes(name) ? args[args.indexOf(name) + 1] : undefined);
const dryRun = flag("--dry-run");

const problems = [];
const notes = [];
const problem = (message) => problems.push(message);
const note = (message) => notes.push(message);
const fail = (message) => {
    console.error(`\n✗ ${message}`);
    process.exit(1);
};

// 1. Where things are.
const installerDir = join(root, "crates", "fg-app", "installer");
const script = join(installerDir, "installer.nsi");
const targetDir = resolve(process.env.CARGO_TARGET_DIR ?? join(root, "target", "ui"));
const releaseDir = join(targetDir, "release");
const bundleDir = join(releaseDir, "bundle");
const stage = join(bundleDir, "stage");
const out = resolve(option("--out") ?? join(bundleDir, `${APP}-setup.exe`));
const signCommand = process.env.GLINT_SIGN_COMMAND?.trim() || "";

// The app's version (the one GFiles.exe's version info and the updater's comparison use).
let version;
try {
    version = appVersion();
} catch (e) {
    fail(e.message);
}

// 2. makensis: MAKENSIS, the PATH, where Tauri's bundler keeps one, NSIS's own folders.
function findMakensis() {
    const candidates = [];
    if (process.env.MAKENSIS) candidates.push(process.env.MAKENSIS);
    for (const dir of (process.env.PATH ?? "").split(delimiter)) if (dir) candidates.push(join(dir, "makensis.exe"));
    if (process.env.LOCALAPPDATA) candidates.push(join(process.env.LOCALAPPDATA, "tauri", "NSIS", "makensis.exe"));
    for (const v of ["ProgramFiles(x86)", "ProgramFiles"]) if (process.env[v]) candidates.push(join(process.env[v], "NSIS", "makensis.exe"));
    return candidates.find((c) => existsSync(c));
}
const makensis = findMakensis();
if (!makensis) {
    problem("makensis.exe wasn't found (not on the PATH, not in %LOCALAPPDATA%\\tauri\\NSIS, not in Program Files\\NSIS): install NSIS 3 (winget install NSIS.NSIS) or set MAKENSIS.");
}
const nsisHome = makensis ? resolve(makensis, "..") : undefined;
if (nsisHome) {
    // What the script includes from NSIS's own Include folder.
    for (const include of ["MUI2.nsh", "FileFunc.nsh", "x64.nsh", "WordFunc.nsh", "LogicLib.nsh", "nsDialogs.nsh", "WinVer.nsh",
        "Win/COM.nsh", "Win/Propkey.nsh", "Win/RestartManager.nsh"]) {
        if (!existsSync(join(nsisHome, "Include", include))) problem(`${join(nsisHome, "Include", include)} is missing: that NSIS is too old or incomplete (3.x is needed).`);
    }
}

// 3. What the installer is made of: its own files, the art, the icon.
const own = ["fg-app/installer/installer.nsi", "fg-app/installer/words.nsh", "fg-app/resources/icon.ico", "glint/installer/utils.nsh"];
for (const file of own) if (!existsSync(join(root, "crates", file))) problem(`crates/${file} is missing.`);
const art = [];
for (const kind of ["header", "sidebar"]) for (const scale of [100, 125, 150, 175, 200, 225, 250, 300]) art.push(`${kind}-${scale}.bmp`);
for (const file of art) if (!existsSync(join(installerDir, "art", file))) problem(`crates/fg-app/installer/art/${file} is missing (scripts/installer-art.mjs draws them).`);

// 4. What the installer carries.
const exeOption = option("--exe");
const appExe = exeOption ? resolve(exeOption) : join(releaseDir, `${APP}.exe`);
const willBuild = !exeOption && !flag("--no-build");
/** rg.exe and fd.exe: next to the program, where building crates/glint puts them, else the official ones in crates/glint/binaries. */
function tool(name) {
    const beside = join(resolve(appExe, ".."), `${name}.exe`);
    if (existsSync(beside)) return beside;
    const official = join(root, "crates", "glint", "binaries", `${name}-${TARGET}.exe`);
    return existsSync(official) ? official : undefined;
}
const files = [
    { name: `${APP}.exe`, from: appExe, built: willBuild },
    { name: `${COMMAND.folder}/${COMMAND.name}`, from: join(resolve(appExe, ".."), COMMAND.built), built: willBuild },
    ...["rg", "fd"].map((t) => ({ name: `${t}.exe`, from: tool(t) ?? join(resolve(appExe, ".."), `${t}.exe`), built: willBuild && !tool(t) })),
    { name: "LICENSE.txt", from: join(root, "LICENSE") },
    { name: "THIRD_PARTY_NOTICES.md", from: join(root, "THIRD_PARTY_NOTICES.md") },
    { name: "THIRD_PARTY_LICENSES.md", from: join(root, "THIRD_PARTY_LICENSES.md") },
    { name: "THIRD_PARTY_CRATES.md", from: join(root, "THIRD_PARTY_CRATES.md") },
];
for (const file of files) {
    const fetchHint = file.name === "rg.exe" || file.name === "fd.exe" ? " Run node scripts/fetch-tools.mjs to download it." : "";
    if (!file.built && !existsSync(file.from)) problem(`${file.from} is missing (it goes in the installer as ${file.name}).${fetchHint}`);
}

// The service: optional. The app finds it beside itself (glint-core's index.rs); without it the settings can't turn the
// index on.
let service;
if (!flag("--no-service")) {
    const given = option("--service");
    service = [given && resolve(given), join(releaseDir, "glint-index.exe")]
        .find((p) => p && existsSync(p));
    if (given && !service) problem(`--service ${given} doesn't exist.`);
    if (!service) {
        note("No glint-index.exe found (build it, or pass --service): this installer leaves out the instant search service, so turning instant search on from it fails with \"missing next to the app\".");
    }
}

// 5. The commands.
const packages = ["fg-app", "fg-console", ...(flag("--no-service") ? [] : ["glint-index"])];
const nsisArgs = (setup) => [
    "/V3",
    // A warning is a mistake in the script.
    "/WX",
    `/DSTAGE=${stage}`,
    `/DOUTFILE=${setup}`,
    `/DVERSION=${version}`,
    `/DVERSIONWITHBUILD=${version}.0`,
    ...(service ? ["/DHAVE_SERVICE"] : []),
    ...(ARCH === "arm64" ? ["/DFOR_ARM"] : []),
    `/DUNINSTALLERSIGNCOMMAND=${signCommand}`,
    script,
];
// As Windows programs read their command line: backslashes count only before a quote, and there each one twice.
const quote = (a) => (/[\s"]/.test(a) ? `"${a.replace(/(\\*)("|$)/g, (_, slashes, end) => slashes + slashes + (end && '\\"'))}"` : a);

console.log(`${APP} ${version} installer (${dryRun ? "dry run" : "build"})`);
console.log(`  makensis : ${makensis ?? "NOT FOUND"}`);
console.log(`  target   : ${targetDir}`);
console.log(`  packs    :`);
for (const file of files) console.log(`    ${file.name.padEnd(26)} ${existsSync(file.from) ? file.from : file.built ? "(built by cargo)" : "MISSING"}`);
console.log(`    ${"glint-index.exe".padEnd(26)} ${service ?? "(left out)"}`);
console.log(`  art      : ${art.length} bitmaps in crates/fg-app/installer/art`);
console.log(`  signing  : ${signCommand ? `GLINT_SIGN_COMMAND (${signCommand})` : "none (set GLINT_SIGN_COMMAND; the release pipeline signs with the maintainer's keys)"}`);
console.log(`  output   : ${out}`);
if (willBuild) console.log(`\n  1. CARGO_TARGET_DIR=${targetDir}  node scripts/build-release.mjs ${packages.join(" ")}`);
console.log(`  ${willBuild ? "2" : "1"}. stage the files in ${stage}`);
console.log(`  ${willBuild ? "3" : "2"}. ${quote(makensis ?? "makensis")} ${nsisArgs(out).map(quote).join(" ")}`);
for (const n of notes) console.log(`\n! ${n}`);
if (problems.length) {
    console.error(`\n✗ ${problems.length} problem${problems.length === 1 ? "" : "s"}:\n${problems.map((p) => `  - ${p}`).join("\n")}`);
    process.exit(1);
}
if (dryRun) {
    console.log("\n✓ Everything the installer packs is there. (--dry-run: nothing was built.)");
    process.exit(0);
}

// 6. Build.
const run = (cmd, cmdArgs, options = {}) => {
    const result = spawnSync(cmd, cmdArgs, { cwd: root, encoding: "utf8", ...options });
    if (result.error) fail(`${cmd}: ${result.error.message}`);
    return result;
};
if (willBuild) {
    console.log(`\nBuilding ${APP}.exe (this takes a while)...`);
    try {
        buildRelease(packages, targetDir);
    } catch (e) {
        fail(e.message);
    }
    for (const file of files) if (!existsSync(file.from)) fail(`${file.from} wasn't built.`);
}

// Stage: the folder as it installs. Files are signed here, before they are packed.
rmSync(stage, { recursive: true, force: true });
mkdirSync(join(stage, COMMAND.folder), { recursive: true });
const sign = (path, before = false) => {
    if (!signCommand || (before && flag("--signed"))) return;
    const result = run(signCommand.replaceAll("%1", path), [], { shell: true, stdio: "inherit" });
    if (result.status) fail(`The signing command failed on ${path}.`);
};
for (const file of files) {
    copyFileSync(file.from, join(stage, file.name));
    if (file.name.endsWith(".exe")) sign(join(stage, file.name), true);
}
if (service) {
    copyFileSync(service, join(stage, "glint-index.exe"));
    sign(join(stage, "glint-index.exe"), true);
}

// The setup keeps the files' times, and the time of a build would make every setup another one.
try {
    setDates(readdirSync(stage, { recursive: true }).map((name) => join(stage, name)), sourceDate());
} catch (e) {
    fail(e.message);
}

// Windows 10 has to be able to start what's packed: Windows refuses a program whose DLLs or functions it lacks
// before any of its code runs (scripts/lib/windows-imports.mjs, issue #6).
const programs = readdirSync(stage, { recursive: true }).filter((f) => f.endsWith(".exe")).map((f) => join(stage, f));
for (const program of programs) if (peArchitecture(program) !== madeFor(program)) fail(`${program} isn't made for ${madeFor(program)}.`);
const imports = windows10Report(programs);
for (const warning of imports.warnings) console.log(`\n! ${warning}`);
if (imports.problems.length) fail(`Windows 10 might not start what the installer carries:\n${imports.problems.map((p) => `  - ${p}`).join("\n")}`);
console.log(`\nWindows 10 has every DLL and function ${APP}.exe and the service import.`);

mkdirSync(resolve(out, ".."), { recursive: true });
rmSync(out, { force: true });
console.log("\nPacking with makensis...");
const pack = run(makensis, nsisArgs(out), { cwd: installerDir });
const log = `${pack.stdout ?? ""}${pack.stderr ?? ""}`.trim();
if (pack.status || !existsSync(out)) {
    console.error(log);
    fail(`makensis failed (exit ${pack.status}).`);
}
// makensis's warnings (an unused variable, a function nothing calls), then the tail of its log: the size it wrote.
const lines = log.split(/\r?\n/);
const warnings = lines.filter((l) => /warning/i.test(l));
if (warnings.length) console.log(`makensis warned ${warnings.length} time${warnings.length === 1 ? "" : "s"}:\n${warnings.map((w) => `  ${w}`).join("\n")}`);
console.log(lines.slice(-14).join("\n"));
sign(out);
if (signCommand) {
    // Everything that was signed, before the stage is gone, and the setup itself.
    const signed = [...readdirSync(stage, { recursive: true }).filter((f) => f.endsWith(".exe")).map((f) => join(stage, f)), out];
    try {
        console.log(checkSignatures(signed, bundleDir));
    } catch (e) {
        fail(e.message);
    }
}
rmSync(stage, { recursive: true, force: true });

const size = statSync(out).size;
const sha = createHash("sha256").update(readFileSync(out)).digest("hex");
console.log(`\n✓ ${out}\n  ${(size / 1048576).toFixed(1)} MB, SHA-256 ${sha}${signCommand ? "" : "\n  Not code-signed. The update signature and latest.json are scripts/release.mjs's."}`);
console.log("  Nothing was installed or run.");
