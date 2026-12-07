// SPDX-License-Identifier: LicenseRef-Proprietary
import assert from "node:assert/strict";
import {spawnSync} from "node:child_process";
import {mkdtempSync, readFileSync, rmSync, writeFileSync} from "node:fs";
import {tmpdir} from "node:os";
import {join} from "node:path";
import test from "node:test";
import { flakyTests, reportFailed, reportIdentities, specRows } from "./e2e-live-report.mjs";

// Spawned reports keep their made-up results out of the real job summary.
const { GITHUB_STEP_SUMMARY: _, ...ownSummary } = process.env;

const result = (status, expectedStatus = "passed") => ({
  projectName: "parallel",
  status,
  expectedStatus,
  results: status === "skipped" ? [] : [{ status: status === "unexpected" ? "failed" : "passed" }],
});

test("reports pass, fail, flaky and deliberate skip counts per project and spec", () => {
  const report = { errors: [], suites: [{ file: "a.spec.ts", specs: [
    { title: "pass", tests: [result("expected")] },
    { title: "fail", tests: [result("unexpected")] },
    { title: "flake", tests: [result("flaky")] },
    { title: "skip", tests: [result("skipped", "skipped")] },
  ] }] };
  assert.deepEqual(specRows([report]), [{
    spec: "parallel/a.spec.ts", passed: 1, expectedFailures: 0, failed: 1, flaky: 1, skipped: 1, unexecuted: 0,
  }]);
});

test("missing execution and runner errors cannot look green", () => {
  const report = { errors: [{ message: "worker exited" }], suites: [{ file: "b.spec.ts", specs: [
    { title: "missing", tests: [{ ...result("skipped"), expectedStatus: "passed" }] },
  ] }] };
  const rows = specRows([report]);
  assert.deepEqual(rows, [{
    spec: "parallel/b.spec.ts", passed: 0, expectedFailures: 0, failed: 0, flaky: 0, skipped: 0, unexecuted: 1,
  }]);
  assert.equal(reportFailed([report], rows), true);
  assert.throws(() => specRows([{ errors: [], suites: [] }]), /no specs/);
});

test("each failing result independently fails the report", () => {
  const green = { passed: 1, expectedFailures: 0, failed: 0, flaky: 0, skipped: 0, unexecuted: 0 };
  assert.equal(reportFailed([{ errors: [{ message: "worker exited" }] }], [green]), true, "runner error");
  for (const field of ["failed", "unexecuted"]) {
    assert.equal(reportFailed([{ errors: [] }], [{ ...green, [field]: 1 }]), true, field);
  }
  assert.equal(reportFailed([{ errors: [] }], [{ ...green, flaky: 1 }]), false, "a flaky test passed on its retry");
  assert.equal(reportFailed([{ errors: [] }], [green]), false, "green report");
});

