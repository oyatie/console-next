// SPDX-License-Identifier: LicenseRef-Proprietary
import { appendFileSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { reportIdentities } from "./e2e-live-report.mjs";
import { measuredSeconds, TABLE } from "./e2e-live-timings.mjs";
import { listedTests, plan } from "./e2e-timings.mjs";

const mean = values => (values?.length ? values.reduce((a, b) => a + b, 0) / values.length : undefined);

/** `measured` is one browser's section of scripts/e2e-live-timings.json. */
export function livePlan(report, measured = {}) {
  if (report.errors?.length) throw new Error("LIVE_DISCOVERY_FAILED");
  const tests = listedTests(report);
  // A shard lists bare spec paths, which run a file's tests in every project listing them: a test in two projects (two
  // browsers in one inventory) would run twice. Projects that split a file's tests (the mock suite's styles) plan as one.
  const ids = tests.map(test => test.key.slice(test.key.indexOf(" › ")));
  if (!tests.length || new Set(ids).size !== ids.length) throw new Error("LIVE_INVALID_INVENTORY");
  const project = [...new Set(tests.map(test => test.project))].join("+");
  // A test the table lacks is estimated at its file's measured mean, else the browser's. Durations run from under a
  // second to minutes, so plan()'s median default would count a new test at a fifth of the mean.
  const seconds = tests.map(test => measuredSeconds(measured, test));
  const byFile = new Map();
  tests.forEach((test, i) => seconds[i] !== undefined && byFile.set(test.file, [...(byFile.get(test.file) ?? []), seconds[i]]));
  const all = mean([...byFile.values()].flat());
  const timings = {};
  tests.forEach((test, i) => {
    const s = seconds[i] ?? mean(byFile.get(test.file)) ?? all;
    if (s !== undefined) timings[test.key] = { s };
  });
  // boot: setup and the slower worker's tail measure 30-60 s a shard; the rest is headroom for runner speed and for a
  // file whose tests share one worker, which runs about twice its estimate.
  const shards = plan(tests.map(test => ({ ...test, project })), timings, { target: 2400, boot: 300, workers: 2, strict: true, minShards: 8 });
  if (shards.length < 8) throw new Error("LIVE_SHARD_CAPACITY: expected at least eight nonempty shards within 40 minutes");
  // Explicitly skipped files must remain visible in the live reports.
  const planned = new Set(shards.flatMap(shard => shard.files));
  for (const { file } of report.suites) if (!planned.has(file)) shards.at(-1).files.push(file);
  return shards;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [input, output, browser] = process.argv.slice(2);
  const inventory = JSON.parse(readFileSync(input, "utf8"));
  // Firefox mocked states plan from plan()'s default estimate, which runs long for them (37 minutes a shard planned,
  // 12-18 measured), so they need no measurements; the journeys refuse to plan without theirs.
  const measured = JSON.parse(readFileSync(TABLE, "utf8"))[browser] ?? {};
  if (browser !== "firefox-states" && !Object.keys(measured).length) throw new Error(`LIVE_TIMINGS_MISSING: scripts/e2e-live-timings.json has no ${browser} section`);
  const shards = livePlan(inventory, measured);
  const auxiliaryJobs = { chromium: 6, firefox: 5, "firefox-states": 0 };
  if (!Object.hasOwn(auxiliaryJobs, browser) || shards.length + auxiliaryJobs[browser] > 256)
    throw new Error("LIVE_SHARD_CAPACITY: unsupported browser or matrix exceeds 256 jobs");
  mkdirSync(output, { recursive: true });
  const byFile = new Map(inventory.suites.map(suite => [suite.file, suite]));
  shards.forEach((shard, index) => {
    const prefix = path.join(output, `${browser}-${index + 1}`);
    writeFileSync(`${prefix}.txt`, `${shard.files.join("\n")}\n`);
    writeFileSync(`${prefix}.json`, JSON.stringify(reportIdentities(shard.files.map(file => byFile.get(file)))));
  });
  if (process.env.GITHUB_OUTPUT) {
    const indices = shards.map((_, index) => index + 1);
    appendFileSync(process.env.GITHUB_OUTPUT, `${browser}=${JSON.stringify(indices)}\n${browser}-count=${indices.length}\n`);
  }
  writeFileSync(path.join(output, `${browser}.json`), `${JSON.stringify(shards, null, 2)}\n`);
  const listed = listedTests(inventory);
  console.log(`${browser}: ${listed.filter(test => measuredSeconds(measured, test) !== undefined).length} of ${listed.length} tests measured`);
  console.log(shards.map((shard, index) => `${browser} ${index + 1}: estimated ${Math.round(shard.est)}s, ${shard.files.length} specs`).join("\n"));
}
