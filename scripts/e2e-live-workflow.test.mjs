// SPDX-License-Identifier: LicenseRef-Proprietary
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import test from "node:test";
import yaml from "js-yaml";

const root = process.env.CONSOLE_TEST_ROOT ?? path.resolve(import.meta.dirname, "..");
const read = (file) => readFileSync(path.join(root, file), "utf8");

test("live E2E builds one candidate and runs at most four Chromium shards before Firefox", () => {
  const workflow = yaml.load(read(".github/workflows/e2e-live.yml"));
  assert.deepEqual(Object.keys(workflow.on).sort(), ["workflow_call", "workflow_dispatch"]);
  assert.equal(workflow.on.workflow_call, null, "the nightly production run calls it at its own commit, with no inputs");
  assert.equal(workflow.on.merge_group, undefined);
  assert.equal(workflow.concurrency.group, "e2e-live-${{ github.workflow == 'Nightly production candidate' && 'nightly' || github.ref }}");
  assert.equal(workflow.concurrency["cancel-in-progress"], false);

  const { build, chromium, firefox } = workflow.jobs;
  const cargo = build.steps.find((step) => step.run?.includes("cargo build"));
  assert.match(cargo.run, /--release/);
  assert.match(cargo.run, /full,e2e-test-support/);
  const artifact = build.steps.find((step) => step.uses?.startsWith("actions/upload-artifact@"));
  assert.ok(artifact);
  assert.deepEqual(chromium.needs, ["build"]);
  assert.deepEqual(firefox.needs, ["build", "chromium"]);
  assert.match(firefox.if, /needs\.build\.result == 'success'/);
  for (const job of [chromium, firefox]) {
    assert.equal(job.strategy.matrix.shard, `\${{ fromJSON(needs.build.outputs.${job === chromium ? "chromium" : "firefox"}) }}`);
    assert.equal(job.strategy["max-parallel"], 4);
    assert.ok(job.services.postgres.image.includes("@sha256:"));
    assert.ok(job.steps.some((step) => step.uses?.startsWith("actions/download-artifact@") && step.with.name === artifact.with.name));
    const run = job.steps.find((step) => step.run?.includes("e2e-live-report.mjs"));
    assert.ok(run);
    assert.deepEqual(run.run.match(/--retries=\d+ --reporter/g), ["--retries=1 --reporter"], "a live test retries once and is reported as flaky by name");
    assert.doesNotMatch(run.run, /--fail-on-flaky-tests/, "only a test that failed both tries fails the shard");
    assert.equal(job.env.E2E_FLAKY_NAMED, "1", "the live configs name a flaky test instead of failing on it");
    assert.match(run.env.CONSOLE_DEV_POSTGRES_CONTAINER, /job\.services\.postgres\.id/);
  }
});

