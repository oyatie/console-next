// SPDX-License-Identifier: LicenseRef-Proprietary
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync, utimesSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import test from "node:test";
import { Script } from "node:vm";
import yaml from "js-yaml";

const ci = yaml.load(readFileSync(new URL("../.github/workflows/ci.yml", import.meta.url), "utf8"));
const backendJobs = ["backend", "backend-gates", "backend-tests", "backend-release"];

test("spreadsheet paste starts its own server after browser-backed unit tests", () => {
  const steps = ci.jobs.web.steps, step = steps.find(s => s.run?.includes("grid-table-paste.spec.ts"));
  assert.ok(step && step.if === "matrix.shard == 2" && !step["continue-on-error"]);
  assert.ok(steps.indexOf(steps.find(s => s.if === step.if && s.run === "npm test")) < steps.indexOf(step));
  const port = Number(step.run.match(/CONSOLE_WEB_PORT=(\d+)/)?.[1]);
  assert.ok(Number.isInteger(port) && port > 0 && port <= 65535);
  const config = readFileSync(new URL("../apps/web/src/features/people/ui/grid-table.playwright.ts", import.meta.url), "utf8");
  const defaultPort = Number(config.match(/CONSOLE_WEB_PORT \?\? (\d+)/)?.[1]);
  assert.ok(defaultPort > 0);
  assert.notEqual(port, defaultPort);
  assert.match(config, /env: \{ CONSOLE_WEB_PORT: String\(port\) \}/);
});

for (const name of backendJobs) test(`${name} runs for affected candidates or required push evidence`, () => {
  const job = ci.jobs[name];
  assert.ok(job, name);
  assert.deepEqual(job.needs, ["affected"]);
  assert.match(job.if, /!cancelled\(\)/);
  const condition = new Function("github", "needs", "cancelled", `return ${job.if.slice(3, -2)}`);
  for (const event of ["pull_request", "merge_group", "push"]) for (const affected of ["true", "false", ""]) for (const web of ["true", "false", ""]) {
    const expected = name === "backend-gates" ? event === "push" || affected === "true"
      : event !== "push" && (affected === "true" || name === "backend-release" && web === "true");
    assert.equal(condition({ event_name: event }, { affected: { outputs: { backend: affected, web } } }, () => false), expected);
  }
  assert.ok(job.steps[0].uses.startsWith("step-security/harden-runner@"));
  assert.deepEqual(job.permissions, { contents: "read" });
  assert.ok(!job["continue-on-error"]);
  assert.ok(!job.steps.some(s => s.with?.cache === "npm"));
});

test("release policy CI evidence runs on every dev push and is required by ci-ok", t => {
  const policy = new URL("../deploy/gates.json", import.meta.url);
  if (!existsSync(policy)) return t.skip("Release policy is not present on this base");
  assert.ok(ci.on.push.branches.includes("dev"));
  const definitions = Object.values(JSON.parse(readFileSync(policy, "utf8")).checks).flat()
    .filter(definition => definition.workflow === "ci.yml");
  assert.ok(definitions.length > 0);
  for (const { job: name, step } of definitions) {
    const matches = Object.entries(ci.jobs).filter(([, job]) => job.name === name);
    assert.equal(matches.length, 1, name);
    const [id, job] = matches[0];
    assert.deepEqual(job.needs, ["affected"]);
    assert.ok(ci.jobs["ci-ok"].needs.includes(id), name);
    const condition = new Function("github", "needs", "cancelled", `return ${job.if.slice(3, -2)}`);
    for (const backend of ["true", "false", ""]) {
      assert.equal(condition({ event_name: "push" }, { affected: { outputs: { backend } } }, () => false), true, name);
    }
    if (step) assert.equal(job.steps.filter(s => s.name === step && !s.if && !s["continue-on-error"]).length, 1, step);
  }
});

test("the live retention proof runs even when its database shard is red", () => {
  const db = yaml.load(readFileSync(new URL("../.github/workflows/db-tests.yml", import.meta.url), "utf8"));
  const steps = Object.values(db.jobs).flatMap(job => job.steps ?? []).filter(s => s.name === "Verify SeaweedFS compliance retention");
  assert.equal(steps.length, 1);
  assert.equal(steps[0].if, "${{ !cancelled() && matrix.shard == 1 }}");
  assert.match(steps[0].run, /with-test-seaweedfs\.sh cargo nextest run --archive-file "\$RUNNER_TEMP\/db-test-binaries\/seaweedfs\.tar\.zst" .*binary_id\(console-platform-storage::seaweedfs_worm\).* --no-tests fail/);
  // The build job compiles the proof's binary with the feature that enables it, and nothing else, into that archive.
  const build = db.jobs["db-test-build"].steps.find(s => s.name === "Build and archive the SeaweedFS retention test");
  assert.equal(build.if, "matrix.variant == 'default'");
  assert.match(build.run, /^cargo nextest archive --locked -p console-platform-storage --features test-seaweedfs --test seaweedfs_worm --archive-file "\$RUNNER_TEMP\/db-test-binaries\/seaweedfs\.tar\.zst"$/);
  const shards = db.jobs["db-tests"].steps.find(step => step.name === "Run duration shard");
  assert.ok(!shards.if && !shards["continue-on-error"]);
  assert.match(shards.run, /with-test-seaweedfs\.sh node scripts\/backend-tests\.mjs --db/);
});

test("Home uses a release artifact on every candidate; every Rust check stays required", () => {
  assert.deepEqual(ci.jobs.home.needs, ["affected", "backend-release"]);
  assert.equal(ci.jobs["d10-probes"], undefined);
  for (const name of backendJobs) assert.ok(ci.jobs["ci-ok"].needs.includes(name), name);
  assert.ok(ci.jobs.backend.steps.some(s => s.run === "cargo fmt --check"));
  assert.ok(ci.jobs.backend.steps.some(s => s.run === "cargo clippy --workspace --all-targets --locked --features console-platform-storage/test-seaweedfs -- -D warnings"));
  assert.ok(ci.jobs["backend-gates"].steps.some(s => s.run === "cargo test --locked -p console-gate-migration-safety"));
  assert.ok(ci.jobs["backend-release"].steps.some(s => s.run === "cargo build --release --locked -p console-app --features e2e-test-support"));
});

