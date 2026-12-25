// How much of each crate the tests run, as a Markdown table, from `cargo llvm-cov report --json --summary-only`.
//
// Usage: node scripts/coverage-summary.mjs <coverage.json>

import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

const percent = (covered, count) => (count ? `${((100 * covered) / count).toFixed(1)} %` : "none");

/** The table for what cargo-llvm-cov wrote, the crates with the least coverage first. */
export function summary(report) {
    const crates = new Map();
    const total = { count: 0, covered: 0 };
    for (const { filename, summary } of report.data[0].files) {
        const name = /[\\/]crates[\\/]([^\\/]+)[\\/]/.exec(filename)?.[1];
        if (!name) continue;
        const crate = crates.get(name) ?? { count: 0, covered: 0 };
        for (const sum of [crate, total]) {
            sum.count += summary.lines.count;
            sum.covered += summary.lines.covered;
        }
        crates.set(name, crate);
    }
    if (!total.count) throw new Error("the report has no lines of any crate");
    const share = ([, { count, covered }]) => (count ? covered / count : 1);
    const rows = [...crates].sort((a, b) => share(a) - share(b) || a[0].localeCompare(b[0]));
    return [
        `## Code coverage: ${percent(total.covered, total.count)} of the lines`,
        "",
        "| Crate | Lines run by tests | Lines | Coverage |",
        "| --- | ---: | ---: | ---: |",
        ...rows.map(([name, { count, covered }]) => `| ${name} | ${covered} | ${count} | ${percent(covered, count)} |`),
        "",
    ].join("\n");
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
    console.log(summary(JSON.parse(readFileSync(process.argv[2], "utf8"))));
}
