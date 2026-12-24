// Fills in the pull request that wingetcreate opened at microsoft/winget-pkgs: its title, what it is, and the boxes of the
// template. A box is ticked only if it is true. This looks up what GitHub knows. That winget accepts the manifests and
// installs them has to be tried before, and is said with a flag each. .github/workflows/packages.yml does both.
//
// Usage: node scripts/winget-pull-request.mjs <address of the pull request> <folder of the manifests> [--validated] [--installed]
//        [--dry-run]
//   --dry-run  shows the text and changes nothing
// GH_TOKEN is a token of the account that opened it, with the scope public_repo.

import { readFileSync, readdirSync } from "node:fs";
import { basename, join } from "node:path";
import { ITEMS, PLACE, checked, fill, sameManifest } from "./lib/winget-pull-request.mjs";

const flags = process.argv.slice(2).filter((arg) => arg.startsWith("--"));
const [address, folder] = process.argv.slice(2).filter((arg) => !arg.startsWith("--"));
const number = Number(address?.match(/^https:\/\/github\.com\/microsoft\/winget-pkgs\/pull\/(\d+)$/)?.[1]);
if (!number || !folder || flags.some((flag) => !["--validated", "--installed", "--dry-run"].includes(flag))) {
    console.error("Usage: node scripts/winget-pull-request.mjs <pull request> <manifests> [--validated] [--installed] [--dry-run]");
    process.exit(2);
}

const REPOSITORY = "repos/microsoft/winget-pkgs";
const ID = "Musiker15.GFiles";

async function github(path, options = {}) {
    const response = await fetch(`https://api.github.com/${path}`, {
        ...options,
        headers: { accept: "application/vnd.github+json", authorization: `Bearer ${process.env.GH_TOKEN}`, ...options.headers },
    });
    if (response.status === 404 && options.mayMiss) return undefined;
    if (!response.ok) throw new Error(`${path}: ${response.status} ${await response.text()}`);
    return options.headers?.accept?.includes("raw") ? response.text() : response.json();
}

const pull = await github(`${REPOSITORY}/pulls/${number}`);
const files = (await github(`${REPOSITORY}/pulls/${number}/files?per_page=100`)).map((file) => file.filename);
const ours = new Map(readdirSync(folder).map((name) => [name, readFileSync(join(folder, name), "utf8")]));
const version = [...ours.values()][0].match(/^PackageVersion: (\S+)/m)[1];
const theirs = await Promise.all(
    files.map((file) =>
        github(`repos/${pull.head.repo.full_name}/contents/${file}?ref=${pull.head.sha}`, { headers: { accept: "application/vnd.github.raw" } }),
    ),
);
const search = new URLSearchParams({ q: `repo:microsoft/winget-pkgs is:pr is:open in:title ${ID}` });
const others = (await github(`search/issues?${search}`)).items.map((item) => item.number);
const items = checked({
    number,
    version,
    others,
    files,
    schemas: theirs.map((text) => text.match(/^ManifestVersion: (\S+)/m)?.[1] ?? ""),
    same: files.length === ours.size && files.every((file, at) => ours.has(basename(file)) && sameManifest(ours.get(basename(file)), theirs[at])),
    validated: flags.includes("--validated"),
    installed: flags.includes("--installed"),
    body: pull.body ?? "",
});

const known = await github(`${REPOSITORY}/contents/${PLACE}`, { mayMiss: true });
const title = `${known ? "New version" : "New package"}: ${ID} version ${version}`;
const { body, missing } = fill(
    pull.body ?? "",
    items,
    `${known ? "Updates" : "Adds"} ${ID} ${known ? "to" : "in version"} ${version}, a file manager for Windows. [Release notes](https://github.com/Musiker15/GFiles/releases/tag/v${version})`,
);
for (const item of Object.keys(ITEMS)) console.log(`${items.includes(item) ? "✓" : "✗"} ${item}`);
if (missing.length) console.log(`::warning title=winget::The template has no line any more for: ${missing.join(", ")}`);
if (flags.includes("--dry-run")) console.log(`\n${title}\n\n${body}`);
else if (body !== pull.body || title !== pull.title) {
    await github(`${REPOSITORY}/pulls/${number}`, { method: "PATCH", body: JSON.stringify({ title, body }) });
    console.log(`Filled in ${address}`);
}
