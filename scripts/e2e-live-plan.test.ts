// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import { livePlan } from "./e2e-live-plan.mjs";
import { liveTimings } from "./e2e-live-timings.mjs";

const inventory = (count = 12) => ({ errors: [], suites: Array.from({ length: count }, (_, i) => ({
  file: `${i}.spec.ts`, specs: Array.from({ length: i + 1 }, (_, n) => ({ title: `test ${n}`,
    tests: [{ projectName: "parallel", expectedStatus: "passed" }] })),
})) });
type Report = ReturnType<typeof inventory>;
/** A shard report of `report` in which every test passed after `seconds(file, title)`. */
const ran = (report: Report, seconds: (file: string, title: string) => number) => ({ suites: report.suites.map(suite => ({ ...suite,
  specs: suite.specs.map(spec => ({ ...spec, tests: spec.tests.map(test => ({ ...test, status: "expected",
    results: [{ status: "passed", duration: seconds(suite.file, spec.title) * 1000 }] })) })) })) });

test("live plans preserve whole fixtures exactly once in eight nonempty bounded jobs", () => {
  const report = inventory();
  report.suites.push({ file: "quarantined.spec.ts", specs: [{ title: "known issue", tests: [{ projectName: "parallel", expectedStatus: "skipped" }] }] });
  const shards = livePlan(report);
  expect(shards).toHaveLength(8);
  expect(shards.every(shard => shard.files.length && shard.est <= 2400)).toBe(true);
  expect(shards.flatMap(shard => shard.files).sort()).toEqual(report.suites.map(suite => suite.file).sort());
});

test("live discovery errors cannot produce an executable plan", () => {
  expect(() => livePlan({ ...inventory(), errors: [{ message: "discovery failed" }] })).toThrow("LIVE_DISCOVERY_FAILED");
});

test("empty and mixed-browser inventories cannot produce an executable plan", () => {
  expect(() => livePlan(inventory(0))).toThrow("LIVE_INVALID_INVENTORY");
  const report = inventory();
  report.suites[0].specs[0].tests.push({ projectName: "firefox", expectedStatus: "passed" });
  expect(() => livePlan(report)).toThrow("LIVE_INVALID_INVENTORY");
});

test("projects that split a file's tests plan each file once", () => {
  const report = inventory();
  for (const suite of report.suites) suite.specs[0].tests[0].projectName = "baseline";
  const shards = livePlan(report);
  expect(shards).toHaveLength(8);
  expect(shards.flatMap(shard => shard.files).sort()).toEqual(report.suites.map(suite => suite.file).sort());
});

test("capacity mismatches and an oversized fixture fail before browsers start", () => {
  expect(() => livePlan(inventory(7))).toThrow("LIVE_SHARD_CAPACITY");
  const report = inventory();
  expect(() => livePlan(report, liveTimings([ran(report, () => 5000)]).section)).toThrow("E2E_SPEC_OVER_BUDGET");
});


test("growing suites expand the matrix while preserving its forty-minute limit", () => {
  const report = inventory(24);
  const shards = livePlan(report, liveTimings([ran(report, () => 140)]).section);
  expect(shards.length).toBeGreaterThan(8);
  expect(shards.every(shard => shard.est <= 2400)).toBe(true);
  expect(shards.flatMap(shard => shard.files).sort()).toEqual(report.suites.map(suite => suite.file).sort());
});

test("renaming every title keeps each file's measured weight, so a stale table still plans from measurements", () => {
  // The run that refreshes a stale table is planned from it; plan()'s flat default reverses the plan (one long file alone).
  const report = inventory();
  const { section } = liveTimings([ran(report, file => (file === "0.spec.ts" ? 900 : 30))]);
  const renamed = { ...report, suites: report.suites.map(suite => ({ ...suite, specs: suite.specs.map(spec => ({ ...spec, title: `renamed ${spec.title}` })) })) };
  expect(livePlan(renamed, section)).toEqual(livePlan(report, section));
});

test("live plans use measured seconds and estimate an unmeasured test from its file, then from the browser", () => {
  // Nine files: 0.spec.ts holds two 600 s tests and one new test, 1-7 one 60 s test each, and new.spec.ts is unmeasured.
  const report = { errors: [], suites: [
    { file: "0.spec.ts", specs: ["a", "b", "new"].map(title => ({ title, tests: [{ projectName: "parallel", expectedStatus: "passed" }] })) },
    ...Array.from({ length: 7 }, (_, i) => ({ file: `${i + 1}.spec.ts`, specs: [{ title: "a", tests: [{ projectName: "parallel", expectedStatus: "passed" }] }] })),
    { file: "new.spec.ts", specs: [{ title: "a", tests: [{ projectName: "parallel", expectedStatus: "passed" }] }] },
  ] };
  const measured = { ...report, suites: report.suites.filter(suite => suite.file !== "new.spec.ts").map(suite => ({ ...suite, specs: suite.specs.filter(spec => spec.title !== "new") })) };
  const { section } = liveTimings([ran(measured, file => (file === "0.spec.ts" ? 600 : 60))]);
  // The CI planner lists served projects (served:parallel); the table is keyed without the project.
  const served = process.env.E2E_SERVED;
  process.env.E2E_SERVED = "1";
  try {
    // 0.spec.ts: 600 + 600 + its own mean 600; new.spec.ts: the browser's mean, (1,200 + 7 × 60) / 9 = 180. Two workers.
    expect(livePlan(report, section).map(shard => [shard.files, shard.est])).toEqual([
      [["0.spec.ts"], 300 + 1800 / 2], [["new.spec.ts"], 300 + 180 / 2], [["1.spec.ts", "7.spec.ts"], 300 + 120 / 2],
      ...[2, 3, 4, 5, 6].map(n => [[`${n}.spec.ts`], 300 + 60 / 2]),
    ]);
  } finally {
    if (served === undefined) delete process.env.E2E_SERVED;
    else process.env.E2E_SERVED = served;
  }
});

test("the timing table keeps finished tests and flags failed, cut and unrun ones", () => {
  const test1 = (title: string, status: string, expectedStatus: string, results: { status: string; duration: number }[]) =>
    ({ title, tests: [{ projectName: "firefox", status, expectedStatus, results }] });
  const { section, flagged } = liveTimings([{ suites: [{ file: "a.spec.ts", specs: [
    test1("passed", "expected", "passed", [{ status: "passed", duration: 1240 }]),
    test1("expected failure", "expected", "failed", [{ status: "failed", duration: 3000 }]),
    test1("skipped by the test", "skipped", "skipped", [{ status: "skipped", duration: 20 }]),
    test1("failed", "unexpected", "passed", [{ status: "failed", duration: 9000 }]),
    test1("timed out", "unexpected", "passed", [{ status: "timedOut", duration: 120000 }]),
    test1("cut by the cap", "skipped", "passed", [{ status: "skipped", duration: 0 }]),
    test1("never started", "skipped", "passed", []),
  ] }] }]);
  expect(Object.values(section["a.spec.ts"]).sort((a, b) => a - b)).toEqual([0, 1.2, 3]);
  expect(flagged).toEqual(["a.spec.ts › failed (failed)", "a.spec.ts › timed out (timedOut)", "a.spec.ts › cut by the cap (not run)", "a.spec.ts › never started (not run)"]);
});
