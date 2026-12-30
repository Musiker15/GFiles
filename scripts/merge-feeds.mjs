// Makes one latest.json out of those that the builds for x64 and ARM each wrote (scripts/release.mjs): the app reads one
// file, and takes the setup for its processor from it. The signatures are in there already, so this needs no key.
//
// Usage: node scripts/merge-feeds.mjs <out> <latest.json> <latest.json>…

import { readFileSync, writeFileSync } from "node:fs";
import { ARCHITECTURES } from "./lib/project.mjs";

const [out, ...parts] = process.argv.slice(2);
const fail = (message) => {
    console.error(`✗ ${message}`);
    process.exit(1);
};
if (!out || parts.length === 0) fail("Usage: node scripts/merge-feeds.mjs <out> <latest.json> <latest.json>…");

const feeds = parts.map((part) => JSON.parse(readFileSync(part, "utf8")));
const [first] = feeds;
const platforms = {};
for (const [i, { version, platforms: some }] of feeds.entries()) {
    if (version !== first.version) fail(`${parts[i]} is version ${version}, and ${parts[0]} is ${first.version}`);
    for (const [feed, setup] of Object.entries(some)) {
        if (platforms[feed]) fail(`${feed} is in two of them`);
        platforms[feed] = setup;
    }
}
const missing = Object.values(ARCHITECTURES).filter(({ feed }) => !platforms[feed]);
if (missing.length) fail(`None of them has ${missing.map(({ feed }) => feed).join(", ")}`);
writeFileSync(out, `${JSON.stringify({ ...first, platforms }, null, 2)}\n`);
console.log(`✓ ${out}: ${first.version} for ${Object.keys(platforms).join(" and ")}`);