test("a test that passed only on its retry is named for the fix list; one that failed both tries fails the shard", t => {
  const directory = mkdtempSync(join(tmpdir(), "live-flaky-"));
  t.after(() => rmSync(directory, {recursive: true, force: true}));
  const tries = (...statuses) => ({ projectName: "firefox", status: statuses.at(-1) === "passed" ? (statuses.length > 1 ? "flaky" : "expected") : "unexpected",
    expectedStatus: "passed", results: statuses.map(status => ({ status })) });
  const spec = (title, line, test) => ({ id: title, title, line, tests: [test] });
  const report = join(directory, "report.json");
  const run = specs => {
    writeFileSync(report, JSON.stringify({ suites: [{ file: "a.spec.ts", specs }] }));
    return spawnSync(process.execPath, [join(import.meta.dirname, "e2e-live-report.mjs"), report], { encoding: "utf8", env: ownSummary });
  };
  assert.deepEqual(flakyTests([{ suites: [{ file: "b.spec.ts", title: "b.spec.ts", suites: [{ title: "group", specs: [spec("flake", 4, tries("failed", "passed"))] }] }] }]),
    ["firefox/b.spec.ts:4 › group › flake"], "describe titles keep tests from one loop apart");
  const flaky = run([spec("steady", 3, tries("passed")), spec("flake", 7, tries("failed", "passed"))]);
  assert.equal(flaky.status, 0, flaky.stderr);
  assert.deepEqual(flakyTests([JSON.parse(readFileSync(report, "utf8"))]), ["firefox/a.spec.ts:7 › flake"]);
  assert.match(flaky.stdout, /^::warning title=Flaky browser test::firefox\/a\.spec\.ts:7 › flake$/m);
  assert.match(flaky.stdout, /#### Flaky: passed only on retry\n\n- `firefox\/a\.spec\.ts:7 › flake`/);
  const alone = run([spec("flake", 7, tries("failed", "passed"))]);
  assert.equal(alone.status, 0, "a shard whose only test passed on its retry ran and passed");
  assert.match(alone.stdout, /^::warning title=Flaky browser test::firefox\/a\.spec\.ts:7 › flake$/m);
  assert.match(alone.stdout, /- `firefox\/a\.spec\.ts:7 › flake`/);
  const twice = run([spec("steady", 3, tries("passed")), spec("broken", 9, tries("failed", "failed"))]);
  assert.equal(twice.status, 1, "a test that failed both tries still fails the shard");
  assert.doesNotMatch(twice.stdout, /::warning/);
});

test("an interrupted result is unexecuted", () => {
  const report = { errors: [], suites: [{ file: "c.spec.ts", specs: [{
    title: "interrupted",
    tests: [{ ...result("expected"), results: [{ status: "interrupted" }] }],
  }] }] };
  assert.deepEqual(specRows([report]), [{
    spec: "parallel/c.spec.ts", passed: 0, expectedFailures: 0, failed: 0, flaky: 0, skipped: 0, unexecuted: 1,
  }]);
});


test("an expected failure is executed separately from a pass and an all-skipped shard fails", () => {
  const rowsFor = test => specRows([{suites: [{file: "a", specs: [{tests: [test]}]}]}]);
  const rows = rowsFor({...result("expected", "failed"), results: [{status: "failed"}]});
  assert.equal(rows[0].passed, 0);
  assert.equal(rows[0].expectedFailures, 1);
  assert.equal(reportFailed([{}], rows), false);
  assert.equal(reportFailed([{}], rowsFor(result("skipped", "skipped"))), true);
  assert.equal(reportFailed([{}], rowsFor({...result("expected"), results: []})), true);
});

test("live shard identities include project and nested specs and reject duplicates", () => {
  const suite = {suites: [{specs: [{id: "example", tests: [{projectName: "parallel"}]}]}]};
  assert.deepEqual(reportIdentities([suite]), [JSON.stringify(["parallel", "example"])]);
  assert.throws(() => reportIdentities([suite, suite]), /duplicate/);
});


test("the shard command rejects missing and surplus executions even when every reported test passed", t => {
  const directory = mkdtempSync(join(tmpdir(), "live-shard-"));
  t.after(() => rmSync(directory, {recursive: true, force: true}));
  const expected = join(directory, "expected.json");
  const report = join(directory, "report.json");
  const spec = id => ({id, tests: [result("expected")]});
  writeFileSync(expected, JSON.stringify(reportIdentities([{specs: [spec("first"), spec("second")]}])));
  for (const [ids, passes] of [[["first", "second"], true], [["first"], false], [["first", "second", "third"], false]]) {
    writeFileSync(report, JSON.stringify({suites: [{file: "a.spec.ts", specs: ids.map(spec)}]}));
    const run = spawnSync(process.execPath, [join(import.meta.dirname, "e2e-live-report.mjs"), "--expected", expected, report], {encoding: "utf8", env: ownSummary});
    assert.equal(run.status, passes ? 0 : 1, run.stderr);
    if (!passes) assert.match(run.stderr, /test identities differ/);
  }
});
