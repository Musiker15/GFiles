// Builds GFiles.exe and the instant search service as a release has them (docs/reproducible-builds.md), into
// <target>/release, and prints their SHA-256.
//
// Usage: node scripts/build-release.mjs [fg-app] [glint-index]    (default: both)
//
// Environment: CARGO_TARGET_DIR (default <repo>/target/ui).

import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { targetDir } from "./lib/project.mjs";
import { PROGRAMS, buildRelease } from "./lib/release-build.mjs";

const packages = process.argv.length > 2 ? process.argv.slice(2) : Object.keys(PROGRAMS);
const unknown = packages.filter((name) => !(name in PROGRAMS));
if (unknown.length) {
    console.error(`Usage: node scripts/build-release.mjs [${Object.keys(PROGRAMS).join("] [")}]`);
    process.exit(2);
}
try {
    buildRelease(packages, targetDir());
} catch (e) {
    console.error(`✗ ${e.message}`);
    process.exit(1);
}
for (const name of packages) {
    const program = join(targetDir(), "release", PROGRAMS[name]);
    console.log(`${createHash("sha256").update(readFileSync(program)).digest("hex")}  ${program}`);
}
