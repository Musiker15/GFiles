// Prints what a release was built with, as JSON: whoever wants the same bytes needs the same tools
// (docs/reproducible-builds.md). The release has it as GFiles_<version>_build.json.
//
// Usage: node scripts/build-tools.mjs

import { spawnSync } from "node:child_process";
import { existsSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { ARCH, appVersion, root } from "./lib/project.mjs";
import { sourceDate } from "./lib/release-build.mjs";

const x86 = process.env["ProgramFiles(x86)"] ?? "C:\\Program Files (x86)";
const says = (program, ...args) => {
    const { stdout, error, status } = spawnSync(program, args, { cwd: root, encoding: "utf8" });
    return error || status !== 0 ? null : stdout.trim();
};
const newest = (folder) =>
    existsSync(folder)
        ? (readdirSync(folder)
              .filter((name) => /^\d+\.[\d.]+$/.test(name))
              .sort((a, b) => a.localeCompare(b, undefined, { numeric: true }))
              .pop() ?? null)
        : null;

const visualStudio = says(join(x86, "Microsoft Visual Studio", "Installer", "vswhere.exe"), "-latest", "-products", "*", "-property", "installationPath");
const nsis = [process.env.MAKENSIS, "makensis", join(x86, "NSIS", "makensis.exe")].filter(Boolean);

console.log(
    JSON.stringify(
        {
            version: appVersion(),
            commit: says("git", "rev-parse", "HEAD"),
            sourceDateEpoch: sourceDate().getTime() / 1000,
            rustc: says("rustc", "-vV")?.split(/\r?\n/)[0] ?? null,
            msvc: visualStudio ? newest(join(visualStudio, "VC", "Tools", "MSVC")) : null,
            // It compiles some of the C for ARM.
            ...(ARCH === "arm64" ? { clang: says("clang", "--version")?.split(/\r?\n/)[0] ?? null } : {}),
            windowsSdk: newest(join(x86, "Windows Kits", "10", "Lib")),
            nsis: nsis.map((program) => says(program, "-VERSION")).find(Boolean) ?? null,
            // The image of GitHub's runner, which has all of these but NSIS.
            runner: process.env.ImageVersion ? `${process.env.ImageOS} ${process.env.ImageVersion}` : null,
        },
        null,
        4,
    ),
);