test("every pull request lints the database test targets with the features that build them", () => {
  const script = readFileSync(new URL("./backend-tests.mjs", import.meta.url), "utf8");
  const features = script.match(/command\.database \? "([^"]+)"/)?.[1];
  assert.ok(features, "database test features not found");
  const lint = ci.jobs.backend.steps.filter(s => s.run === `cargo clippy --workspace --all-targets --locked --features ${features} -- -D warnings`);
  assert.equal(lint.length, 1);
  assert.ok(!lint[0].if && !lint[0]["continue-on-error"]);
});

test("Home requires a successful same-run backend on every event and affected-path combination", () => {
  const home = ci.jobs.home, release = ci.jobs["backend-release"];
  const condition = job => new Function("github", "needs", "cancelled", `return ${job.if.slice(3, -2)}`);
  for (const event of ["pull_request", "merge_group", "push"]) for (const backend of ["true", "false", ""]) for (const web of ["true", "false", ""]) {
    const github = { event_name: event, sha: `${event}-candidate` };
    const needs = { affected: { result: "success", outputs: { backend, web } }, "backend-release": { result: "success" } };
    const required = event !== "push" && (backend === "true" || web === "true");
    assert.equal(condition(release)(github, needs, () => false), required, `${event}/${backend}/${web}: build`);
    for (const result of ["success", "skipped", "failure", "cancelled"]) for (const cancelled of [false, true]) {
      needs["backend-release"].result = result;
      assert.equal(condition(home)(github, needs, () => cancelled), required && result === "success" && !cancelled,
        `${event}/${backend}/${web}/${result}/${cancelled}: Home`);
      needs.affected.result = "failure";
      assert.equal(condition(home)(github, needs, () => cancelled), false);
      needs.affected.result = "success";
    }
    if (required) {
      // Checkout defaults to the run SHA; download-artifact defaults to the current run.
      const checkout = release.steps.find(s => s.uses?.startsWith("actions/checkout@"));
      assert.equal(checkout.with.ref ?? github.sha, github.sha);
      const download = home.steps.find(s => s.with?.name === "d10-backend");
      assert.equal(download.with["run-id"], undefined);
      assert.equal(download.with["github-token"], undefined);
      assert.equal(download.if, undefined);
      assert.ok(!download["continue-on-error"]);
      assert.equal(download.with.path, ".cache/home-backend");
    }
  }
  const probe = home.steps.find(s => s.run?.includes("e2e/performance/home-inbox.spec.ts"));
  assert.ok(probe && !probe.if && !probe["continue-on-error"]);
  assert.equal(probe.env.CONSOLE_APP_BIN, ".cache/home-backend/console-app");
});

test("backend Dependabot Cargo PRs call the read-only database suite before merge", () => {
  const run = ci.jobs["cargo-db"];
  assert.equal(run.uses, "./.github/workflows/db-tests.yml");
  assert.deepEqual(run.permissions, { contents: "read", actions: "read" });
  assert.deepEqual(run.needs, ["affected", "backend", "backend-gates", "backend-tests"]);
  assert.equal(run.if, "needs.affected.outputs.cargo-db == 'true'");
  assert.ok(ci.jobs["ci-ok"].needs.includes("cargo-db"));
  const expression = ci.jobs.affected.outputs["cargo-db"].slice(3, -2);
  const select = new Script(expression);
  const applies = (event, login, ref, backend) => select.runInNewContext({
    github: { event_name: event, event: { pull_request: { user: { login } } }, head_ref: ref },
    steps: { paths: { outputs: { backend } } },
    startsWith: (value, prefix) => value.startsWith(prefix),
  });
  const bot = "dependabot[bot]", cargo = "dependabot/cargo/backend/dev/metrics";
  assert.equal(applies("pull_request", bot, cargo, "true"), "true");
  assert.equal(applies("pull_request", bot, cargo, "false"), "false");
  assert.equal(applies("pull_request", "other", cargo, "true"), "false");
  assert.equal(applies("pull_request", bot, "dependabot/github_actions/dev/actions", "true"), "false");
  for (const event of ["push", "merge_group"]) assert.equal(applies(event, bot, cargo, "true"), "false");
});

test("ci-ok accepts only exact event/path skips and fails closed on missing classification", () => {
  const job = ci.jobs["ci-ok"], command = job.steps[0].run;
  assert.match(command, /^node <<'JS'\n[\s\S]*\nJS\n$/);
  const gate = new Script(command.slice("node <<'JS'\n".length, -3));
  const backendJobs = ["backend", "backend-gates", "backend-tests", "backend-release"];
  for (const event of ["pull_request", "merge_group", "push"]) for (const backend of ["true", "false"]) for (const web of ["true", "false"]) {
    const push = event === "push";
    const skips = new Set(push ? ["workflows", "web", "states-plan", "states", ...backendJobs.filter(name => name !== "backend-gates"), "home", "supply-chain"] : ["dev-artifacts"]);
    skips.add("cargo-db");
    if (!push || web === "false") skips.add("states-timings");
    if (!push || backend === "false") skips.add("backend-cache");
    if (!push || backend === "false" && web === "false") skips.add("release-evidence");
    if (!push && backend === "false") backendJobs.filter(name => name !== "backend-release").forEach(name => skips.add(name));
    if (!push && backend === "false" && web === "false") skips.add("backend-release");
    if (!push && web === "false") ["web", "states-plan", "states"].forEach(name => skips.add(name));
    if (!push && backend === "false" && web === "false") skips.add("home");
    const needs = Object.fromEntries(job.needs.map(name => [name, { result: skips.has(name) ? "skipped" : "success" }]));
    needs.affected.outputs = { backend, web, "cargo-db": "false" };
    const env = () => ({ NEEDS: JSON.stringify(needs), GITHUB_EVENT_NAME: event });
    const check = () => gate.runInNewContext({ process: { env: env() }, require: module => {
      assert.equal(module, "node:fs");
      return { mkdirSync() {}, writeFileSync() {} };
    } });
    assert.doesNotThrow(check);
    if (event === "pull_request" && backend === "true" && web === "true") {
      const shell = spawnSync("bash", ["-e", "-c", command], { encoding: "utf8", env: { ...process.env, ...env() } });
      assert.equal(shell.status, 0, shell.stderr);
    }
    for (const name of job.needs) {
      const expected = needs[name].result;
      for (const status of ["failure", "cancelled", expected === "success" ? "skipped" : "success"]) {
        needs[name].result = status;
        assert.throws(check, `${event}/${backend}/${web}/${name}/${status}`);
      }
      needs[name].result = expected;
    }
    if (event === "pull_request" && backend === "true") {
      needs.affected.outputs["cargo-db"] = "true";
      for (const status of ["skipped", "cancelled", "failure"]) {
        needs["cargo-db"].result = status;
        assert.throws(check, /cargo-db/);
      }
      needs["cargo-db"].result = "success";
      assert.doesNotThrow(check);
    }
    for (const key of ["backend", "web", "cargo-db"]) {
      const original = needs.affected.outputs[key];
      delete needs.affected.outputs[key];
      assert.throws(check, /CI_CLASSIFICATION_MISSING/);
      needs.affected.outputs[key] = original;
    }
  }
});