test("under CI a test that passes only on its retry fails the run, unless the live suite names it", t => {
  // The real config decides: the CLI can force failOnFlakyTests on but never off.
  mkdirSync(path.join(root, ".cache"), { recursive: true });
  const dir = mkdtempSync(path.join(root, ".cache", "flaky-probe-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  writeFileSync(path.join(dir, "probe.config.ts"), `import base from "../../playwright.config";
export default { ...base, testDir: ".", testMatch: "probe.spec.ts", globalSetup: undefined, webServer: undefined, projects: [{ name: "probe" }], reporter: "line", outputDir: "out" };\n`);
  writeFileSync(path.join(dir, "probe.spec.ts"), `import { test } from "@playwright/test";
test("passes only on its retry", () => { if (test.info().retry === 0) throw new Error("first try"); });\n`);
  const { E2E_FLAKY_NAMED: _, ...env } = process.env;
  for (const [named, status] of [[undefined, 1], ["1", 0]]) {
    const run = spawnSync("npx", ["playwright", "test", "-c", path.join(dir, "probe.config.ts")], { cwd: root, encoding: "utf8",
      env: { ...env, CI: "1", ...(named && { E2E_FLAKY_NAMED: named }) } });
    assert.equal(run.status, status, `E2E_FLAKY_NAMED=${named}: ${run.stdout}${run.stderr}`);
    assert.match(run.stdout, /1 flaky/);
  }
});

test("the promotion gate names exactly the live jobs, shards and steps this workflow runs", () => {
  const { jobs } = yaml.load(read(".github/workflows/e2e-live.yml"));
  const { liveBrowserJobs } = JSON.parse(read("deploy/gates.json"));
  const named = Object.values(jobs).map(job => [job.name.replace("${{ matrix.shard }}", "{shard}"), job]);
  // The gate refuses a run with a job it does not name, as well as one missing a job it names.
  assert.deepEqual(liveBrowserJobs.map(entry => entry.job).sort(), named.map(([name]) => name).sort());
  for (const { job: name, steps, shards = [] } of liveBrowserJobs) {
    const job = named.find(([candidate]) => candidate === name)[1];
    assert.deepEqual([...shards].sort(), (job.strategy?.matrix.include ?? []).map(entry => entry.shard).sort(), `${name}: named shards`);
    for (const step of steps) assert.equal(job.steps.filter(entry => entry.name === step).length, 1, `${name}: one step ${step}`);
  }
});

test("all three live browser projects exclude backend-free suites while retaining live journeys", t => {
  const directory = mkdtempSync(path.join(tmpdir(), "live-selection-"));
  t.after(() => rmSync(directory, { recursive: true, force: true }));
  for (const [project, browser] of [["parallel", "chromium"], ["firefox", "firefox"], ["webkit", "webkit"]]) {
    const output = path.join(directory, `${project}.json`);
    const env = { ...process.env, E2E_BROWSER: browser, PLAYWRIGHT_JSON_OUTPUT_FILE: output };
    delete env.NODE_TEST_CONTEXT;
    const selection = "first-run-solo|error-beacon|coldstart/|mock/|states/|live-renew.server-expiry|layout/layout.spec|perf/.*.test|visual.spec";
    const result = spawnSync(process.execPath, ["node_modules/@playwright/test/cli.js", "test", selection, "--list", `--project=${project}`, "--reporter=json"], {
      cwd: root, encoding: "utf8", maxBuffer: 64 * 1024 * 1024, timeout: 60_000,
      env,
    });
    assert.equal(result.status, 0, result.stdout + result.stderr);
    const report = JSON.parse(readFileSync(output, "utf8"));
    assert.deepEqual(report.errors, []);
    const files = [];
    const visit = suites => suites.forEach(suite => {
      if (suite.file) files.push(suite.file.replaceAll("\\", "/"));
      visit(suite.suites ?? []);
    });
    visit(report.suites);
    for (const file of files) {
      assert.doesNotMatch(file, /(?:^|\/)(?:coldstart|mock|states)\/|live-renew\.server-expiry\.spec\.ts$|(?:^|\/)layout\/layout\.spec\.ts$|(?:^|\/)perf\/.*\.test\.ts$/, `${project}: ${file}`);
      if (browser !== "chromium") assert.doesNotMatch(file, /visual\.spec\.ts/, file);
    }
    for (const spec of ["first-run-solo.spec.ts", "error-beacon.spec.ts"])
      assert.ok(files.some(file => file.endsWith(spec)), `${project} must retain ${spec}`);
  }
});

test("Firefox live discovery preserves Chromium's live scope except visual baselines", { skip: !process.env.E2E_LIVE_INVENTORY }, () => {
  const dir = mkdtempSync(path.join(tmpdir(), "live-inventory-"));
  const discover = (browser) => {
    const output = path.join(dir, `${browser}.json`);
    const result = spawnSync(process.execPath, [path.join(root, "node_modules/@playwright/test/cli.js"),
      "test", "--list", `--project=${browser === "firefox" ? "firefox" : "parallel"}`, "--reporter=json"],
    { cwd: root, encoding: "utf8", env: { ...process.env, E2E_BROWSER: browser, PLAYWRIGHT_JSON_OUTPUT_FILE: output } });
    assert.equal(result.status, 0, result.stdout + result.stderr);
    const report = JSON.parse(readFileSync(output, "utf8"));
    assert.deepEqual(report.errors, []);
    const keys = [];
    const visit = (suite, titles = []) => {
      for (const spec of suite.specs ?? []) if (!spec.file.endsWith("visual.spec.ts")) keys.push([spec.file, ...titles, spec.title].join(" › "));
      for (const child of suite.suites ?? []) visit(child, [...titles, child.title]);
    };
    report.suites.forEach(suite => visit(suite));
    return keys.sort();
  };
  try {
    const chromium = discover("chromium");
    assert.ok(chromium.length > 0);
    assert.deepEqual(discover("firefox"), chromium);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test("a stale timing table never stops the live run that refreshes it; pull requests check its coverage", () => {
  // The live run plans an unmeasured test from its file's or browser's mean; its reports are the only refresh source.
  const workflow = yaml.load(read(".github/workflows/e2e-live.yml"));
  const tests = Object.values(workflow.jobs).flatMap(job => job.steps ?? []).flatMap(step => step.run?.match(/\S+\.test\.mjs/g) ?? []);
  assert.ok(tests.length);
  for (const file of tests) assert.doesNotMatch(read(file), /e2e-live-timings\.json["'`]/, `${file} checks the timing table inside the live run`);
  assert.match(JSON.parse(read("package.json")).scripts.check, / scripts\/e2e-live-timings\.test\.mjs /);
});

