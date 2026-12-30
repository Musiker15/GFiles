// The release build of the programs. It gives the same bytes on every PC that has the same tools (docs/reproducible-builds.md):
// the linker writes no time, and the folders of the PC stay out of the programs.

import { spawnSync } from "node:child_process";
import { utimesSync } from "node:fs";
import { homedir } from "node:os";
import { join, resolve } from "node:path";
import { APP, ARCH, TARGET, root } from "./project.mjs";

/** What a release builds: the app, the command for the terminal and the instant search service. */
export const PROGRAMS = { "fg-app": `${APP}.exe`, "fg-console": "gfiles-cli.exe", "glint-index": "glint-index.exe" };

/** The command as it is built, and where it is in every copy: Windows takes `gfiles.exe` beside the app for the app itself. */
export const COMMAND = { built: PROGRAMS["fg-console"], folder: "bin", name: "gfiles.exe" };

/** Folders whose names compilers write into a program, and what they write in their place. */
function folders() {
    const cargo = resolve(process.env.CARGO_HOME ?? join(homedir(), ".cargo"));
    const { stdout } = spawnSync("rustc", ["--print", "sysroot"], { cwd: root, encoding: "utf8" });
    return [
        [cargo, "/cargo"],
        ...(stdout?.trim() ? [[resolve(stdout.trim()), "/rust"]] : []),
        // The last one that fits counts, and the others can be inside this one.
        [root, "/gfiles"],
    ];
}

/** Cargo's arguments and environment for a release build of `packages` into `target`. */
function command(packages, target) {
    const rust = folders().map(([from, to]) => `--remap-path-prefix=${from}=${to}`);
    // Joined with the flags in .cargo/config.toml. RUSTFLAGS would take the place of both.
    const flags = [...rust, "-Clink-arg=/Brepro"];
    const env = { ...process.env, CARGO_TARGET_DIR: target, CARGO_INCREMENTAL: "0" };
    for (const name of ["RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS"]) delete env[name];
    // The same for the C and C++ code in some crates, whose asserts name their file. Microsoft's compiler can only leave the
    // folder out.
    const c = ["/Brepro", ...folders().map(([from]) => `/d1trimfile:${from}\\`)];
    if (ARCH === "arm64") {
        // Some crates take Clang here, which knows neither. Only Microsoft's compiler reads this variable. In quotes, the last
        // backslash needs another.
        env.CL = [...c.map((flag) => (flag.endsWith("\\") ? `"${flag}\\"` : flag)), process.env.CL ?? ""].join(" ").trim();
    } else {
        env.CC_SHELL_ESCAPED_FLAGS = "1";
        const flags = c.map((flag) => `'${flag}'`).join(" ");
        for (const name of ["CFLAGS", "CXXFLAGS"]) env[`${name}_${TARGET.replaceAll("-", "_")}`] = flags;
    }
    const args = [
        "build",
        "--release",
        "--locked",
        ...packages.flatMap((name) => ["-p", name]),
        "--config",
        `target.${TARGET}.rustflags=${JSON.stringify(flags)}`,
    ];
    return { args, env };
}

/** Builds `packages` (of PROGRAMS) into `target`. Throws when that fails. */
export function buildRelease(packages, target) {
    // The build has no --target, which would put it into another folder.
    const host = spawnSync("rustc", ["-vV"], { cwd: root, encoding: "utf8" }).stdout?.match(/^host: (.+)$/m)?.[1];
    if (host !== TARGET) throw new Error(`This Rust builds for ${host ?? "nobody knows what"}, not for ${TARGET}. Each architecture is built on a PC of its own.`);
    const { args, env } = command(packages, target);
    const { status, error } = spawnSync("cargo", args, { cwd: root, stdio: "inherit", env });
    if (error || status !== 0) throw new Error(`cargo build: ${error?.message ?? `exit ${status}`}`);
}

/**
 * The time that packed files get, instead of when somebody built them: SOURCE_DATE_EPOCH (seconds since 1970), else that
 * of the commit.
 */
export function sourceDate() {
    const given = process.env.SOURCE_DATE_EPOCH?.trim();
    const { stdout } = given ? {} : spawnSync("git", ["log", "-1", "--format=%ct"], { cwd: root, encoding: "utf8" });
    const seconds = (given || stdout?.trim()) ?? "";
    if (!/^\d+$/.test(seconds)) throw new Error("No time for the packed files: this is no git checkout, so set SOURCE_DATE_EPOCH.");
    return new Date(Number(seconds) * 1000);
}

/** Gives `paths` the time `date`. */
export function setDates(paths, date) {
    for (const path of paths) utimesSync(path, date, date);
}
