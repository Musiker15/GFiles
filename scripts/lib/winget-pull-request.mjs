// What scripts/winget-pull-request.mjs decides without asking GitHub: which boxes of the template that microsoft/winget-pkgs
// has for its pull requests are true, and the text with those ticked.

/** Where our manifests are in winget-pkgs. */
export const PLACE = "manifests/m/Musiker15/GFiles";

/** The boxes that can be ticked here, each by a piece of its line. */
export const ITEMS = {
    cla: "Contributor License Agreement",
    alone: "there aren't other open",
    one: "only modifies one (1) manifest",
    validated: "winget validate --manifest",
    installed: "winget install --manifest",
    schema: "Manifest conforms to the",
};

/**
 * The boxes that are true.
 *
 * `others`: the open pull requests for the package, `files` and `schemas`: the paths this one changes and the
 * ManifestVersion of each manifest in it, `same`: whether these are the manifests that were tried, `validated` and
 * `installed`: what winget made of those.
 */
export function checked({ number, version, others, files, schemas, same, validated, installed, body }) {
    const wanted = body.split("\n").find((line) => line.includes(ITEMS.schema))?.match(/\[(\d+\.\d+) schema\]/)?.[1];
    const facts = {
        // Signed once with the account that opens them all. Microsoft's own check looks at it too.
        cla: true,
        // One for another version changes other manifests.
        alone: others.every((other) => other.number === number || !other.title.split(/\s+/).includes(version)),
        one: files.length > 0 && files.every((file) => file.startsWith(`${PLACE}/${version}/`)),
        validated: same && validated,
        installed: same && installed,
        // winget validate is what holds a manifest against the schema that it names.
        schema: same && validated && wanted !== undefined && schemas.length > 0 && schemas.every((schema) => schema.startsWith(`${wanted}.`)),
    };
    return Object.keys(ITEMS).filter((item) => facts[item]);
}

/** `body` with the boxes `items` ticked and `description` under its heading. `missing`: those of `items` it has no line for. */
export function fill(body, items, description) {
    const end = body.includes("\r\n") ? "\r\n" : "\n";
    const lines = body.split(/\r?\n/);
    const missing = [];
    for (const item of items) {
        const at = lines.findIndex((line) => /^- \[[ x]\] /.test(line) && line.includes(ITEMS[item]));
        if (at < 0) missing.push(item);
        else lines[at] = lines[at].replace("- [ ]", "- [x]");
    }
    const heading = lines.findIndex((line) => /^## .*Description$/.test(line));
    if (description && heading >= 0 && !lines.includes(description)) {
        const after = lines[heading + 1]?.startsWith("<!--") ? heading + 2 : heading + 1;
        lines.splice(after, 0, description);
    }
    return { body: lines.join(end), missing };
}

/** Whether two manifests say the same: wingetcreate writes them again, with a comment, quotes and line endings of its own. */
export function sameManifest(one, other) {
    const plain = (text) =>
        text
            .split(/\r?\n/)
            .filter((line) => line.trim() && !line.startsWith("#"))
            .map((line) => line.trimEnd().replace(/^([^:]+: )(["'])(.*)\2$/, "$1$3"))
            .join("\n");
    return plain(one) === plain(other);
}