test("the NTS check refuses a reused backend, which keeps the NTS endpoint and key it started with", () => {
  const list = (reuse) => {
    const env = { ...process.env, E2E_REUSE: reuse };
    delete env.E2E_SERVED;
    delete env.NODE_TEST_CONTEXT;
    return spawnSync(process.execPath, ["node_modules/@playwright/test/cli.js", "test", "--list", "--config=playwright.nts.config.ts"], {
      cwd: root, encoding: "utf8", timeout: 60_000, env,
    });
  };
  const fresh = list("0");
  assert.equal(fresh.status, 0, fresh.stdout + fresh.stderr);
  const reused = list("1");
  assert.notEqual(reused.status, 0, "a reused backend bypasses the loopback fake and the test-only key");
  assert.match(reused.stdout + reused.stderr, /without E2E_REUSE=1/);
});

test("live shards reserve cleanup time and run auxiliary suites independently", () => {
  const workflow = yaml.load(read(".github/workflows/e2e-live.yml"));
  const dir = mkdtempSync(path.join(tmpdir(), "live-dispatch-"));
  const bin = path.join(dir, "bin");
  mkdirSync(bin);
  writeFileSync(path.join(bin, "npx"), '#!/bin/sh\nprintf "%s\\n" "$@" -- >> "$CALLS"\n', { mode: 0o755 });
  writeFileSync(path.join(bin, "node"), '#!/bin/sh\nprintf "%s\\n" "$@" > "$CALLS.report"\n', { mode: 0o755 });
  const discovery = workflow.jobs.build.steps.find(step => step.id === "live");
  assert.match(discovery.run, /node scripts\/e2e-live-special-inventory\.mjs \.cache\/e2e-live-plan/);
  try {
    for (const name of ["chromium", "firefox"]) {
      const job = workflow.jobs[name];
      const run = job.steps.find(step => step.run?.includes("e2e-live-report.mjs"));
      assert.ok(run["timeout-minutes"] <= 45, "test execution leaves setup and artifact headroom within the 60-minute job");
      assert.equal(job["timeout-minutes"], 60);
      assert.match(run.run, new RegExp(`planned="\\.cache/e2e-live-runtime/\\.cache/e2e-live-plan/${name}-\\$\\{SHARD\\}\\.txt"`));
      assert.ok(!run.run.includes('"$SHARD" == 1'), "auxiliary suites must not accumulate on shard 1");
      const suites = job.strategy.matrix.include.map(entry => entry.shard);
      assert.deepEqual(suites, name === "chromium"
        ? ["clock", "coldstart", "live-renew", "navigation", "focus-stress", "nts"]
        : ["coldstart", "live-renew", "navigation", "focus-stress", "nts"]);
      assert.match(run.run, /--config="\$CONFIG"/);
      assert.equal(run.env.CONFIG, "${{ matrix.config || 'playwright.config.ts' }}");
      const project = name === "chromium" ? "parallel" : "firefox";
      // A numbered shard runs its journeys first, then its performance targets alone; either part may be absent.
      const planned = { 1: ["people.spec.ts", "performance/people-directory.spec.ts", "reviews/performance-review.spec.ts"], 8: ["people.spec.ts"], 9: ["performance/home-inbox.spec.ts"] };
      const plan = path.join(dir, ".cache/e2e-live-runtime/.cache/e2e-live-plan");
      mkdirSync(plan, { recursive: true });
      for (const [shard, files] of Object.entries(planned)) writeFileSync(path.join(plan, `${name}-${shard}.txt`), `${files.join("\n")}\n`);
      // Every run gets what is left of the step's 40 minutes when it starts, and never 0 (no limit).
      const cases = [...[1, 8, 9].map(shard => ({ shard })), ...job.strategy.matrix.include].map(entry => ({ entry, elapsed: 0 }));
      cases.push({ entry: { shard: 1 }, elapsed: 1800 }, { entry: { shard: 1 }, elapsed: 2500 });
      for (const { entry, elapsed } of cases) {
        const calls = path.join(dir, "calls");
        rmSync(calls, { force: true });
        rmSync(path.join(dir, ".cache/e2e-live"), { recursive: true, force: true });
        const result = spawnSync("bash", ["-c", `SECONDS=${elapsed}\n${run.run}`], { cwd: dir, encoding: "utf8", env: { ...process.env,
          PATH: `${bin}:${process.env.PATH}`, CALLS: calls, SHARD: String(entry.shard),
          CONFIG: entry.config ?? "playwright.config.ts", PROJECT: entry.project ?? project } });
        assert.equal(result.status, 0, result.stdout + result.stderr);
        assert.deepEqual(readFileSync(`${calls}.report`, "utf8").trim().split("\n"), [
          "scripts/e2e-live-report.mjs", "--expected", `.cache/e2e-live-runtime/.cache/e2e-live-plan/${name}-${entry.shard}.json`, ".cache/e2e-live/*.json",
        ]);
        const left = Math.max(1000, (2400 - elapsed) * 1000);
        const runs = readFileSync(calls, "utf8").trim().split("\n--\n").map(call => call.replace(/\n--$/, "").split("\n").map(arg => {
          const ms = /^--global-timeout=(\d+)$/.exec(arg)?.[1];
          if (ms === undefined) return arg;
          assert.ok(Number(ms) <= left && Number(ms) >= Math.max(1000, left - 2000), `global timeout ${ms} with ${left} left`);
          return "--global-timeout";
        }));
        const tail = ["--global-timeout", "--retries=1", "--reporter=line,json"];
        if (typeof entry.shard !== "number") {
          assert.deepEqual(runs, [["playwright", "test", `--config=${entry.config}`, "--no-deps", ...(entry.project ? [`--project=${entry.project}`] : []), ...tail]]);
          continue;
        }
        const files = planned[entry.shard];
        const journeys = files.filter(file => !file.startsWith("performance/"));
        const performance = files.filter(file => file.startsWith("performance/"));
        assert.deepEqual(runs, [
          ...(journeys.length ? [["playwright", "test", `--project=${project}`, "--test-list=.cache/e2e-live/journeys.txt", ...tail]] : []),
          ...(performance.length ? [["playwright", "test", `--project=${project}`, "--test-list=.cache/e2e-live/performance.txt", "--workers=1", "--output=test-results/performance", ...tail]] : []),
        ]);
        assert.deepEqual(readFileSync(path.join(dir, ".cache/e2e-live/journeys.txt"), "utf8").split("\n").filter(Boolean), journeys);
        assert.deepEqual(readFileSync(path.join(dir, ".cache/e2e-live/performance.txt"), "utf8").split("\n").filter(Boolean), performance);
      }
    }
    const focus = read("e2e/mock/focus-stress.config.ts");
    for (const spec of ["dept-head", "route-focus-title"])
      assert.ok(focus.includes(`"mock/${spec}.spec.ts"`), `${spec} must retain focus-stress coverage`);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test("the workflow reaches every previously dormant Playwright surface", () => {
  const source = read(".github/workflows/e2e-live.yml");
  for (const file of [
    "playwright.coldstart.config.ts",
    "playwright.live-renew.config.ts",
    "playwright.navigation.config.ts",
    "e2e/mock/focus-stress.config.ts",
    "playwright.nts.config.ts",
  ]) assert.ok(source.includes(file), file);
  const { chromium } = yaml.load(source).jobs;
  const clock = chromium.strategy.matrix.include.find(entry => entry.shard === "clock");
  assert.deepEqual(clock, { shard: "clock", config: "playwright.config.ts", project: "clock" });
});

test("the service image is the repository's pinned E2E Postgres image", () => {
  const compose = yaml.load(read("deploy/dev/compose.e2e.yml"));
  const workflow = yaml.load(read(".github/workflows/e2e-live.yml"));
  for (const name of ["chromium", "firefox"])
    assert.equal(workflow.jobs[name].services.postgres.image, compose.services.postgres.image);
});

test("route load runs only nightly or manually without delaying live E2E", () => {
  const live = yaml.load(read(".github/workflows/e2e-live.yml"));
  const workflow = yaml.load(read(".github/workflows/route-load.yml"));
  assert.deepEqual(Object.keys(workflow.on).sort(), ["workflow_call", "workflow_dispatch"]);
  assert.equal(workflow.on.workflow_call, null, "the nightly production run calls it at its own commit, with no inputs");
  assert.equal(live.jobs["route-load"], undefined);
  assert.equal(workflow.concurrency.group, "route-load-${{ github.workflow == 'Nightly production candidate' && 'nightly' || github.ref }}");
  assert.notEqual(workflow.concurrency.group, live.concurrency.group);
  assert.equal(workflow.concurrency["cancel-in-progress"], false);
  const build = workflow.jobs.build;
  assert.ok(build.steps.some(step => step.run?.includes("cargo build --release --locked -p console-app --features full,e2e-test-support")));
  assert.ok(build.steps.some(step => step.run === "npm run build"));
  // One nightly run holds both suites, so their runtime artifacts need distinct names.
  assert.ok(build.steps.some(step => step.with?.name === "route-load-runtime"));
});

test("route load defaults to HTTP/2 and accepts an explicit paired run", () => {
  const workflow = yaml.load(read(".github/workflows/route-load.yml"));
  const input = workflow.on.workflow_dispatch?.inputs?.transports;
  assert.equal(input?.type, "choice");
  assert.equal(input.default, "h2");
  assert.deepEqual(input.options, ["h2", "both"]);
  assert.equal(workflow.jobs["route-load"].env.E2E_PERF_TRANSPORTS, "${{ inputs.transports || 'h2' }}");
});

test("route load publishes failed measurements against the served synthetic tenant", () => {
  const workflow = yaml.load(read(".github/workflows/route-load.yml"));
  const job = workflow.jobs["route-load"];
  assert.ok(job, "route-load needs a scheduled producer");
  assert.deepEqual(job.needs, ["build"]);
  assert.equal(job.env.E2E_SERVED, "1");
  assert.equal(job.env.E2E_PREBUILT, "1");
  assert.equal(job.env.E2E_PERF, "1");
  assert.equal(job.env.E2E_WORKERS, "1");
  const compose = yaml.load(read("deploy/dev/compose.e2e.yml"));
  assert.equal(job.services.postgres.image, compose.services.postgres.image);
  assert.ok(job.steps.some(step => step.uses?.startsWith("actions/download-artifact@") && step.with.name === "route-load-runtime"));
  const probe = job.steps.find(step => step.run?.includes("--config=playwright.perf.config.ts"));
  assert.match(probe.run, /--project=parallel/);
  assert.match(probe.run, /--retries=0/);
  assert.equal(probe.env.CONSOLE_DEV_POSTGRES_CONTAINER, "${{ job.services.postgres.id }}");
  const upload = job.steps.find(step => step.with?.name === "route-load-evidence");
  assert.equal(upload.if, "${{ always() }}");
  assert.equal(upload.with.path, "${{ runner.temp }}/route-load/route-load.json");
  assert.equal(upload.with["if-no-files-found"], "error");
  assert.equal(probe.env.PERF_EVIDENCE_DIR, "${{ runner.temp }}/route-load");
  assert.equal(job.env.PERF_EVIDENCE_DIR, undefined, "runner context is only available at step scope");
  assert.ok(!job.steps.some(step => step.run?.includes("cargo build")), "reuse the candidate binary");
});


test("Firefox mocked states run for every full suite in bounded shards without a backend", () => {
  const workflow = yaml.load(read(".github/workflows/e2e-live.yml"));
  const job = workflow.jobs["firefox-states"];
  assert.ok(job, "Firefox mocked states need a scheduled producer");
  assert.equal(job.if, undefined);
  assert.deepEqual(job.needs, ["build"]);
  assert.equal(job.strategy.matrix.shard, "${{ fromJSON(needs.build.outputs.firefox-states) }}");
  assert.equal(job.strategy["max-parallel"], 4);
  assert.equal(job.services, undefined);
  assert.equal(job.env.E2E_XBROWSER, "1");
  assert.equal(job.env.E2E_WORKERS, "2");
  assert.ok(job.steps.some(step => step.run === "npx playwright install --with-deps firefox"));
  assert.ok(job.steps.some(step => step.with?.name === "e2e-live-runtime"));
  const discovery = workflow.jobs.build.steps.find(step => step.run?.includes("firefox-states-inventory.json"));
  assert.equal(discovery.if, job.if);
  assert.match(discovery.run, /E2E_XBROWSER=1 .*npx playwright test --config=e2e\/mock\/playwright.config.ts --list --reporter=json/);
  assert.match(discovery.run, /node scripts\/e2e-live-plan.mjs .cache\/e2e-live-plan\/firefox-states-inventory.json .cache\/e2e-live-plan firefox-states/);
  const run = job.steps.find(step => step.run?.includes("e2e-live-report.mjs"));
  assert.equal(job["timeout-minutes"], 60);
  assert.equal(run["timeout-minutes"], 45);
  assert.equal(run.env.SHARD, "${{ matrix.shard }}");
  const dir = mkdtempSync(path.join(tmpdir(), "states-dispatch-"));
  const bin = path.join(dir, "bin");
  mkdirSync(bin);
  writeFileSync(path.join(bin, "npx"), '#!/bin/sh\nprintf "%s\\n" "$@" > "$CALLS"\nexit "${PW_STATUS:-0}"\n', { mode: 0o755 });
  writeFileSync(path.join(bin, "node"), '#!/bin/sh\nexit "${REPORT_STATUS:-0}"\n', { mode: 0o755 });
  try {
    for (const shard of [1, 8, 9]) {
      const calls = path.join(dir, "calls");
      for (const [pw, report] of [[0, 0], [1, 0], [0, 1]]) {
        const result = spawnSync("bash", ["-c", run.run], { cwd: dir, encoding: "utf8", env: { ...process.env,
          PATH: `${bin}:${process.env.PATH}`, CALLS: calls, SHARD: String(shard), PW_STATUS: String(pw), REPORT_STATUS: String(report) } });
        assert.equal(result.status, pw || report, result.stdout + result.stderr);
        assert.deepEqual(readFileSync(calls, "utf8").trim().split("\n"), ["playwright", "test",
          "--config=e2e/mock/playwright.config.ts", `--test-list=.cache/e2e-live-runtime/.cache/e2e-live-plan/firefox-states-${shard}.txt`,
          "--global-timeout=2400000", "--retries=1", "--reporter=line,json"]);
      }
    }
  } finally { rmSync(dir, { recursive: true, force: true }); }
  const upload = job.steps.find(step => step.with?.name === "e2e-live-firefox-states-${{ matrix.shard }}");
  assert.equal(upload.if, "${{ always() }}");
  assert.match(upload.with.path, /test-results-mock/);
  assert.equal(upload.with["if-no-files-found"], "error");
});


test("browser inventory discovery runs on both full-suite triggers outside PR checks", () => {
  const workflow = yaml.load(read(".github/workflows/e2e-live.yml"));
  const inventory = workflow.jobs.build.steps.find(step => step.env?.E2E_LIVE_INVENTORY === "1");
  assert.ok(inventory, "the scheduled workflow must run the browser inventory check");
  assert.equal(inventory.if, undefined);
  assert.match(inventory.run, /node --test .*scripts\/e2e-live-workflow.test.mjs/);
  assert.match(read("scripts/e2e-live-workflow.test.mjs"), /skip: !process.env.E2E_LIVE_INVENTORY/);
});