test("parallel builds restore the unchanged trusted cache and publish dev-only deltas to one writer", () => {
  const writer = ci.jobs["backend-cache"];
  assert.ok(writer);
  assert.match(writer.if, /github.event_name == 'push'/);
  const condition = new Function("github", "needs", `return ${writer.if}`);
  for (const event of ["pull_request", "merge_group", "push"]) for (const backend of ["true", "false", ""]) {
    assert.equal(condition({ event_name: event }, { affected: { outputs: { backend } } }), event === "push" && backend === "true");
  }
  assert.deepEqual(writer.needs, ["affected"]);
  const restore = writer.steps.find(s => s.id === "rust-cache");
  assert.match(restore.with.key, /^backend-.*runner.os.*runner.arch.*backend\/rust-toolchain.toml.*backend\/Cargo.lock.*backend\/\*\*\/Cargo.toml.*github.sha/);
  for (const name of backendJobs) {
    const job = ci.jobs[name];
    assert.deepEqual(job.steps.find(s => s.id === "rust-cache"), restore);
    assert.ok(!job.steps.some(s => s.uses?.startsWith("actions/cache/save@")));
    const delta = job.steps.find(s => s.name === "Collect Rust cache changes");
    assert.equal(delta?.if, "github.event_name == 'merge_group'");
    const artifact = job.steps.find(s => s.with?.name?.startsWith("rust-cache-"));
    assert.equal(artifact?.if, "github.event_name == 'merge_group'");
    assert.equal(artifact.with["if-no-files-found"], "error");
  }
  const save = writer.steps.find(s => s.uses?.startsWith("actions/cache/save@"));
  assert.equal(save.with.path, restore.with.path);
  assert.equal(save.with.key, "${{ steps.rust-cache.outputs.cache-primary-key }}");
});

test("Rust cache maintenance is non-fatal and bounded within job budgets", () => {
  for (const name of [...backendJobs, "backend-cache"]) {
    const job = ci.jobs[name];
    const maintenance = job.steps.filter(s => s.name === "Collect Rust cache changes" ||
      s.with?.name?.startsWith("rust-cache-") || s.with?.pattern === "rust-cache-*" ||
      s.name === "Merge Rust cache changes" || s.uses?.startsWith("actions/cache/save@"));
    assert.equal(maintenance.length, name === "backend-cache" ? 3 : 2);
    for (const step of maintenance) {
      assert.equal(step["continue-on-error"], true, `${name}: cache failures must not fail tests`);
      assert.ok(Number.isInteger(step["timeout-minutes"]) && step["timeout-minutes"] > 0);
    }
    const cacheMinutes = maintenance.reduce((sum, s) => sum + s["timeout-minutes"], 0);
    assert.ok(cacheMinutes < job["timeout-minutes"], `${name}: cache must fit inside job timeout`);
    if (name === "backend-tests") {
      // A cold build takes 37 minutes and the tests 2; a cache can be evicted, so the budget holds a cold build.
      assert.ok(job["timeout-minutes"] >= 39 + cacheMinutes + 5);
    }
  }
});

for (const archives of ["none", "registry", "target"]) test(`cache merge tolerates missing archives: ${archives}`, () => {
  const merge = ci.jobs["backend-cache"].steps.find(s => s.name === "Merge Rust cache changes");
  const root = mkdtempSync(path.join(tmpdir(), "rust-cache-missing-"));
  try {
    const home = path.join(root, "home"), workspace = path.join(root, "workspace");
    mkdirSync(home); mkdirSync(workspace);
    const env = { ...process.env, HOME: home, GITHUB_WORKSPACE: workspace, RUNNER_TEMP: root };
    if (archives !== "none") {
      mkdirSync(path.join(root, "rust-cache"));
      writeFileSync(path.join(root, "entry"), "cached");
      const archive = spawnSync("tar", ["-czf", path.join(root, `rust-cache/${archives}-test.tgz`), "-C", root, "entry"], { encoding: "utf8" });
      assert.equal(archive.status, 0, archive.stderr);
    }
    const result = spawnSync("bash", ["-e", "-o", "pipefail", "-c", merge.run], { env, encoding: "utf8" });
    assert.equal(result.status, 0, result.stderr);
    if (archives !== "none") assert.equal(readFileSync(path.join(archives === "registry" ? home : workspace, "entry"), "utf8"), "cached");
  } finally { rmSync(root, { recursive: true, force: true }); }
});

