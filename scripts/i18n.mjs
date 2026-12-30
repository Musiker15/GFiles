// Glint's interface text, for its translators (docs/translating.md): finds every text in the code, writes the
// template, brings each language's catalog up to date with it, and says how far each has come. build.rs
// compiles the catalogs (locales/<code>.po) into Glint; scripts/lib/i18n.mjs says what counts as a text.
//
// Usage: node scripts/i18n.mjs <command> [code ...] [--verbose]
//   extract            write locales/glint.pot and locales/gfiles/gfiles.pot: every text in the code, with the files
//                      it's in. The second has those that only GFiles' own crates (crates/fg-*) have
//   update [code ...]  extract, then bring locales/<code>.po up to date: new texts come in empty, a text whose
//                      English changed keeps its old translation as a fuzzy guess (Glint doesn't use it until
//                      someone checks it and takes the mark off), a text the code dropped goes to the end as
//                      obsolete (#~), and its translation comes back from there, fuzzy, if the code uses it
//                      again.
//                      Every catalog when no code is given; a new code starts a catalog.
//   status [code ...]  how much of each catalog is translated, and the translations Glint can't use. Exits 1
//                      when there are any (the build leaves them out, and a test fails on them).
//   --verbose          with extract or update: the calls that translate a text from a variable, whose text
//                      needs english!("…") where it's written for this script to find it

import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { SETS, catalogStatus, extractAll, merge, parsePo, split, template, writePo } from "./lib/i18n.mjs";
import { root } from "./lib/project.mjs";

const args = process.argv.slice(2);
const verbose = args.includes("--verbose");
const [command, ...codes] = args.filter((a) => a !== "--verbose");
// A language has a catalog in each set, so one that is only in the first is listed for both.
const catalogs = () => readdirSync(join(root, SETS[0].folder)).filter((f) => f.endsWith(".po")).map((f) => f.slice(0, -3)).sort();
const write = (file, text) => {
    const before = existsSync(file) ? readFileSync(file, "utf8") : null;
    mkdirSync(dirname(file), { recursive: true });
    if (before !== text) writeFileSync(file, text);
    return before !== text;
};

function extract() {
    const { entries, variables, files } = extractAll(root);
    const templates = split(entries).map((some, i) => {
        const tmpl = template(some, SETS[i]);
        const path = `${SETS[i].folder}/${SETS[i].template}`;
        const changed = write(join(root, path), writePo(tmpl));
        console.log(`${some.length} texts in ${files} files: ${path}${changed ? "" : " (unchanged)"}`);
        return tmpl;
    });
    if (verbose && variables.length) {
        console.log(`\n${variables.length} calls translate a text from a variable: where that text is written, it needs english!("…") (a table's) or t!:`);
        for (const v of variables) console.log(`  ${v.file}:${v.line}  ${v.call}`);
    }
    return templates;
}

function update(templates) {
    for (const code of codes.length ? codes : catalogs()) {
        if (!/^[a-z]{2,3}(-[A-Za-z0-9]+)*$/.test(code)) throw new Error(`"${code}" isn't a language code like zh-CN`);
        for (const [i, tmpl] of templates.entries()) {
            const path = `${SETS[i].folder}/${code}.po`;
            const file = join(root, path);
            const catalog = existsSync(file) ? parsePo(readFileSync(file, "utf8")) : null;
            const merged = writePo(merge(tmpl, catalog, code));
            const changed = write(file, merged);
            console.log(`${path}: ${catalog ? (changed ? "brought up to date" : "already up to date") : "started"}; ${summary(catalogStatus(tmpl, parsePo(merged)))}`);
        }
    }
}

function summary(s) {
    const pct = s.total ? Math.floor((s.translated * 100) / s.total) : 0;
    const parts = [`${s.translated} of ${s.total} translated (${pct}%)`];
    if (s.fuzzy) parts.push(`${s.fuzzy} fuzzy`);
    if (s.forms?.total) parts.push(`${s.forms.translated} of ${s.forms.total} count forms`);
    if (s.obsolete) parts.push(`${s.obsolete} obsolete`);
    return parts.join(", ");
}

function status() {
    const made = split(extractAll(root).entries);
    let problems = 0;
    for (const code of codes.length ? codes : catalogs()) {
        for (const [i, set] of SETS.entries()) {
            const pot = join(root, set.folder, set.template);
            const tmpl = existsSync(pot) ? parsePo(readFileSync(pot, "utf8")) : template(made[i], set);
            const path = `${set.folder}/${code}.po`;
            if (!existsSync(join(root, path))) {
                console.log(`${path}: there is none (node scripts/i18n.mjs update ${code} starts it)`);
                continue;
            }
            const s = catalogStatus(tmpl, parsePo(readFileSync(join(root, path), "utf8")));
            console.log(`${path}: ${summary(s)}`);
            if (s.missing || s.stale) console.log(`  ${s.missing} new texts and ${s.stale} dropped ones since its last update: node scripts/i18n.mjs update ${code}`);
            for (const p of s.problems) console.log(`  line ${p.line}: ${JSON.stringify(p.msgid)}: ${p.why}`);
            problems += s.problems.length;
        }
    }
    if (problems) {
        console.log(`\n${problems} translations can't be used as they are; Glint shows their English until they're fixed.`);
        process.exitCode = 1;
    }
}

try {
    if (command === "extract") extract();
    else if (command === "update") update(extract());
    else if (command === "status") status();
    else {
        console.error("Usage: node scripts/i18n.mjs extract | update [code ...] | status [code ...] [--verbose]");
        process.exitCode = 2;
    }
} catch (e) {
    console.error(`✗ ${e.message}`);
    process.exitCode = 1;
}
