// SPDX-License-Identifier: LicenseRef-Proprietary
import assert from "node:assert/strict";
import { execFile, spawnSync } from "node:child_process";
import { mkdtempSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import path from "node:path";
import test from "node:test";
import { promisify } from "node:util";
import yaml from "js-yaml";
import { dockerfileStages } from "./quality/tooling-inventory.mjs";
import { REQUIRED_SECURITY_JOBS } from "./check-workflow-hardening.mjs";
import { holdReason, nodePatch, review, stillEligible } from "../.github/dependabot-queue.mjs";

const read = (file) => readFileSync(new URL(`../${file}`, import.meta.url), "utf8");
const workflow = yaml.load(read(".github/workflows/ci.yml"));

const security = () => {
  assert.ok(workflow.jobs["supply-chain"], "CI must run the supply-chain job");
  return workflow.jobs["supply-chain"];
};

for (const workspace of ["backend", "backend/fuzz", "apps/desktop/src-tauri"]) {
  test(`${workspace} resolves only patched zip versions`, () => {
    const versions = [...read(`${workspace}/Cargo.lock`).matchAll(/^name = "zip"\nversion = "([^"]+)"/gm)];
    assert.ok(versions.length, `${workspace} must retain its ZIP dependency`);
    for (const [, version] of versions) {
      const [major, minor, patch] = version.split(".").map(Number);
      assert.ok(major > 9 || (major === 9 && (minor > 0 || patch >= 5)), `${workspace}: vulnerable zip ${version}`);
    }
  });
}

test("npm check runs the register gate and its regression tests", () => {
  const command = JSON.parse(read("package.json")).scripts.check;
  assert.match(command, /node scripts\/check-deps\.mjs\s*&&/);
  assert.match(command, /node --test[^&]*scripts\/check-deps\.test\.mjs/);
  assert.match(command, /node --test[^&]*scripts\/supply-chain\.test\.mjs/);
});

test("npm decision register stores no copies of manifest requirements or resolved lock data", () => {
  const rows = JSON.parse(read("docs/quality/dependency-register.json")).rows.filter((r) => r.kind === "npm");
  assert.ok(rows.length > 0);
  for (const row of rows) {
    for (const key of ["pins", "resolvedParents", "resolvedFootprint"]) assert.ok(!Object.hasOwn(row, key), `${row.name}: ${key}`);
    assert.ok(row.uses.every((use) => !Object.hasOwn(use, "requirement")), row.name);
    assert.ok(Object.hasOwn(row, "approval") && row.allowedLayers.length && row.license && row.reason, row.name);
  }
});

test("CI runs on pushes, pull requests and merge queue results", () => {
  for (const event of ["push", "pull_request", "merge_group"]) {
    assert.ok(Object.hasOwn(workflow.on, event), `CI must run on ${event}`);
  }
});

for (const [tool, variable] of [["cargo-deny", "CARGO_DENY_VERSION"], ["cargo-audit", "CARGO_AUDIT_VERSION"]]) {
  test(`${tool} installation uses its configured version pin`, () => {
    const install = security().steps.find((s) => s.name === "Install pinned tools on cache miss");
    assert.ok(install?.run.split("\n").some((line) => line.trim() === `cargo install ${tool} --locked --version "\${${variable}}" --root "$TOOL_ROOT"`), `${tool} must install the configured version`);
  });
}

test("Rust tools have explicit owner approval and matching generated architecture records", () => {
  const reviews = JSON.parse(read("scripts/quality/tooling-reviews.json"));
  const rows = JSON.parse(read("docs/quality/dependency-register.json")).rows;
  for (const name of ["cargo-deny", "cargo-audit"]) {
    const review = reviews[`ci-tool:${name}`];
    assert.equal(review?.class, "STANDARD");
    assert.deepEqual(review.approval, { by: "owner", on: "2026-10-27", ruling: "cargo deny and cargo audit approved." });
    const row = rows.find((r) => r.kind === "ci-tool" && r.name === name);
    assert.deepEqual(row?.approval, review.approval);
    assert.ok(read(review.architectureRecord).includes(`| \`ci-tool:${name}\` |`));
  }
});

test("pinned tools use trusted dev artifacts as a cache and never introduce a new action", () => {
  const job = security();
  assert.match(job.env.CARGO_DENY_VERSION, /^\d+\.\d+\.\d+$/);
  assert.match(job.env.CARGO_AUDIT_VERSION, /^\d+\.\d+\.\d+$/);
  assert.ok(job.steps.some((s) => s.run === "node --test scripts/supply-chain-fixtures.test.mjs"));
  const restore = job.steps.find((s) => s.uses?.startsWith("actions/download-artifact@"));
  const save = job.steps.find((s) => s.uses?.startsWith("actions/upload-artifact@"));
  assert.ok(restore?.with["run-id"]);
  assert.match(save?.if, /github\.event_name == 'merge_group'/);
  assert.match(JSON.stringify(job), /cargo-security-.*CARGO_DENY_VERSION.*CARGO_AUDIT_VERSION/);
  assert.match(JSON.stringify(job), /--locked --version/);
});

test("tool cache takes the newest artifact of a successful CI push on dev's history and nothing else", async () => {
  const step = security().steps.find((s) => s.id === "cache");
  const runs = { 1: { event: "pull_request" }, 2: { conclusion: "failure" }, 3: { head_sha: "unmerged" }, 4: {}, 5: {} };
  let listed;
  const answer = (route) => {
    if (route === "actions/artifacts?name=pinned-tools&per_page=100") return { artifacts: listed };
    if (route === "branches/dev") return { commit: { sha: "tip" } };
    if (route.startsWith("compare/")) return { status: route.startsWith("compare/unmerged...") ? "diverged" : "ahead" };
    const id = route.match(/^actions\/runs\/(\d+)$/)?.[1];
    return id && { id: Number(id), path: ".github/workflows/ci.yml", event: "push", status: "completed", conclusion: "success",
      head_branch: "dev", head_sha: `sha${id}`, repository: { id: 1 }, head_repository: { id: 1 }, ...runs[id] };
  };
  const server = createServer((request, response) => {
    const body = request.headers.authorization === "Bearer test-token" && answer(request.url.replace("/repos/example/console/", ""));
    response.writeHead(body ? 200 : 404, { "content-type": "application/json" }).end(JSON.stringify(body || {}));
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const root = mkdtempSync(path.join(tmpdir(), "tool-cache-"));
  try {
    const artifact = (id, extra = {}) => ({ id, expired: false, created_at: new Date(id * 1000).toISOString(), workflow_run: { id, head_branch: "dev" }, ...extra });
    // A lookup the API refuses builds the tools rather than failing the gate.
    for (const [artifacts, expected, token = "test-token"] of [[[], ""], [[artifact(1), artifact(2), artifact(3), artifact(4, { expired: true })], ""],
      [[artifact(1), artifact(3), artifact(4), artifact(5, { expired: true })], "run-id=4\n"], [[artifact(4)], "", "other-token"]]) {
      listed = artifacts;
      const output = path.join(root, "outputs");
      writeFileSync(output, "");
      const { stdout } = await promisify(execFile)("bash", ["-e", "-o", "pipefail", "-c", step.run], { cwd: new URL("..", import.meta.url), env: {
        ...process.env, RUNNER_TEMP: root, GITHUB_OUTPUT: output, GITHUB_ENV: path.join(root, "env"), CACHE_KEY: "pinned-tools",
        GITHUB_API_URL: `http://127.0.0.1:${server.address().port}`, GITHUB_REPOSITORY: "example/console", GITHUB_REPOSITORY_ID: "1", GH_TOKEN: token,
      } });
      assert.equal(readFileSync(output, "utf8"), `key=pinned-tools\n${expected}`);
      assert.equal(stdout.includes("::warning::"), token !== "test-token");
    }
    // Only an explicit timing lookup takes a red run's artifact; every other run check still applies.
    listed = [artifact(1), artifact(2), artifact(3)];
    const output = path.join(root, "outputs");
    writeFileSync(output, "");
    await promisify(execFile)("node", [".github/ci-proof.cjs", "--any-conclusion", "pinned-tools", "ci.yml", "push"], { cwd: new URL("..", import.meta.url), env: {
      ...process.env, GITHUB_OUTPUT: output, GITHUB_API_URL: `http://127.0.0.1:${server.address().port}`, GITHUB_REPOSITORY: "example/console", GITHUB_REPOSITORY_ID: "1", GH_TOKEN: "test-token",
    } });
    assert.equal(readFileSync(output, "utf8"), "run-id=2\n");
  } finally {
    server.close();
    rmSync(root, { recursive: true, force: true });
  }
});

test("cached Rust tools run only when they match the digests recorded at build", () => {
  const job = security();
  const install = job.steps.find((s) => s.name === "Install pinned tools on cache miss");
  const verify = job.steps.find((s) => s.name === "Verify recorded tool digests");
  assert.ok(verify && !verify.if && !verify["continue-on-error"], "every run verifies before the gates execute the tools");
  assert.ok(job.steps.indexOf(verify) < job.steps.findIndex((s) => s.run === "node --test scripts/supply-chain-fixtures.test.mjs"), "the fixture proof runs the tools too");
  for (const upload of [job, workflow.jobs["dev-artifacts"]].map((j) => j.steps.find((s) => s.uses?.startsWith("actions/upload-artifact@") && s.with.path.includes("cargo-"))))
    assert.ok(path.matchesGlob("cargo-security.sha256", path.basename(upload.with.path)), `${upload.with.path} must carry the digest record`);
  const root = mkdtempSync(path.join(tmpdir(), "tool-digests-"));
  try {
    mkdirSync(path.join(root, "fake"));
    writeFileSync(path.join(root, "fake/cargo"), '#!/bin/sh\nfor root; do :; done\nmkdir -p "$root/bin"\nprintf "%s" "$2" > "$root/bin/$2"\n', { mode: 0o755 });
    const bin = path.join(root, "tools/bin");
    const run = (step) => spawnSync("bash", ["-e", "-o", "pipefail", "-c", step.run], { encoding: "utf8", env: {
      ...process.env, PATH: `${root}/fake:${process.env.PATH}`, TOOL_ROOT: path.join(root, "tools"), CARGO_DENY_VERSION: "1", CARGO_AUDIT_VERSION: "1",
    } });
    assert.equal(run(install).status, 0);
    assert.equal(run(verify).status, 0, run(verify).stderr);
    writeFileSync(path.join(bin, "cargo-audit"), "changed");
    assert.notEqual(run(verify).status, 0);
    writeFileSync(path.join(bin, "cargo-audit"), "cargo-audit");
    assert.equal(run(verify).status, 0);
    const digests = path.join(bin, "cargo-security.sha256");
    writeFileSync(digests, readFileSync(digests, "utf8").split("\n")[0] + "\n");
    assert.notEqual(run(verify).status, 0, "a digest file must name both tools");
    rmSync(digests);
    assert.notEqual(run(verify).status, 0);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("each Rust gate propagates a tool failure", () => {
  const job = security();
  const root = mkdtempSync(path.join(tmpdir(), "supply-chain-"));
  try {
    const bin = path.join(root, "bin");
    mkdirSync(bin);
    for (const [name, tool] of [["cargo-deny", "cargo-deny"], ["Windows desktop dependency advisories", "cargo-deny"], ["cargo-audit", "cargo-audit"]]) {
      writeFileSync(path.join(bin, tool), '#!/bin/sh\nprintf "%s\\n" "$*" >> "$COMMAND_LOG"\nexit "${TOOL_EXIT:-0}"\n', { mode: 0o755 });
      const step = job.steps.find((s) => s.name === name);
      assert.ok(step, `${tool} must run without continue-on-error`);
      assert.ok(!step["continue-on-error"]);
      if (tool === "cargo-audit") assert.equal(step.if, "${{ !cancelled() }}");
      for (const status of [0, 19]) {
        const result = spawnSync("bash", ["-e", "-o", "pipefail", "-c", step.run], {
          encoding: "utf8", env: { ...process.env, RUNNER_TEMP: path.dirname(root), TOOL_ROOT: root, TOOL_EXIT: String(status), COMMAND_LOG: path.join(root, "calls") },
        });
        assert.equal(result.status, status, result.stderr);
      }
    }
    const calls = readFileSync(path.join(root, "calls"), "utf8");
    assert.match(calls, /--manifest-path backend\/Cargo.toml --locked check/);
    assert.match(calls, /--manifest-path apps\/desktop\/src-tauri\/Cargo.toml --locked check advisories/);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("npm audit gates fail on an npm failure and leave findings to the exception checker", () => {
  const job = security();
  const [production, full] = ["npm audit: production dependencies, no exceptions", "npm audit: all dependencies, development exceptions only"]
    .map((name) => job.steps.find((s) => s.name === name));
  const proof = job.steps.find((s) => s.run === "node --test scripts/check-node-audit-exceptions.test.mjs");
  for (const step of [proof, production, full]) assert.equal(step?.if, "${{ !cancelled() }}", "npm gates report independently of the Rust gates");
  // Command-line flags outrank .npmrc and npm_config_* settings that would audit offline, ask another registry or drop
  // development dependencies: each of those yields a well-formed report with no findings. No flag outranks a project
  // .npmrc that narrows the tree (workspaces, optional, omit), so every npm audit step refuses one before it runs.
  const guard = 'test ! -e .npmrc || { echo "::error::a project .npmrc can narrow npm audit"; exit 1; }\n';
  const signatures = workflow.jobs.web.steps.find((s) => s.name === "Verify npm registry signatures and provenance");
  assert.equal(signatures?.run, `${guard}npm audit signatures\n`);
  const pinned = "--offline=false --registry=https://registry.npmjs.org/ --audit-level=none --json > ";
  assert.ok(production.run.startsWith(`${guard}npm audit --package-lock-only --omit=dev ${pinned}`), production.run);
  assert.ok(full.run.startsWith(`${guard}npm audit --package-lock-only --include=dev ${pinned}`), full.run);
  const root = mkdtempSync(path.join(tmpdir(), "npm-audit-"));
  try {
    for (const dir of ["bin", "scripts", "security"]) mkdirSync(path.join(root, dir));
    writeFileSync(path.join(root, "scripts/check-node-audit-exceptions.mjs"), read("scripts/check-node-audit-exceptions.mjs"));
    writeFileSync(path.join(root, "package-lock.json"), JSON.stringify({ packages: { "node_modules/pkg": { version: "1.0.0" } } }));
    writeFileSync(path.join(root, "bin/npm"), '#!/bin/sh\nprintf "%s" "$NPM_REPORT"\nexit "$NPM_EXIT"\n', { mode: 0o755 });
    const clean = { auditReportVersion: 2, vulnerabilities: {}, metadata: { vulnerabilities: { info: 0, low: 0, moderate: 0, high: 0, critical: 0, total: 0 } } };
    const high = { ...clean, vulnerabilities: { pkg: { severity: "high", via: [{ url: "https://github.com/advisories/GHSA-aaaa-bbbb-cccc" }], nodes: ["node_modules/pkg"] } } };
    const run = (step, report, entries = [], exit = 0) => {
      writeFileSync(path.join(root, "security/node-audit-exceptions.json"), JSON.stringify({ schema_version: "node-audit-exceptions-v1", entries }));
      return spawnSync("bash", ["-e", "-o", "pipefail", "-c", step.run], { cwd: root, encoding: "utf8", env: {
        ...process.env, PATH: `${root}/bin:${process.env.PATH}`, RUNNER_TEMP: root, NPM_REPORT: JSON.stringify(report), NPM_EXIT: String(exit),
      } }).status;
    };
    for (const step of [production, full]) {
      assert.equal(run(step, clean), 0);
      assert.equal(run(step, clean, [], 1), 1, "an npm audit failure fails the step even when its output parses as clean");
      assert.equal(run(step, high), 1);
      writeFileSync(path.join(root, ".npmrc"), "workspaces=false\n");
      assert.equal(run(step, clean), 1, "a project .npmrc fails the step before npm audits a narrowed tree");
      rmSync(path.join(root, ".npmrc"));
    }
    const exception = { advisory: "GHSA-aaaa-bbbb-cccc", package: "pkg", version: "1.0.0", path: "node_modules/pkg", scope: "dev-codegen", owner: "o",
      tracking: "t", rationale: "r", trivy_statement: "s", expires_on: new Date(Date.now() + 864e5).toISOString().slice(0, 10) };
    assert.equal(run(production, high, [exception]), 1, "production admits no exception");
    assert.equal(run(full, high, [exception]), 0);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("affected paths uses full history, the event base and the checked-out merge commit", () => {
  const affected = workflow.jobs.affected;
  assert.ok(affected);
  assert.equal(affected.if, undefined);
  assert.deepEqual(affected.permissions, { contents: "read", actions: "read" });
  const checkout = affected.steps.find((s) => s.uses?.startsWith("actions/checkout@"));
  assert.deepEqual(checkout.with, { "persist-credentials": false, "fetch-depth": 0 });
  assert.ok(affected.steps.some((s) => s.run === "node --test scripts/ci-affected.test.mjs"));
  const classify = affected.steps.find((s) => s.id === "paths");
  assert.deepEqual(classify.env, {
    BASE_SHA: "${{ github.event.pull_request.base.sha || github.event.merge_group.base_sha }}",
    HEAD_SHA: "${{ github.sha }}",
  });
  assert.equal(classify.run, 'node scripts/ci-affected.mjs "$GITHUB_EVENT_NAME" "$BASE_SHA" "$HEAD_SHA"');
  assert.equal(affected.outputs.backend, "${{ steps.paths.outputs.backend || steps.import.outputs.backend }}");
  assert.equal(affected.outputs.web, "${{ steps.paths.outputs.web || steps.import.outputs.web }}");
  const existingUses = new Set(Object.entries(workflow.jobs).filter(([name]) => name !== "affected")
    .flatMap(([, job]) => (job.steps ?? []).map((s) => s.uses).filter(Boolean)));
  const admission = yaml.load(read(".github/workflows/release-admission.yml"));
  existingUses.add(admission.jobs.plan.steps.find(s => s.uses?.startsWith("actions/github-script@")).uses);
  for (const step of affected.steps) if (step.uses) assert.ok(existingUses.has(step.uses));
});

test("ci-ok requires the affected-path aggregate and its regression controls", () => {
  assert.equal(workflow.jobs["ci-ok"].if, "${{ always() }}");
  assert.deepEqual([...workflow.jobs["ci-ok"].needs].sort(), ["affected", "backend", "backend-cache", "backend-gates", "backend-release", "backend-tests", "cargo-db", "dev-artifacts", "home", "release-evidence", "states", "states-plan", "states-timings", "supply-chain", "web", "workflows"]);
  assert.ok(workflow.jobs.web.steps.some(s => s.run?.includes("node --test scripts/ci-backend.test.mjs")));
});

test("Dependabot isolates Oxlint and Node declarations and groups breaking changes only for the metrics pair", () => {
  const config = yaml.load(read(".github/dependabot.yml"));
  assert.equal(config.version, 2);
  assert.deepEqual(config.updates.map((u) => u["package-ecosystem"]).sort(), ["cargo", "github-actions", "npm"]);
  const routine = { patterns: ["*"], "update-types": ["minor", "patch"] };
  const groups = {
    "github-actions": [routine],
    npm: [{ ...routine, "exclude-patterns": ["oxlint", "@types/node"] }],
    cargo: [
      { patterns: ["metrics", "metrics-exporter-prometheus"], "update-types": ["major", "minor", "patch"] },
      routine,
    ],
  };
  for (const update of config.updates) {
    assert.equal(update.schedule.interval, "weekly");
    assert.equal(update["target-branch"], "dev");
    // Dependabot uses the first matching group, so the metrics pair must precede the wildcard.
    assert.deepEqual(Object.values(update.groups), groups[update["package-ecosystem"]]);
    if (update["package-ecosystem"] === "github-actions") assert.equal(update.ignore, undefined);
  }
  assert.deepEqual(config.updates.find((u) => u["package-ecosystem"] === "cargo").directories.sort(), ["/apps/desktop/src-tauri", "/backend", "/backend/fuzz"]);
});

test("Dependabot reviews trusted dev only and manual runs never obtain a queue token", () => {
  const config = yaml.load(read(".github/workflows/dependabot-queue.yml"));
  assert.deepEqual(Object.keys(config.on).sort(), ["schedule", "workflow_dispatch"]);
  assert.deepEqual(config.permissions, {});
  const { review, enqueue } = config.jobs;
  assert.match(review.if, /github\.ref == 'refs\/heads\/dev'/);
  assert.ok(Object.values(review.permissions).every(p => p === "read"));
  assert.equal(enqueue.needs, "review");
  assert.match(enqueue.if, /github\.event_name == 'schedule'/);
  assert.match(enqueue.if, /github\.run_attempt == '1'/);
  assert.match(enqueue.if, /vars\.DEPENDABOT_QUEUE_ENABLED == 'true'/);
  assert.match(enqueue.if, /needs\.review\.outputs\.id != ''/);
  assert.deepEqual(enqueue.permissions, { ...review.permissions, "id-token": "write" });
  const checkout = enqueue.steps.filter(step => step.uses?.startsWith("actions/checkout@"));
  assert.deepEqual(checkout.map(step => step.with), [{
    ref: "${{ github.sha }}", "persist-credentials": false, "sparse-checkout-cone-mode": false,
    "sparse-checkout": "/.github/dependabot-queue.mjs\n/.github/release-admission-policy.json\n",
  }]);
  const fresh = enqueue.steps.find(step => step.id === "fresh");
  assert.match(fresh.with.script, /return stillEligible\(github, context\.sha, process\.env\.PR_ID, process\.env\.HEAD_OID\)/);
  const app = enqueue.steps.find(step => step.id === "app");
  const submit = enqueue.steps.at(-1);
  assert.ok(enqueue.steps.indexOf(fresh) < enqueue.steps.indexOf(app));
  assert.equal(app.if, "steps.fresh.outputs.result == 'true'");
  assert.equal(submit.if, app.if);
  assert.deepEqual(fresh.env, submit.env);
  assert.equal(submit.env.HEAD_OID, "${{ needs.review.outputs.head }}");
  assert.match(submit.with.script, /enqueuePullRequest\(/);
  assert.match(submit.with.script, /expectedHeadOid: process\.env\.HEAD_OID/);
});

test("only a signed, current Dependabot head with complete green checks can enter the queue", async () => {
  const checks = ["ci-ok", "Code scanning gate"].map(name => ({
    name, conclusion: "SUCCESS", status: "COMPLETED", checkSuite: { app: { databaseId: 15368 } },
  }));
  const commit = {
    oid: "head", parents: { totalCount: 1, nodes: [{ oid: "base" }] },
    author: { user: { login: "dependabot[bot]" } }, signature: { isValid: true, wasSignedByGitHub: true },
    statusCheckRollup: { state: "SUCCESS", contexts: { totalCount: 2, nodes: checks } },
  };
  const pr = {
    id: "reviewed", author: { __typename: "Bot", login: "dependabot" }, baseRefOid: "base", headRefOid: "head",
    headRefName: "dependabot/npm_and_yarn/dev/types/node-26.6.8", headRepository: { nameWithOwner: "oyatie/console-next" },
    commits: { totalCount: 1, nodes: [{ commit }] }, mergeStateStatus: "CLEAN", isDraft: false, isInMergeQueue: false,
    files: { totalCount: 2, nodes: ["package.json", "package-lock.json"].map(path => ({ path, changeType: "MODIFIED" })) },
  };
  assert.equal(holdReason(pr, "base"), null);
  const pageInfo = { hasNextPage: true };
  const pullRequests = { pageInfo, nodes: [pr, { ...pr, id: "other", isDraft: true, headRefOid: "draft" }] };
  const requested = [];
  const github = {
    graphql: async () => ({ repository: { pullRequests } }),
    rest: { repos: { getContent: async ({ path, ref }) => {
      requested.push([path, ref]);
      return { data: { content: Buffer.from(read(path)).toString("base64") } };
    } } },
  };
  await assert.rejects(review(github, "base"), /Incomplete dev PR list/);
  pageInfo.hasNextPage = false;
  const recheck = (id = "reviewed", head = "head") => stillEligible(github, "base", id, head);
  assert.equal(await recheck(), true);
  assert.equal(await recheck("closed"), false);
  assert.equal(await recheck("reviewed", "old"), false);
  pr.baseRefOid = "new";
  assert.equal(await recheck(), false);
  pr.baseRefOid = "base";
  commit.statusCheckRollup.state = "FAILURE";
  assert.equal(await recheck(), false);
  commit.statusCheckRollup.state = "SUCCESS";
  const rows = await review(github, "base");
  assert.deepEqual(requested, [["package.json", "head"], ["package-lock.json", "head"]]);
  assert.deepEqual(rows.map(row => row.reason), ["Outside the Node declarations patch policy", "Needs review"]);
  for (const change of [
    { author: { __typename: "User", login: "dependabot" } }, { headRepository: null }, { headRefName: "feature" },
    { headRefOid: "changed" }, { baseRefOid: "new" }, { isInMergeQueue: true }, { isDraft: true },
    { mergeStateStatus: "UNSTABLE" }, { commits: { ...pr.commits, totalCount: 2 } },
    { files: { ...pr.files, totalCount: 3 } }, { reviewDecision: "CHANGES_REQUESTED" }, { reviewDecision: "REVIEW_REQUIRED" },
  ]) assert.ok(holdReason({ ...pr, ...change }, "base"), JSON.stringify(change));
  for (const mutate of [
    c => c.signature.isValid = false, c => c.author.user.login = "someone", c => c.parents.nodes[0].oid = "old",
    c => c.statusCheckRollup.state = "PENDING", c => c.statusCheckRollup.contexts.totalCount++,
    c => c.statusCheckRollup.contexts.nodes[0].checkSuite.app.databaseId = 1,
    c => c.statusCheckRollup.contexts.nodes[0].conclusion = "SKIPPED",
    c => { const rows = c.statusCheckRollup.contexts; rows.nodes.push({ name: "Database", status: "COMPLETED", conclusion: "FAILURE" }); rows.totalCount++; },
  ]) {
    const copy = structuredClone(pr);
    mutate(copy.commits.nodes[0].commit);
    assert.ok(holdReason(copy, "base"), String(mutate));
  }
});

test("the declaration patch must explain both complete npm files", () => {
  const version = "26.6.7", name = "@types/node";
  const files = (pin, checksum) => {
    const manifest = { devDependencies: { [name]: "^" + pin } };
    const lock = { packages: {
      "": structuredClone(manifest),
      ["node_modules/" + name]: { version: pin, dev: true, integrity: "sha512-" + checksum.repeat(86) + "==",
        resolved: "https://registry.npmjs.org/@types/node/-/node-" + pin + ".tgz" },
    } };
    return [manifest, lock];
  };
  const allowed = filesAfter => nodePatch(files("26.6.6", "A"), filesAfter.map(f => JSON.stringify(f, null, 2) + "\n"));
  assert.ok(allowed(files(version, "B")));
  for (const v of ["26.6.5", "26.6.6", "26.7.0", "27.0.0", "26.6.7-rc.1"]) assert.equal(allowed(files(v, "B")), false);
  for (const mutate of [
    ([pkg]) => pkg.scripts = { install: "other" },
    ([, lock]) => lock.packages["node_modules/other"] = {},
    ([, lock]) => lock.packages["node_modules/@types/node"].resolved = "https://example.org/file",
    ([, lock]) => lock.packages["node_modules/@types/node"].integrity = "invalid",
    ([, lock]) => lock.packages["node_modules/@types/node"].hasInstallScript = true,
  ]) {
    const next = files(version, "B");
    mutate(next);
    assert.equal(allowed(next), false, String(mutate));
  }
});

for (const ecosystem of ["github-actions", "npm", "cargo"]) {
  test(`Dependabot ${ecosystem} lets new releases settle before version updates`, () => {
    const config = yaml.load(read(".github/dependabot.yml"));
    const update = config.updates.find((u) => u["package-ecosystem"] === ecosystem);
    assert.deepEqual(update.cooldown, { "default-days": 7 });
  });
}

test("Dependabot cooldown day values never fall below seven days", () => {
  const config = yaml.load(read(".github/dependabot.yml"));
  for (const update of config.updates) {
    for (const [key, days] of Object.entries(update.cooldown)) {
      if (key.endsWith("-days")) assert.ok(days >= 7, `${update["package-ecosystem"]}: ${key} must be at least seven days`);
    }
  }
});

test("Dependabot defers incompatible Cargo updates, leaving desktop patches eligible", () => {
  const source = read(".github/dependabot.yml");
  const config = yaml.load(source);
  const cargo = config.updates.find((u) => u["package-ecosystem"] === "cargo");
  assert.deepEqual(cargo.ignore, [
    { "dependency-name": "chacha20poly1305", versions: [">=0.11"] },
    { "dependency-name": "windows-registry", versions: [">=0.7"] },
    ...["apalis", "apalis-postgres", "apalis-sql"].map((name) => ({ "dependency-name": name })),
    ...["webauthn-rs", "webauthn-rs-proto", "webauthn-authenticator-rs"].map((name) => ({ "dependency-name": name, versions: ["0.6.*"] })),
    { "dependency-name": "atoi_simd", versions: [">=0.18"] },
  ]);
  assert.match(source, /#.*docs\/quality\/dependencies\/dependabot-cargo-315\.md/);
  assert.match(source, /#.*vendored calamine fork/);
});

test("Dependabot keeps runtime constraints and defers incompatible npm updates", () => {
  const config = yaml.load(read(".github/dependabot.yml"));
  const npm = config.updates.find((u) => u["package-ecosystem"] === "npm");
  const nodeMajor = Number(read(".node-version").trim());
  assert.deepEqual(npm.ignore, [
    { "dependency-name": "@types/node", versions: [`>=${nodeMajor + 1}`] },
    { "dependency-name": "typescript", "update-types": ["version-update:semver-major"] },
    { "dependency-name": "stylelint", versions: ["18.x"] },
    { "dependency-name": "oxlint", versions: ["1.91.x"] },
    { "dependency-name": "@tanstack/react-query", versions: [">=5.105.2"] },
    { "dependency-name": "@playwright/test", versions: ["1.65.x"] },
  ]);
  assert.match(read(".github/dependabot.yml"), /#.*openapi-typescript.*JavaScript compiler API/);
  assert.match(read(".github/dependabot.yml"), /#.*Revisit when a release ships Firefox build 1575 or later/);
  const manifest = JSON.parse(read("package.json"));
  const runtime = manifest.engines.node.match(/^>=(\d+)$/)?.[1];
  assert.ok(runtime, "Node runtime must have a major floor");
  assert.equal(Number(runtime), nodeMajor, "engines.node must match .node-version");
  const node = JSON.parse(read("docs/quality/dependency-register.json")).rows.find((r) => r.kind === "ci-tool" && r.name === "Node.js");
  assert.equal(node.uses[0].pin, manifest.engines.node);
  const typesMajor = Number(manifest.devDependencies["@types/node"].match(/^\^(\d+)\./)?.[1]);
  assert.ok(typesMajor <= nodeMajor, "Node declarations cannot exceed the runtime floor");
});

test("every CI Node setup uses the shared major pin and the build image records its upstream", () => {
  const major = read(".node-version").trim();
  assert.equal(major, "26");
  for (const file of readdirSync(new URL("../.github/workflows/", import.meta.url)).filter((f) => /\.ya?ml$/.test(f))) {
    const config = yaml.load(read(`.github/workflows/${file}`));
    for (const [name, job] of Object.entries(config.jobs)) for (const step of job.steps ?? []) {
      if (!step.uses?.startsWith("actions/setup-node@")) continue;
      assert.equal(step.with?.["node-version-file"], ".node-version", `${file}: ${name}`);
      assert.equal(step.with["node-version"], undefined, `${file}: ${name}`);
    }
  }
  const versions = JSON.parse(read("deploy/versions.json"));
  assert.match(versions.images.node, /^docker\.io\/library\/node@sha256:[a-f0-9]{64}$/);
  assert.match(versions.upstreamImages.node, new RegExp(`^docker\\.io/library/node:${major}\\.\\d+\\.\\d+-bookworm-slim$`));
});

test("Node image digest stays paired with the reviewed upstream tag", () => {
  const versions = JSON.parse(read("deploy/versions.json"));
  // Registry index and linux/amd64 + linux/arm64 NODE_VERSION verified together.
  assert.deepEqual([versions.upstreamImages.node, versions.images.node], [
    "docker.io/library/node:26.12.1-bookworm-slim",
    "docker.io/library/node@sha256:3041f464442defe6de36c20b6904b125a6178cfa0a7fc7cc99c0bb5120586f70",
  ]);
  const rows = JSON.parse(read("docs/quality/dependency-register.json")).rows;
  const node = rows.find((r) => r.kind === "container" && r.name === "docker.io/library/node");
  assert.equal(node.uses.find((u) => u.file === "deploy/versions.json").pin, versions.images.node);
});

test("the shipped image stage builds on images.runtime, the reviewed Distroless cc-debian13 nonroot digest", () => {
  const versions = JSON.parse(read("deploy/versions.json"));
  const file = "deploy/images/console.Dockerfile";
  const runtime = dockerfileStages(read(file), file).at(-1);
  assert.equal(runtime?.image, "${RUNTIME_IMAGE}", "the shipped stage must build on images.runtime");
  assert.equal(runtime.platform, undefined, "the shipped stage must take the build's target platform");
  // Update this reviewed digest with the build pin. The merge_group image scan reports a regression early but only
  // advises; the dev-push scan, which promotion requires to be green, is what keeps it from release.
  assert.equal(versions.images.runtime, "gcr.io/distroless/cc-debian13@sha256:147226966a55b5d45e282d5c504872f2b0abcc2ef2a3a7eba44f8e175f872bdd");
});

test("platform workflow separates runtime image SBOM from workspace lockfiles across publish and merge_group scans", () => {
  const platform = yaml.load(read(".github/workflows/platform.yml"));
  const publishSteps = platform.jobs.publish.steps;
  const publishRun = publishSteps.find((s) => s.id === "image")?.run ?? "";
  assert.match(publishRun, /node deploy\/ci\/sbom\.mjs \.tmp\/sbom-amd64\.json \.tmp\/sbom-arm64\.json \.tmp\/sbom\.json/);
  assert.doesNotMatch(publishRun, /Cargo\.lock|package-lock\.json/);
  const scan = platform.jobs.scan;
  assert.ok(scan, "platform.yml must define the image vulnerability scan job");
  assert.match(scan.if, /github\.event_name == 'merge_group' && needs\.build\.result == 'success'/);
  assert.ok(scan.steps.some((s) => s.if === "github.event_name == 'merge_group'" && s.run?.includes('grype "sbom:.tmp/sbom/candidate-image.json" --only-fixed --fail-on high') && !s.run?.includes("Cargo.lock") && !s.run?.includes("package-lock.json")));
  assert.ok(!scan.steps.some((s) => s.run?.includes('grype "sbom:.tmp/sbom/source.json"')), "source lockfiles are audited by ci.yml's supply-chain job (npm audit, cargo deny and cargo audit), not by grype");
});

test("security workflow templates use the shared Node major", () => {
  const pins = Object.values(REQUIRED_SECURITY_JOBS).flatMap((job) => job.steps)
    .filter((step) => step.uses?.startsWith("actions/setup-node@"))
    .map((step) => step.with["node-version"]);
  assert.equal(pins.length, 2);
  assert.deepEqual(pins, [read(".node-version").trim(), read(".node-version").trim()]);
});

test("dependency/tool/image pin regeneration is current and refuses an unregistered image", () => {
  for (const [pins, status] of [["container:docker.io/library/node", 0], ["ci-tool:Node.js", 0], ["npm:qs", 0],
    ["npm:@axe-core/playwright", 0], ["npm:oxlint", 0], ["npm:@tanstack/react-query", 0], ["npm:lucide-react", 0],
    ["container:gcr.io/distroless/cc-debian13", 0], ["container:unregistered/image", 1]]) {
    const result = spawnSync(process.execPath, ["scripts/quality/generate-tooling-ledger.mjs", `--pins=${pins}`], { encoding: "utf8" });
    assert.equal(result.status, status, result.stdout + result.stderr);
    if (status) assert.match(result.stderr, /unregistered tool\/image: container:unregistered\/image/);
  }
});