for (const archive of ["registry", "target"]) test(`cache collection publishes only complete archives when ${archive} compression fails`, () => {
  const job = ci.jobs.backend;
  const root = mkdtempSync(path.join(tmpdir(), "rust-cache-interrupted-"));
  try {
    const home = path.join(root, "home"), workspace = path.join(root, "workspace"), bin = path.join(root, "bin");
    mkdirSync(home); mkdirSync(workspace); mkdirSync(bin);
    const env = { ...process.env, HOME: home, GITHUB_WORKSPACE: workspace, RUNNER_TEMP: root, GITHUB_JOB: "backend", FAIL_ARCHIVE: archive, PATH: `${bin}:${process.env.PATH}` };
    const run = command => spawnSync("bash", ["-e", "-o", "pipefail", "-c", command], { env, encoding: "utf8" });
    assert.equal(run(job.steps.find(s => s.name === "Mark restored cache").run).status, 0);
    writeFileSync(path.join(bin, "tar"), '#!/bin/bash\ncat >/dev/null\nprintf partial > "$3"\ncase "$3" in */"$FAIL_ARCHIVE"-*) exit 1 ;; esac\n', { mode: 0o755 });
    const result = run(job.steps.find(s => s.name === "Collect Rust cache changes").run);
    assert.notEqual(result.status, 0);
    const uploaded = spawnSync("bash", ["-c", 'find "$RUNNER_TEMP/rust-cache" -name "*.tgz" -print'], { env, encoding: "utf8" });
    assert.equal(uploaded.status, 0, uploaded.stderr);
    assert.equal(uploaded.stdout, archive === "registry" ? "" : `${root}/rust-cache/registry-backend-0.tgz\n`);
  } finally { rmSync(root, { recursive: true, force: true }); }
});

test("cache deltas retain new files and permissions without republishing restored files", () => {
  const job = ci.jobs["backend-release"];
  const prepare = job?.steps.find(s => s.name === "Mark restored cache");
  const collect = job?.steps.find(s => s.name === "Collect Rust cache changes");
  const merge = ci.jobs["backend-cache"]?.steps.find(s => s.name === "Merge Rust cache changes");
  assert.ok(prepare && collect && merge);
  const root = mkdtempSync(path.join(tmpdir(), "rust-cache-test-"));
  try {
    const home = path.join(root, "home"), workspace = path.join(root, "workspace");
    mkdirSync(home); mkdirSync(workspace);
    const env = { ...process.env, HOME: home, GITHUB_WORKSPACE: workspace, RUNNER_TEMP: root, GITHUB_JOB: "backend-release" };
    const run = command => {
      const result = spawnSync("bash", ["-e", "-o", "pipefail", "-c", command], { cwd: workspace, env, encoding: "utf8" });
      assert.equal(result.status, 0, result.stderr);
    };
    run(prepare.run);
    const marker = path.join(root, "rust-cache-start");
    utimesSync(marker, new Date(2000), new Date(2000));
    writeFileSync(path.join(home, ".cargo/registry/cache/new"), "registry");
    // cargo unpacks sources with the crate's own old mtimes but writes a fresh .cargo-ok marker
    const unpacked = path.join(home, ".cargo/registry/src/crate-1.0.0");
    mkdirSync(unpacked, { recursive: true });
    writeFileSync(path.join(unpacked, ".cargo-ok"), "ok");
    writeFileSync(path.join(workspace, "backend/target/new"), "executable", { mode: 0o755 });
    const old = path.join(workspace, "backend/target/old");
    writeFileSync(old, "restored"); utimesSync(old, new Date(1000), new Date(1000));
    const oldRegistry = path.join(home, ".cargo/registry/cache/old");
    writeFileSync(oldRegistry, "restored"); utimesSync(oldRegistry, new Date(1000), new Date(1000));
    run(collect.run);
    rmSync(path.join(home, ".cargo"), { recursive: true });
    rmSync(path.join(workspace, "backend/target"), { recursive: true });
    run(merge.run);
    assert.equal(readFileSync(path.join(home, ".cargo/registry/cache/new"), "utf8"), "registry");
    assert.throws(() => readFileSync(path.join(unpacked, ".cargo-ok")), /ENOENT/, "a src marker without its sources poisons the cache");
    assert.equal(readFileSync(path.join(workspace, "backend/target/new"), "utf8"), "executable");
    assert.equal(statSync(path.join(workspace, "backend/target/new")).mode & 0o777, 0o755);
    assert.throws(() => readFileSync(old), /ENOENT/);
    assert.throws(() => readFileSync(oldRegistry), /ENOENT/);
  } finally { rmSync(root, { recursive: true, force: true }); }
});

test("nextest shards compile disjoint integration targets and cover every workspace target", async () => {
  const { buildTargets } = await import("./backend-tests.mjs");
  const metadata = { workspace_members: ["a", "b"], packages: [
    { id: "a", targets: [{ name: "alpha", kind: ["test"] }, { name: "same", kind: ["test"] }, { name: "lib", kind: ["lib"] }] },
    { id: "b", targets: [{ name: "beta", kind: ["test"] }, { name: "same", kind: ["test"] }, { name: "disabled", kind: ["test"], test: false }] },
    { id: "external", targets: [{ name: "external", kind: ["test"] }] },
  ] };
  assert.deepEqual(buildTargets(metadata, 1, 2), ["--workspace", "--lib", "--bins", "--test", "alpha", "--test", "same"]);
  assert.deepEqual(buildTargets(metadata, 2, 2), ["--workspace", "--test", "beta"]);
  assert.deepEqual(buildTargets(metadata, undefined, undefined), ["--workspace"]);
  for (const args of [[0, 2], [3, 2], [1, 0], [1, undefined], [1, 4], [1.5, 2]]) assert.throws(() => buildTargets(metadata, ...args));
  const unsupported = structuredClone(metadata);
  unsupported.packages[0].targets.push({ name: "example", kind: ["example"], test: true });
  assert.throws(() => buildTargets(unsupported, 1, 2), /unsupported nextest test target/);
  const shards = ci.jobs["backend-tests"].strategy.matrix.shard;
  assert.equal(ci.jobs["backend-tests"].strategy["fail-fast"], false);
  assert.deepEqual(shards, Array.from({ length: shards.length }, (_, i) => i + 1));
  assert.ok(shards.length > 1);
  assert.equal(ci.jobs["backend-tests"].env.NEXTEST_SHARD, "${{ matrix.shard }}");
  assert.equal(ci.jobs["backend-tests"].env.NEXTEST_SHARDS, "${{ strategy.job-total }}");
});

