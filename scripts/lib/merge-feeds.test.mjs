// Tests scripts/merge-feeds.mjs, which every installed copy depends on: it reads what comes out of it to find an update.
// Run: node scripts/lib/merge-feeds.test.mjs

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { root } from "./project.mjs";

const work = mkdtempSync(join(tmpdir(), "gfiles-feeds-"));
process.on("exit", () => rmSync(work, { recursive: true, force: true }));

const x64 = { version: "1.2.3", notes: "n", pub_date: "d", platforms: { "windows-x86_64": { signature: "a", url: "https://x/x64.exe" } } };
const arm64 = { version: "1.2.3", notes: "n", pub_date: "e", platforms: { "windows-aarch64": { signature: "b", url: "https://x/arm64.exe" } } };

/** Merges `feeds`: the exit code, what it said, and the file that came out. */
function merge(...feeds) {
    const out = join(work, "latest.json");
    rmSync(out, { force: true });
    const parts = feeds.map((feed, i) => {
        const part = join(work, `${i}.json`);
        writeFileSync(part, JSON.stringify(feed));
        return part;
    });
    const { status, stderr } = spawnSync(process.execPath, [join(root, "scripts", "merge-feeds.mjs"), out, ...parts], { encoding: "utf8" });
    return { status, stderr, made: status === 0 ? JSON.parse(readFileSync(out, "utf8")) : undefined };
}

const { made } = merge(x64, arm64);
assert.deepEqual(made, { ...x64, platforms: { ...x64.platforms, ...arm64.platforms } });
for (const [feeds, why] of [
    [[x64], /windows-aarch64/],
    [[x64, x64], /in two of them/],
    [[x64, { ...arm64, version: "1.2.4" }], /is version 1\.2\.4/],
]) {
    const { status, stderr } = merge(...feeds);
    assert.equal(status, 1);
    assert.match(stderr, why);
}
console.log("merge-feeds.mjs: one file for both processors, and none when a part is missing, doubled or of another version.");
