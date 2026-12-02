// SPDX-License-Identifier: LicenseRef-Proprietary
// Pull requests only (npm run check): a live run must plan from a stale table, since its reports are what refreshes it.
import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import test from "node:test";
import { promisify } from "node:util";
import { measuredSeconds } from "./e2e-live-timings.mjs";
import { listedTests } from "./e2e-timings.mjs";

const root = process.env.CONSOLE_TEST_ROOT ?? path.resolve(import.meta.dirname, "..");

test("the live timing table measures most of each browser's live inventory", async t => {
  // The planner estimates an unmeasured test from its file's mean, which drifts as tests are added or changed.
  const table = JSON.parse(readFileSync(path.join(root, "scripts/e2e-live-timings.json"), "utf8"));
  const workflow = readFileSync(path.join(root, ".github/workflows/e2e-live.yml"), "utf8");
  const dir = mkdtempSync(path.join(tmpdir(), "live-timings-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  await Promise.all([["chromium", "parallel"], ["firefox", "firefox"]].map(async ([browser, project]) => {
    // The same inventory the live build plans: the specs it runs in their own jobs are left out there too.
    const invert = workflow.match(new RegExp(`--list --grep-invert='([^']+)' --project=${project} `))?.[1];
    assert.ok(invert, `${browser}: the live build's inventory command was not found`);
    const output = path.join(dir, `${browser}.json`);
    const env = { ...process.env, E2E_BROWSER: browser, PLAYWRIGHT_JSON_OUTPUT_FILE: output, ...(browser === "firefox" ? { E2E_XBROWSER: "1" } : {}) };
    delete env.NODE_TEST_CONTEXT;
    await promisify(execFile)(process.execPath, ["node_modules/@playwright/test/cli.js", "test", "--list", `--grep-invert=${invert}`, `--project=${project}`, "--reporter=json"],
      { cwd: root, env, maxBuffer: 64 * 1024 * 1024 });
    const report = JSON.parse(readFileSync(output, "utf8"));
    const tests = listedTests(report);
    const files = Object.keys(table[browser] ?? {});
    // A new spec has no file mean to fall back on, and a removed one means the table no longer describes this suite.
    const unmeasured = [...new Set(tests.map(test => test.file))].filter(file => !files.includes(file));
    const removed = files.filter(file => !report.suites.some(suite => suite.file === file));
    assert.deepEqual({ unmeasured, removed }, { unmeasured: [], removed: [] },
      `${browser}: the live timing table must name exactly the live specs; refresh scripts/e2e-live-timings.json from a live run of this branch (scripts/e2e-live-timings.mjs)`);
    const measured = tests.filter(test => measuredSeconds(table[browser] ?? {}, test) !== undefined).length;
    assert.ok(tests.length && measured >= 0.9 * tests.length,
      `${browser}: ${measured} of ${tests.length} live tests measured; refresh scripts/e2e-live-timings.json from a complete live run of this branch (scripts/e2e-live-timings.mjs)`);
  }));
});