test("shard targets respect Cargo's resolved required features", async () => {
  const { buildTargets } = await import("./backend-tests.mjs");
  const metadata = { workspace_members: ["app"], packages: [{ id: "app", targets: [
    { name: "ordinary", kind: ["test"] },
    { name: "attendance", kind: ["test"], "required-features": ["attendance"] },
    { name: "action_inbox_api", kind: ["test"], "required-features": ["full"] },
    { name: "mixed", kind: ["test"], "required-features": ["attendance", "full"] },
  ] }], resolve: { nodes: [{ id: "app", features: ["default", "mvp", "attendance"] }] } };
  assert.deepEqual(buildTargets(metadata, 1, 2), ["--workspace", "--lib", "--bins", "--test", "attendance"]);
  assert.deepEqual(buildTargets(metadata, 2, 2), ["--workspace", "--test", "ordinary"]);
  assert.throws(() => buildTargets({ ...metadata, resolve: null }, 1, 2), /missing resolved features/);
  metadata.packages.push({ id: "other", targets: [{ name: "ordinary", kind: ["test"], "required-features": ["full"] }] });
  metadata.workspace_members.push("other");
  metadata.resolve.nodes.push({ id: "other", features: [] });
  assert.throws(() => buildTargets(metadata, 1, 2), /ambiguous feature-gated test target/);
});

test("ordinary PRs including Dependabot Cargo updates stay below the runner allowance across workflows", () => {
  const shards = ci.jobs["backend-tests"].strategy.matrix.shard;
  const timings = JSON.parse(readFileSync(new URL("../e2e/mock/timings.json", import.meta.url)));
  assert.ok(shards.length <= 2);
  assert.ok(timings.budgetSeconds <= 600);
  // Long root jobs can overlap later jobs; count every dependency-independent combination.
  const peak = file => {
    const workflow = yaml.load(readFileSync(new URL(`../.github/workflows/${file}`, import.meta.url), "utf8"));
    const ancestors = name => [workflow.jobs[name].needs ?? []].flat().flatMap(n => [n, ...ancestors(n)]);
    const nodes = [];
    for (const [name, job] of Object.entries(workflow.jobs)) {
      if (file === "platform.yml" && job.if) {
        const active = new Function("github", "always", "cancelled", `return ${job.if}`);
        if (!active({ event_name: "pull_request" }, () => true, () => false)) continue;
      } else if (/^github.event_name == 'push'/.test(job.if ?? "")) continue;
      const matrix = job.strategy?.matrix;
      const width = values => typeof values === "string"
        ? new Function("github", "fromJSON", `return ${values.slice(3, -2)}`)({ event_name: "pull_request" }, JSON.parse).length : values.length;
      const count = job.uses?.startsWith("./.github/workflows/") ? peak(job.uses.split("/").at(-1))
        : name === "states" ? timings.maxShards : !matrix ? 1 : matrix.include?.length ?? Object.values(matrix).reduce((n, values) => n * width(values), 1);
      nodes.push({ name, count, ancestors: new Set(ancestors(name)) });
    }
    let widest = 0;
    for (let mask = 1; mask < 2 ** nodes.length; mask++) {
      const active = nodes.filter((_, i) => mask & (1 << i));
      if (active.every(node => active.every(other => !node.ancestors.has(other.name))))
        widest = Math.max(widest, active.reduce((sum, node) => sum + node.count, 0));
    }
    return widest;
  };
  // Count reusable workflows inside their callers, including all parallel database shards.
  const concurrent = peak("ci.yml") + peak("codeql.yml") + peak("platform.yml") + peak("api-compat.yml");
  assert.ok(concurrent <= 20, `${concurrent} concurrent PR jobs exceeds the runner allowance`);
  // PRs editing the database harness have a separate path-triggered workflow in addition to ordinary CI.
  assert.ok(peak("db-tests.yml") <= 4, "the standalone database harness must stay within its four workers");
});

test("push consumers import queue reports and caches without promoting backend binaries", () => {
  for (const name of ["states-timings", "backend-cache", "release-evidence"]) {
    const job = ci.jobs[name];
    assert.deepEqual(job.needs, ["affected"]);
    assert.match(job.if, /github.event_name == 'push'/);
    for (const download of job.steps.filter(s => s.uses?.startsWith("actions/download-artifact@"))) {
      assert.equal(download.with["run-id"], "${{ needs.affected.outputs.run-id }}");
      assert.equal(download.with["github-token"], "${{ github.token }}");
    }
  }
  const dev = ci.jobs["dev-artifacts"];
  assert.deepEqual(dev.needs, ["affected"]);
  assert.ok(!dev.steps.some(s => s.with?.name === "d10-backend"));
  assert.ok(dev.steps.some(s => s.uses?.startsWith("actions/cache/save@")));
  assert.ok(dev.steps.some(s => s.with?.name === "${{ needs.affected.outputs.tools }}"));
  assert.equal(ci.jobs.workflows.if, "github.event_name != 'push'");
  assert.equal(ci.jobs["supply-chain"].if, "github.event_name != 'push'");
  assert.ok(ci.jobs["ci-ok"].steps.some(s => s.with?.name === "ci-proof"));
  const admission = JSON.parse(readFileSync(new URL("../.github/release-admission-policy.json", import.meta.url)));
  assert.equal(admission.push_ci.workflow, "ci.yml");
});

test("web and state jobs run only for affected candidates, never dev pushes", () => {
  for (const name of ["web", "states-plan"]) {
    const job = ci.jobs[name];
    assert.deepEqual(job.needs, ["affected"]);
    const condition = new Function("github", "needs", `return ${job.if.slice(3, -2)}`);
    for (const event of ["pull_request", "merge_group", "push"]) for (const web of ["true", "false", ""]) {
      assert.equal(condition({ event_name: event }, { affected: { outputs: { web } } }), event !== "push" && web === "true");
    }
  }
});

