// SPDX-License-Identifier: LicenseRef-Proprietary
// The live journeys' measured test durations, which scripts/e2e-live-plan.mjs plans the CI shards from. A runner keeps
// no timings between jobs, so the table lives in the repository. Refresh it from a complete live run's reports:
//   gh run download <run id> -p 'e2e-live-*' -D <dir> && node scripts/e2e-live-timings.mjs <dir>
import { createHash } from "node:crypto";
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";

export const TABLE = new URL("./e2e-live-timings.json", import.meta.url);
// Titles are hashed: most are Korean, and the repository's Hangul ratchet counts every line that holds them.
const hash = id => createHash("sha256").update(id).digest("base64url").slice(0, 12);

/**
 * The measured seconds of a test from listedTests() in one browser's table section, or undefined. The section is keyed
 * by file, then by test without its project, which the CI planner lists with a served: prefix.
 */
export const measuredSeconds = (section, test) => section[test.file]?.[hash(test.key.slice(test.key.indexOf(" › ") + 3))];

/** One browser's section from its shard reports: tests that finished, and the failed or unrun ones it leaves out. */
export function liveTimings(reports) {
  const section = {}, flagged = [];
  const visit = (suite, file, titles) => {
    for (const spec of suite.specs ?? []) for (const test of spec.tests ?? []) {
      const id = [file, ...titles, spec.title].join(" › ");
      const result = test.results?.at(-1);
      // A test the global timeout stopped reads skipped against an expected pass (scripts/e2e-live-report.mjs).
      if (result && (test.status === "expected" || (test.status === "skipped" && test.expectedStatus === "skipped")))
        (section[file] ??= {})[hash(id)] = Math.round(result.duration / 100) / 10;
      else flagged.push(`${id} (${test.status === "skipped" || !result ? "not run" : result.status})`);
    }
    for (const child of suite.suites ?? []) visit(child, file, [...titles, child.title]);
  };
  for (const report of reports) for (const suite of report.suites ?? []) visit(suite, suite.file, []);
  return { section, flagged };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [dir] = process.argv.slice(2);
  const sorted = object => Object.fromEntries(Object.keys(object).sort().map(key => [key, object[key]]));
  const table = {};
  for (const browser of ["chromium", "firefox"]) {
    // The numbered journey shards only: the auxiliary suites (clock, coldstart and the rest) are not planned.
    const reports = readdirSync(dir).filter(name => new RegExp(`^e2e-live-${browser}-\\d+$`).test(name)).flatMap(name => {
      const reportDir = path.join(dir, name, ".cache/e2e-live");
      return readdirSync(reportDir).filter(file => file.endsWith(".json")).map(file => JSON.parse(readFileSync(path.join(reportDir, file), "utf8")));
    });
    if (!reports.length) throw new Error(`no e2e-live-${browser}-<shard> reports under ${dir}`);
    const { section, flagged } = liveTimings(reports);
    table[browser] = sorted(Object.fromEntries(Object.entries(section).map(([file, tests]) => [file, sorted(tests)])));
    console.log(`${browser}: ${Object.values(section).reduce((n, tests) => n + Object.keys(tests).length, 0)} tests measured, ${flagged.length} left out`);
    for (const id of flagged) console.log(`  ${id}`);
  }
  writeFileSync(TABLE, `${JSON.stringify(table, null, 1)}\n`);
}
