// Writes the software bill of materials of a release, in CycloneDX's format: every crate that is compiled into GFiles.exe
// and glint-index.exe, with its version and license, and the two tools beside them. It says what a version has in it, so
// that a hole found later can be looked up. The same commit gives the same file.
//
// Usage: node scripts/sbom.mjs [--out <file>]    (default: GFiles_<version>.cdx.json here)

import { spawnSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { APP, REPO, TARGET, appVersion, root } from "./lib/project.mjs";
import { PROGRAMS, sourceDate } from "./lib/release-build.mjs";

const fail = (message) => {
    console.error(`✗ ${message}`);
    process.exit(1);
};
const outIndex = process.argv.indexOf("--out");
const version = appVersion();
const out = resolve(outIndex > 0 ? process.argv[outIndex + 1] : `${APP}_${version}.cdx.json`);

const { stdout, stderr, error, status } = spawnSync(
    "cargo",
    ["metadata", "--format-version", "1", "--locked", "--filter-platform", TARGET],
    { cwd: root, encoding: "utf8", maxBuffer: 1 << 30 },
);
if (error || status !== 0) fail(`cargo metadata: ${error?.message ?? stderr.trim()}`);
const metadata = JSON.parse(stdout);
const packages = new Map(metadata.packages.map((p) => [p.id, p]));
const nodes = new Map(metadata.resolve.nodes.map((node) => [node.id, node]));

// What the programs are made of. Tests, build scripts and macros aren't in them: those run while it is compiled.
const isMacro = (id) => packages.get(id).targets.some((target) => target.kind.includes("proc-macro"));
const uses = (id) =>
    nodes
        .get(id)
        .deps.filter((dep) => dep.dep_kinds.some((kind) => kind.kind === null) && !isMacro(dep.pkg))
        .map((dep) => dep.pkg);
const roots = Object.keys(PROGRAMS).map((name) => metadata.packages.find((p) => p.name === name && !p.source).id);
const seen = new Set(roots);
for (const id of seen) for (const next of uses(id)) seen.add(next);

const purl = (p) => `pkg:cargo/${p.name}@${encodeURIComponent(p.version)}`;
// Two sources can have the same crate in the same version, so the vendored ones say where they are.
const inside = (p) => !p.source;
const ref = (p) => (inside(p) ? `${purl(p)}#${p.manifest_path.replaceAll("\\", "/").split("/").slice(-3, -1).join("/")}` : purl(p));
// Older crates write MIT/Apache-2.0, which means OR.
const license = (p) => (p.license ? { licenses: [{ expression: p.license.replace(/\s*\/\s*/g, " OR ") }] } : {});
const checksums = new Map(
    [...readFileSync(join(root, "Cargo.lock"), "utf8").matchAll(/name = "([^"]+)"\r?\nversion = "([^"]+)"\r?\n(?:source = "[^"]+"\r?\n)?checksum = "([0-9a-f]{64})"/g)].map(
        ([, name, crateVersion, sum]) => [`${name} ${crateVersion}`, sum],
    ),
);

const crates = [...seen].map((id) => packages.get(id));
const components = crates.map((p) => {
    const sum = inside(p) ? undefined : checksums.get(`${p.name} ${p.version}`);
    return {
        type: roots.includes(p.id) ? "application" : "library",
        "bom-ref": ref(p),
        name: p.name,
        version: p.version,
        ...(sum ? { hashes: [{ alg: "SHA-256", content: sum }] } : {}),
        ...license(p),
        // This repository's own crates are in no registry.
        ...(inside(p) ? {} : { purl: purl(p) }),
        ...(p.repository ? { externalReferences: [{ type: "vcs", url: p.repository }] } : {}),
    };
});
const { tools } = JSON.parse(readFileSync(join(root, "crates", "glint", "binaries", "pinned.json"), "utf8"));
for (const [name, { version: toolVersion, [TARGET]: tool }] of Object.entries(tools)) {
    const [, owner, repository] = tool.url.match(/github\.com\/([^/]+)\/([^/]+)\//) ?? fail(`${name}'s address isn't GitHub's`);
    components.push({
        type: "application",
        "bom-ref": `${name}.exe`,
        name: `${name}.exe`,
        version: toolVersion,
        hashes: [{ alg: "SHA-256", content: tool.sha256 }],
        purl: `pkg:github/${owner.toLowerCase()}/${repository.toLowerCase()}@${toolVersion}`,
        externalReferences: [{ type: "distribution", url: tool.url }],
    });
}

const byRef = (a, b) => (a["bom-ref"] ?? a.ref).localeCompare(b["bom-ref"] ?? b.ref, "en");
const app = `${APP}@${version}`;
const bom = {
    $schema: "http://cyclonedx.org/schema/bom-1.7.schema.json",
    bomFormat: "CycloneDX",
    specVersion: "1.7",
    version: 1,
    metadata: {
        timestamp: sourceDate().toISOString(),
        component: {
            type: "application",
            "bom-ref": app,
            name: APP,
            version,
            licenses: [{ expression: "MIT" }],
            purl: `pkg:github/${new URL(REPO).pathname.slice(1).toLowerCase()}@v${version}`,
            externalReferences: [{ type: "vcs", url: REPO }],
        },
    },
    components: components.sort(byRef),
    dependencies: [
        { ref: app, dependsOn: [...roots.map((id) => ref(packages.get(id))), ...Object.keys(tools).map((name) => `${name}.exe`)].sort() },
        ...crates.map((p) => ({ ref: ref(p), dependsOn: [...new Set(uses(p.id).map((id) => ref(packages.get(id))))].sort() })),
    ].sort(byRef),
};
writeFileSync(out, `${JSON.stringify(bom, null, 2)}\n`);
console.log(`✓ ${out}\n  ${crates.length} crates and ${Object.keys(tools).length} tools`);