test("push proof accepts only a successful trusted queue run with the same tree and base ancestry", async () => {
  const { source } = await import("../.github/ci-proof.cjs");
  const context = { repo: { owner: "sample", repo: "console" }, sha: "merged", payload: { before: "base", repository: { id: 42 } } };
  const good = { id: 10, path: ".github/workflows/ci.yml", event: "merge_group", status: "completed", conclusion: "success", head_branch: "gh-readonly-queue/dev/pr-1", head_sha: context.sha, repository: { id: 42 }, head_repository: { id: 42 } };
  const api = (runs, tree = "tree", ancestor = "base") => ({
    paginate: Object.assign(async () => [{ name: "cargo-security-Linux-X64-deny-1-audit-1" }], {
      iterator: async function* (route, args) {
        assert.equal(args.event, "merge_group");
        assert.equal(args.head_sha, context.sha);
        yield { data: Object.hasOwn(args, "status") ? [] : runs };
      },
    }),
    rest: { repos: {
      getCommit: async ({ ref }) => ({ data: { commit: { tree: { sha: ref === context.sha ? "tree" : tree } } } }),
      compareCommits: async () => ({ data: { merge_base_commit: { sha: ancestor } } }),
    } },
  });
  const failed = { ...good, conclusion: "failure" };
  await assert.rejects(source(api([failed]), context), /CI_PROOF_MISSING/, "a failed run cannot prove the pushed commit");
  assert.deepEqual(await source(api([failed, good]), context), { id: good.id, sha: good.head_sha, tools: "cargo-security-Linux-X64-deny-1-audit-1" });
  for (const head_sha of [context.sha, "queue"]) {
    assert.deepEqual(await source(api([{ ...good, head_sha }]), context), { id: good.id, sha: head_sha, tools: "cargo-security-Linux-X64-deny-1-audit-1" });
  }
  for (const patch of [{ event: "push" }, { status: "in_progress", conclusion: null }, { conclusion: "cancelled" }, { head_branch: "feature" }, { head_branch: "gh-readonly-queue/main/pr-1" }, { path: "other.yml" }, { repository: { id: 99 } }, { head_repository: { id: 99 } }]) {
    await assert.rejects(source(api([{ ...good, ...patch }]), context), /CI_PROOF_MISSING/);
  }
  await assert.rejects(source(api([{ ...good, head_sha: "queue" }], "wrong"), context), /CI_PROOF_MISSING/);
  await assert.rejects(source(api([good], "tree", "other-base"), context), /CI_PROOF_MISSING/);
  await assert.rejects(source(api([]), context), /CI_PROOF_MISSING/);
  const expired = api([good]);
  expired.paginate = Object.assign(async () => [{ name: "cargo-security-old", expired: true }], { iterator: expired.paginate.iterator });
  await assert.rejects(source(expired, context), /CI_PROOF_TOOLS/);
});

test("dev artifacts come only from this repository's dev runs of the named workflow on dev's history, successful unless measurements are asked for", async () => {
  const { trustedArtifacts } = await import("../.github/ci-proof.cjs");
  const good = { path: ".github/workflows/ci.yml", event: "push", status: "completed", conclusion: "success", head_branch: "dev", repository: { id: 42 }, head_repository: { id: 42 } };
  const runs = { 1: { event: "pull_request" }, 2: { conclusion: "failure" }, 3: { status: "in_progress" }, 4: { path: ".github/workflows/other.yml" },
    5: { repository: { id: 7 } }, 6: { head_repository: { id: 7 } }, 7: { head_sha: "unmerged" }, 8: { event: "schedule" },
    9: { event: "merge_group", head_branch: "gh-readonly-queue/dev/pr-1" }, 10: {}, 11: {} };
  const api = async route => {
    if (route === "branches/dev") return { commit: { sha: "tip" } };
    const compared = route.match(/^compare\/(\w+)\.\.\.tip$/)?.[1];
    if (compared) return { status: { unmerged: "diverged", sha11: "identical" }[compared] ?? "ahead" };
    const id = route.match(/^actions\/runs\/(\d+)$/)[1];
    return { ...good, id: Number(id), head_sha: `sha${id}`, ...runs[id] };
  };
  const artifact = (id, extra = {}) => ({ id, expired: false, created_at: new Date(id * 1000).toISOString(), workflow_run: { id, head_branch: "dev" }, ...extra });
  const listed = [...Object.keys(runs).map(id => artifact(Number(id))), artifact(12, { expired: true }),
    artifact(13, { workflow_run: { id: 13, head_branch: "feature" } })];
  const found = async (workflow, events, options) => {
    const ids = [];
    for await (const { id } of trustedArtifacts(listed, api, 42, workflow, events, options)) ids.push(id);
    return ids;
  };
  assert.deepEqual(await found("ci.yml", ["push"]), [11, 10]);
  assert.deepEqual(await found("ci.yml", ["push"], { anyConclusion: true }), [11, 10, 2]);
  assert.deepEqual(await found("ci.yml", ["push", "schedule"]), [11, 10, 8]);
  assert.deepEqual(await found("db-tests.yml", ["push", "schedule"]), []);
});


test("duplicate browser, compiler and workflow checks retain a merge-gating copy", () => {
  const read = file => readFileSync(new URL(`../${file}`, import.meta.url), "utf8");
  const live = yaml.load(read(".github/workflows/e2e-live.yml"));
  const inventory = live.jobs.build.steps.find(s => s.name === "Refuse an empty live suite").run;
  for (const name of ["chromium", "firefox"]) {
    const excluded = name === "chromium" ? "first-run-solo|authz/write-refusals|error-beacon" : "first-run-solo";
    const command = inventory.split("\n").find(line => line.includes(`${name}-inventory.json`));
    assert.ok(command.includes(`--grep-invert='${excluded}'`));
    assert.match(command, /--list/);
    assert.ok(!live.jobs[name].strategy.matrix.include.some(entry => entry.shard === "grid"));
  }
  const probes = ci.jobs.home.steps.find(s => s.run?.includes("authz/write-refusals.spec.ts"));
  assert.equal(probes.if, "github.event_name == 'merge_group'");
  assert.ok(ci.jobs.home.steps.some(s => s.run?.includes("e2e/error-beacon.spec.ts")));
  assert.ok(ci.jobs["ci-ok"].needs.includes("home"));
  const pkg = JSON.parse(read("package.json"));
  assert.doesNotMatch(pkg.scripts.check, /npm run typecheck/);
  assert.match(pkg.scripts.build, /^tsc /);
  assert.match(pkg.scripts.check, /npm run build/);
  const lint = yaml.load(read(".github/workflows/workflows-check.yml"));
  assert.deepEqual(Object.keys(lint.on), ["workflow_call"]);
  assert.equal(ci.jobs.workflows.uses, "./.github/workflows/workflows-check.yml");
  assert.ok(ci.jobs["ci-ok"].needs.includes("workflows"));
  assert.equal(lint.on.push, undefined);
  const platform = yaml.load(read(".github/workflows/platform.yml"));
  for (const job of Object.values(platform.jobs)) for (const step of job.steps ?? [])
    assert.doesNotMatch(step.run ?? "", /(?:^|[;&|])\s*(?:npx\s+)?actionlint(?:\s|$)/m);
});

