// npm run test:coverage

import assert from "node:assert/strict";
import { summary } from "../coverage-summary.mjs";

const file = (filename, covered, count) => ({ filename, summary: { lines: { covered, count } } });
const of = (...files) => summary({ data: [{ files }] });

const text = of(
    file("D:\\a\\GFiles\\crates\\fg-git\\src\\lib.rs", 9, 10),
    file("D:\\a\\GFiles\\crates\\fg-git\\src\\log.rs", 0, 10),
    file("/home/GFiles/crates/fg-app/src/main.rs", 1, 10),
    file("D:\\a\\GFiles\\build.rs", 0, 1000),
);
assert.match(text, /^## Code coverage: 33\.3 % of the lines$/m);
assert.match(text, /^\| fg-git \| 9 \| 20 \| 45\.0 % \|$/m);
assert.ok(text.indexOf("fg-app") < text.indexOf("fg-git"), "the least covered comes first");
assert.ok(!text.includes("1000"), "only the crates count");
assert.throws(() => of(file("D:\\other.rs", 1, 1)), /no lines/);

console.log("coverage-summary: all checks passed");
