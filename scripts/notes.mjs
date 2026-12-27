// Writes the notes of a release into release/v<version>/notes.md: the version's section of CHANGELOG.md, and where every
// change is. The release workflow puts them on the draft release.
//
// Usage: npm run notes [-- --check]
//   --check   only says whether CHANGELOG.md has the section

import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { REPO, appVersion, root } from "./lib/project.mjs";

const version = appVersion();
const changelog = readFileSync(join(root, "CHANGELOG.md"), "utf8").replaceAll("\r\n", "\n");
// "## 0.1.0", with or without a date after it, up to the version before.
const sections = changelog.split(/^## /m).slice(1);
const at = sections.findIndex((section) => section.split(/[\s:]/, 1)[0] === version);
// A link to a file here leads to the file of that version: the page of a release has no folder that it could start from.
const words = (at < 0 ? "" : sections[at].slice(sections[at].indexOf("\n")).trim()).replace(
    /\]\((?![a-z]+:|#)/g,
    `](${REPO}/blob/v${version}/`,
);
if (!words) {
    console.error(`✗ CHANGELOG.md says nothing about ${version}.`);
    process.exit(1);
}
if (process.argv.includes("--check")) {
    console.log(`✓ CHANGELOG.md has a section about ${version}.`);
    process.exit(0);
}
const before = sections[at + 1]?.split(/[\s:]/, 1)[0];
const notes = before ? `${words}\n\n**Every change**: ${REPO}/compare/v${before}...v${version}\n` : `${words}\n`;
const out = join(root, "release", `v${version}`);
mkdirSync(out, { recursive: true });
writeFileSync(join(out, "notes.md"), notes);
console.log(`${notes}\n✓ release/v${version}/notes.md`);