test("imported classifications refuse a mismatched commit or missing affected output", () => {
  const step = ci.jobs.affected.steps.find(s => s.id === "import");
  const dir = mkdtempSync(path.join(tmpdir(), "ci-proof-import-"));
  try {
    mkdirSync(path.join(dir, ".cache/proof"), { recursive: true });
    const proof = { commit: "queue", jobs: { affected: { outputs: { backend: "false", web: "true" } } } };
    const run = () => {
      writeFileSync(path.join(dir, ".cache/proof/ci.json"), JSON.stringify(proof));
      return spawnSync("bash", ["-e", "-c", step.run], { cwd: dir, encoding: "utf8", env: {
        ...process.env, PROVEN_SHA: "queue", GITHUB_OUTPUT: path.join(dir, "output"),
      } });
    };
    assert.equal(run().status, 0);
    proof.commit = "other";
    assert.match(run().stderr, /CI_PROOF_COMMIT/);
    proof.commit = "queue";
    delete proof.jobs.affected.outputs.web;
    assert.match(run().stderr, /CI_PROOF_CLASSIFICATION/);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});


test("push proof tolerates run-completion lag and refuses persistent absence or API errors", async () => {
  const script = ci.jobs.affected.steps.find(s => s.id === "proof").with.script;
  const run = (source) => new (Object.getPrototypeOf(async function() {}).constructor)("require", "github", "context", "setTimeout", script)(
    () => ({ source }), {}, {}, resolve => resolve());
  let attempts = 0;
  assert.equal(await run(async () => {
    if (++attempts === 1) throw new Error("CI_PROOF_MISSING");
    return 12;
  }), 12);
  assert.equal(attempts, 2);
  attempts = 0;
  await assert.rejects(run(async () => { attempts++; throw new Error("CI_PROOF_MISSING"); }), /CI_PROOF_MISSING/);
  assert.equal(attempts, 6);
  attempts = 0;
  await assert.rejects(run(async () => { attempts++; throw new Error("HTTP 403"); }), /HTTP 403/);
  assert.equal(attempts, 1);
});


test("a stacked web-only queue entry builds its own backend after an earlier backend entry", async t => {
  const { classifyPaths } = await import("./ci-affected.mjs");
  const root = mkdtempSync(path.join(tmpdir(), "stacked-queue-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const env = { ...process.env, GIT_CONFIG_NOSYSTEM: "1", GIT_CONFIG_GLOBAL: "/dev/null",
    GIT_AUTHOR_NAME: "Jason Lee", GIT_AUTHOR_EMAIL: "56489493+jason931225@users.noreply.github.com",
    GIT_COMMITTER_NAME: "Jason Lee", GIT_COMMITTER_EMAIL: "56489493+jason931225@users.noreply.github.com" };
  const git = (...args) => execFileSync("git", args, { cwd: root, env, encoding: "utf8" }).trim();
  const commit = (file, value) => {
    mkdirSync(path.dirname(path.join(root, file)), { recursive: true });
    writeFileSync(path.join(root, file), value);
    git("add", file);
    git("commit", "-qm", "test: stacked queue fixture");
    return git("rev-parse", "HEAD");
  };
  git("init", "-q", "--initial-branch=dev");
  const lastGreen = commit("backend/app.rs", "old backend");
  const devTip = commit("backend/app.rs", "current backend");
  const firstEntry = commit("backend/app.rs", "queued backend");
  const stacked = commit("apps/web/page.tsx", "queued web");
  const outputs = classifyPaths(git("diff", "--name-only", firstEntry, stacked).split("\n"));
  assert.deepEqual(outputs, { backend: false, web: true });
  for (const sha of [devTip, firstEntry, stacked]) assert.notEqual(sha, lastGreen);
  const release = ci.jobs["backend-release"];
  const github = { event_name: "merge_group", sha: stacked };
  const needs = { affected: { outputs: Object.fromEntries(Object.entries(outputs).map(([k, v]) => [k, String(v)])) } };
  const runs = new Function("github", "needs", "cancelled", `return ${release.if.slice(3, -2)}`);
  assert.equal(runs(github, needs, () => false), true, "web-only stacked entry needs a fresh binary");
  const checkout = release.steps.find(s => s.uses?.startsWith("actions/checkout@"));
  assert.equal(checkout.with.ref ?? github.sha, stacked);
  const download = ci.jobs.home.steps.find(s => s.with?.name === "d10-backend");
  assert.equal(download.with["run-id"], undefined, "Home consumes the stacked entry's build");
});

test("queue producers cover every push consumer and every job gates ci-ok", () => {
  assert.deepEqual([...ci.jobs["ci-ok"].needs].sort(), Object.keys(ci.jobs).filter(n => n !== "ci-ok").sort());
  const evaluate = (condition, event, outputs, job = "") => {
    if (!condition) return true;
    const expression = condition.replace(/^\$\{\{\s*|\s*\}\}$/g, "");
    const needs = { affected: { result: "success", outputs }, "backend-release": { result: event !== "push" && (outputs.backend === "true" || outputs.web === "true") ? "success" : "skipped" }, "states-plan": { result: "success" } };
    // The web shard that exports the browser cache is the one a producer must be.
    return !!new Function("github", "needs", "matrix", "cancelled", "always", "success", `return ${expression}`)(
      { event_name: event, ref: "refs/heads/dev", job }, needs, { shard: 1 }, () => false, () => true, () => true);
  };
  const active = (job, event, outputs) => {
    const definition = ci.jobs[job];
    if (!evaluate(definition.if, event, outputs, job)) return false;
    // Jobs without a status predicate inherit skipped dependencies, including the states matrix.
    return !!definition.if || [definition.needs ?? []].flat().every(dependency => active(dependency, event, outputs));
  };
  const artifact = (value, job) => value.replace(/\$\{\{.*?\}\}/g, expression => {
    if (expression.includes("tools") || expression.includes("cache.outputs.key")) return "cargo-security-test";
    if (expression.includes("github.job")) return job;
    return "1";
  });
  const uploads = Object.entries(ci.jobs).flatMap(([job, definition]) => (definition.steps ?? [])
    .filter(s => s.uses?.startsWith("actions/upload-artifact@"))
    .map(step => ({ job, definition, step, name: artifact(step.with.name, job) })));
  const consumers = Object.entries(ci.jobs).flatMap(([job, definition]) => (definition.steps ?? [])
    .filter(s => s.uses?.startsWith("actions/download-artifact@") &&
      (s.with["run-id"]?.includes("needs.affected.outputs.run-id") || s.with.name === "ci-proof"))
    .map(step => ({ job, definition, step })));
  assert.ok(consumers.length > 10);
  for (const backend of ["true", "false"]) for (const web of ["true", "false"]) {
    const outputs = { backend, web };
    for (const { job, step } of consumers) {
      if (!active(job, "push", outputs) || !evaluate(step.if, "push", outputs)) continue;
      const pattern = artifact(step.with.name ?? step.with.pattern, job);
      const matches = uploads.filter(upload => pattern.endsWith("*") ? upload.name.startsWith(pattern.slice(0, -1)) : upload.name === pattern);
      const producers = matches.filter(upload => !["dev-artifacts", "states-timings", "release-evidence"].includes(upload.job));
      assert.ok(producers.length, `${job}/${pattern}: no queue producer`);
      for (const upload of producers) {
        assert.ok(active(upload.job, "merge_group", outputs) &&
          evaluate(upload.step.if, "merge_group", outputs, upload.job), `${job}/${upload.job}/${pattern}/${backend}/${web}`);
        if (pattern === "playwright-cache") {
          const exporter = upload.definition.steps.find(s => s.name === "Export browser cache for dev");
          assert.ok(exporter && evaluate(exporter.if, "merge_group", outputs), "browser archive exists before upload");
        }
      }
    }
  }
});

test("backend artifacts have one same-run producer and no staleness or promotion machinery", () => {
  assert.equal(existsSync(new URL("./ci-home-backend.mjs", import.meta.url)), false);
  const workflow = readFileSync(new URL("../.github/workflows/ci.yml", import.meta.url), "utf8");
  assert.doesNotMatch(workflow, /ci-home-backend|rebuild-backend|Find latest successful trusted dev backend/);
  const uses = Object.entries(ci.jobs).flatMap(([job, definition]) => (definition.steps ?? [])
    .filter(step => step.with?.name === "d10-backend").map(step => ({ job, step })));
  assert.deepEqual(uses.map(({ job }) => job).sort(), ["backend-release", "backend-release", "home"]);
  // The action gives up on the first request the network loses, so the finished build is offered once more, and only then.
  const [first, second, ...more] = uses.filter(({ job }) => job === "backend-release").map(({ step }) => step);
  assert.deepEqual(more, []);
  assert.ok(first.uses.startsWith("actions/upload-artifact@"));
  assert.equal(first.if, undefined);
  assert.equal(first["continue-on-error"], true);
  assert.equal(first.with.path, "backend/target/release/console-app");
  assert.equal(first.with["if-no-files-found"], "error");
  assert.equal(second.uses, first.uses);
  assert.equal(second.if, `\${{ steps.${first.id}.outcome == 'failure' }}`);
  assert.equal(second["continue-on-error"], undefined, "a second failure stops the job");
  assert.deepEqual(second.with, { ...first.with, overwrite: true });
  const steps = ci.jobs["backend-release"].steps;
  const [wait, next] = steps.slice(steps.indexOf(first) + 1);
  assert.deepEqual([wait.if, wait.run, next], [second.if, "sleep 30", second]);
});

test("a design-system PR runs the repository text gates and passes ci-ok with every backend job skipped", () => {
  const outputs = { backend: "false", web: "true", docs: "only", "cargo-db": "false" };
  const github = { event_name: "pull_request" };
  const needs = { affected: { result: "success", outputs } };
  const active = (expression, matrix = { shard: 1 }) => new Function("github", "needs", "matrix", "cancelled", `return ${expression.replace(/^\$\{\{\s*|\s*\}\}$/g, "")}`)(github, needs, matrix, () => false);
  assert.equal(ci.jobs.affected.outputs.docs, "${{ steps.paths.outputs.docs }}");
  for (const name of backendJobs) {
    assert.equal(active(ci.jobs[name].if), false, name);
    needs[name] = { result: "skipped" };
  }
  assert.equal(active(ci.jobs.home.if), false);
  const textGate = ci.jobs.web.steps.find(step => step.run?.includes("console-gate-vendor-lockin"));
  assert.equal(textGate["working-directory"], "backend");
  assert.match(textGate.run, /cargo run --locked -p console-gate-vendor-lockin/);
  assert.match(textGate.run, /cargo run --locked -p console-gate-layer-boundary/);
  assert.ok(!textGate["continue-on-error"]);
  const aggregate = ci.jobs["ci-ok"];
  for (const name of aggregate.needs) {
    needs[name] ??= { result: ["home", "states-timings", "backend-cache", "dev-artifacts", "release-evidence", "cargo-db"].includes(name) ? "skipped" : "success" };
  }
  const run = () => spawnSync("bash", ["-e", "-c", aggregate.steps[0].run], {
    encoding: "utf8", env: { ...process.env, GITHUB_EVENT_NAME: github.event_name, NEEDS: JSON.stringify(needs) },
  });
  assert.equal(run().status, 0);
  needs.web.result = "failure";
  assert.notEqual(run().status, 0);
  for (const value of ["only", "mixed", "none"]) {
    outputs.docs = value;
    assert.equal(active(textGate.if), value !== "none");
    assert.equal(active(textGate.if, { shard: 2 }), false);
    assert.equal(active(ci.jobs["backend-release"].if), value !== "only");
  }
  outputs.docs = "only";
  outputs.backend = "true";
  assert.equal(active(textGate.if), false);
  assert.equal(active(ci.jobs["backend-release"].if), true);
  outputs.backend = "false";
  github.event_name = "merge_group";
  assert.equal(active(ci.jobs["backend-release"].if), true);
});

test("backend unit test shards omit DWARF debug info to match database test profiles", () => {
  const env = ci.jobs["backend-tests"].env;
  assert.equal(env.CARGO_PROFILE_DEV_DEBUG, "0");
  assert.equal(env.CARGO_PROFILE_TEST_DEBUG, "0");
});
