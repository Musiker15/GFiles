// Proves scripts/lib/winget-pull-request.mjs without GitHub: which boxes of Microsoft's template it ticks, and that it
// leaves alone what nobody checked.
//
// Usage: node scripts/lib/winget-pull-request.test.mjs      (npm run test:winget)

import assert from "node:assert/strict";
import { ITEMS, checked, fill, sameManifest } from "./winget-pull-request.mjs";

let checks = 0;
const check = (name, fn) => {
    fn();
    checks++;
    console.log(`  ok  ${name}`);
};

// The template as wingetcreate 1.28 sends it, after Microsoft's bot added the last line.
const BODY = `<!-- PR Title Format: "New package: Publisher.Name version X.Y.Z" or "Update: Publisher.Name to X.Y.Z" -->

## 📖 Description
<!-- Describe what this PR changes. For manifest submissions, include the package name and version. -->

## ✅ Checklist
<!-- Place an "x" between the brackets to check an item. e.g: [x] -->

- [ ] Signed the [Contributor License Agreement](https://cla.opensource.microsoft.com)
- [ ] Linked to an issue (if applicable)
  <!-- Example: Resolves #328283 -->
  - Resolves #[Issue Number]

## 📦 Manifest Checklist

- [ ] Checked that there aren't other open [pull requests](https://github.com/microsoft/winget-pkgs/pulls) for the same manifest update/change
- [ ] This PR only modifies one (1) manifest
- [ ] Validated manifest locally with \`winget validate --manifest <path>\` ([validation guide](https://github.com/microsoft/winget-pkgs/blob/master/doc/ValidationFailureGuide.md))
- [ ] Tested manifest locally with \`winget install --manifest <path>\`
- [ ] Manifest conforms to the [1.28 schema](https://github.com/microsoft/winget-pkgs/tree/master/doc/manifest/schema/1.28.0)

> **Note:** \`<path>\` is the directory containing the manifest you're submitting.
 ###### Microsoft Reviewers: [Open in CodeFlow](https://microsoft.github.io/open-pr/?codeflow=1)
`;
const ticked = (body) => body.split("\n").filter((line) => line.startsWith("- [x]")).length;
const manifest = (version) => `# Created using wingetcreate 1.28.1.0\r\nPackageVersion: 0.1.0\r\nShort: 'a: b'\r\nManifestVersion: ${version}\r\n`;
const all = {
    number: 7,
    version: "0.1.0",
    others: [],
    files: ["installer", "locale.en-US", ""].map((part) => `manifests/m/Musiker15/GFiles/0.1.0/Musiker15.GFiles${part && `.${part}`}.yaml`),
    schemas: ["1.28.0", "1.28.0", "1.28.0"],
    same: true,
    validated: true,
    installed: true,
    body: BODY,
};

check("ticks what was checked, and leaves the issue nobody has", () => {
    const { body, missing } = fill(BODY, checked(all), "GFiles 0.1.0.");
    assert.equal(ticked(body), 6);
    assert.match(body, /- \[x\] Signed the \[Contributor License Agreement\]/);
    assert.match(body, /- \[ \] Linked to an issue/);
    assert.deepEqual(missing, []);
});

check("says what the pull request is, once", () => {
    const once = fill(BODY, [], "GFiles 0.1.0.").body;
    assert.match(once, /## 📖 Description\n<!--[^\n]+-->\nGFiles 0\.1\.0\.\n/);
    assert.equal(fill(once, [], "GFiles 0.1.0.").body, once);
});

check("changes nothing else, with either line ending", () => {
    const back = fill(BODY, Object.keys(ITEMS), "").body.replaceAll("- [x]", "- [ ]");
    assert.equal(back, BODY.replaceAll("- [x]", "- [ ]"));
    const windows = fill(BODY.replaceAll("\n", "\r\n"), checked(all), "GFiles 0.1.0.").body;
    assert.equal(windows, fill(BODY, checked(all), "GFiles 0.1.0.").body.replaceAll("\n", "\r\n"));
});

check("leaves a box empty that isn't true", () => {
    const without = (change) => Object.keys(ITEMS).filter((item) => !checked({ ...all, ...change }).includes(item));
    assert.deepEqual(without({}), []);
    const open = (number, version) => ({ number, title: `New package: Musiker15.GFiles version ${version}` });
    assert.deepEqual(without({ others: [open(7, "0.1.0"), open(9, "0.1.0")] }), ["alone"]);
    assert.deepEqual(without({ others: [open(7, "0.1.0")] }), []);
    // Another version is another manifest.
    assert.deepEqual(without({ others: [open(7, "0.1.0"), open(9, "0.1.1"), open(10, "0.1.0.1")] }), []);
    assert.deepEqual(without({ files: [...all.files, "manifests/m/Musiker15/Other/1.0.0/Musiker15.Other.yaml"] }), ["one"]);
    assert.deepEqual(without({ files: [] }), ["one"]);
    assert.deepEqual(without({ validated: false }), ["validated", "schema"]);
    assert.deepEqual(without({ installed: false }), ["installed"]);
    // What was tried isn't what the pull request has.
    assert.deepEqual(without({ same: false }), ["validated", "installed", "schema"]);
});

check("the schema is the one the template asks for", () => {
    const schema = (change) => checked({ ...all, ...change }).includes("schema");
    assert.equal(schema({ schemas: ["1.28.0", "1.10.0", "1.28.0"] }), false);
    assert.equal(schema({ schemas: [] }), false);
    assert.equal(schema({ body: BODY.replaceAll("1.28", "1.30") }), false);
    assert.equal(schema({ body: "something else" }), false);
});

check("tells which box a new template no longer has", () => {
    const { missing } = fill(BODY.replace("This PR only modifies one (1) manifest", "One manifest"), checked(all), "");
    assert.deepEqual(missing, ["one"]);
});

check("a manifest is the same but for comments, quotes and line endings", () => {
    assert.ok(sameManifest(manifest("1.28.0"), 'PackageVersion: 0.1.0\nShort: "a: b"\nManifestVersion: 1.28.0\n'));
    assert.ok(!sameManifest(manifest("1.28.0"), manifest("1.10.0")));
});

console.log(`${checks} checks passed`);
