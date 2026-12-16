// SPDX-License-Identifier: LicenseRef-Proprietary
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { appendFileSync, existsSync, globSync, mkdirSync, readFileSync, readdirSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { stripRustCommentsAndStringLiterals } from "./check-executed-tests-cfg.mjs";

export function databaseTests(sources) {
  const database = new Set(), ordinary = new Set();
  for (const source of sources) {
    const code = stripRustCommentsAndStringLiterals(source);
    const functions = /((?:#\s*\[[^\]]*\]\s*)+)(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\s+(?:r#)?(\$?\w+)/g;
    const kind = (attributes) => /#\s*\[\s*sqlx\s*::\s*test\b/.test(attributes) ? database
      : /#\s*\[\s*(?:tokio\s*::\s*)?test\s*(?:\]|\()/.test(attributes) ? ordinary : null;
    for (const [, attributes, name] of code.matchAll(functions)) {
      if (!name.startsWith("$")) kind(attributes)?.add(name);
    }
    for (const macro of code.matchAll(/macro_rules!\s*(\w+)\s*\{/g)) {
      let end = macro.index + macro[0].length, depth = 1;
      const start = end;
      while (depth && end < code.length) {
        if (code[end] === "{") depth++;
        if (code[end++] === "}") depth--;
      }
      const body = code.slice(start, end - 1);
      for (const [, attributes, name] of body.matchAll(functions)) {
        const target = kind(attributes);
        if (!target || !name.startsWith("$")) continue;
        assert.ok(new RegExp(`^\\s*\\(\\s*\\${name}\\s*:\\s*ident\\b`).test(body), `unsupported test macro: ${macro[1]}`);
        for (const invocation of code.matchAll(new RegExp(`\\b${macro[1]}!\\s*[({]\\s*(?:r#)?(\\w+)`, "g"))) target.add(invocation[1]);
      }
    }
  }
  // Refuse name collisions rather than silently exclude an ordinary test in another module.
  for (const name of database) assert.ok(!ordinary.has(name), `ambiguous database test name: ${name}`);
  return database;
}

const matcher = (value) => `=${value.replace(/[\\),]/g, "\\$&")}`;
export function classifyTests(list, byPackage) {
  const selected = [], database = [], ignored = [], ignoredDatabase = [], excluded = [], featureGatedDatabase = [];
  const listed = new Map();
  for (const suite of Object.values(list["rust-suites"])) {
    assert.equal(suite.status, "listed", `${suite["binary-id"]}: tests were not listed`);
    const names = byPackage.get(suite["package-id"]);
    assert.ok(names, `missing source inventory for ${suite["package-id"]}`);
    const cases = Object.entries(suite.testcases), db = [];
    for (const [name, info] of cases) {
      if (!listed.has(suite["package-id"])) listed.set(suite["package-id"], new Set());
      listed.get(suite["package-id"]).add(name.split("::").at(-1));
      const id = [suite["binary-id"], name];
      const requiresDatabase = names.has(name.split("::").at(-1));
      if (requiresDatabase) db.push(name);
      if (info.ignored) {
        ignored.push(id);
        if (requiresDatabase) ignoredDatabase.push(id);
      }
      else (requiresDatabase ? database : selected).push(id);
    }
    const binary = `binary_id(${matcher(suite["binary-id"])})`;
    if (db.length) excluded.push(db.length === cases.length ? binary : `(${binary} & (${db.map((name) => `test(${matcher(name)})`).join(" | ")}))`);
  }
  // Source declarations include SQLx tests compiled out by features such as test-postgres.
  for (const [pkg, names] of byPackage) for (const name of names) {
    if (!listed.get(pkg)?.has(name)) featureGatedDatabase.push([pkg, name]);
  }
  assert.ok(selected.length, "zero non-database tests discovered");
  const filter = excluded.length ? `not (${excluded.join(" | ")})` : "all()";
  assert.ok(Buffer.byteLength(filter) < 128 * 1024, "nextest filter exceeds Linux's single-argument limit");
  return { selected, database, ignored, ignoredDatabase, featureGatedDatabase, filter };
}

const identity = (id) => JSON.stringify(id);
function exactFilter(tests) {
  assert.ok(tests.length, "zero database tests selected");
  const binaries = new Map();
  for (const [binary, name] of tests) (binaries.get(binary) ?? binaries.set(binary, []).get(binary)).push(name);
  const filter = [...binaries].map(([binary, names]) => `(binary_id(${matcher(binary)}) & (${names.map((name) => `test(${matcher(name)})`).join(" | ")}))`).join(" | ");
  assert.ok(Buffer.byteLength(filter) < 128 * 1024, "nextest filter exceeds Linux's single-argument limit");
  return filter;
}

export function planDatabaseTests(tests, timings = {}, shardCount = 4) {
  assert.ok(Number.isInteger(shardCount) && shardCount >= 1 && shardCount <= 4, "database shard count must be 1..4");
  assert.ok(tests.length >= shardCount, "every database shard must select a test");
  const keys = tests.map(identity);
  assert.equal(new Set(keys).size, keys.length, "duplicate database test identity");
  const measured = timings.tests ?? {};
  assert.ok(measured && typeof measured === "object" && !Array.isArray(measured), "invalid database timings");
  for (const seconds of Object.values(measured)) assert.ok(Number.isFinite(seconds) && seconds >= 0, "invalid database timing");
  const known = keys.flatMap((key) => Object.hasOwn(measured, key) ? [measured[key]] : []).sort((a, b) => a - b);
  const fallback = known.length ? known[known.length >> 1] : 1;
  const bins = Array.from({ length: shardCount }, (_, index) => ({ id: index + 1, tests: [], seconds: 0 }));
  const ordered = tests.map((id) => ({ id, key: identity(id), seconds: measured[identity(id)] ?? fallback }))
    .sort((a, b) => b.seconds - a.seconds || a.key.localeCompare(b.key));
  for (const entry of ordered) {
    const bin = bins.reduce((left, right) => right.seconds < left.seconds ? right : left);
    bin.tests.push(entry.id);
    bin.seconds += entry.seconds;
  }
  for (const bin of bins) bin.seconds = Math.round(bin.seconds * 1000) / 1000;
  return { version: 1, tests, shards: bins };
}

export function validateIgnoredTests(sources, today = new Date().toISOString().slice(0, 10), warn = (message) => {
  console.warn(`::warning::${message}`);
  if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, `- Warning: ${message}\n`);
}) {
  assert.match(today, /^\d{4}-\d{2}-\d{2}$/, "invalid ignore policy date");
  let count = 0;
  for (const source of sources) for (const match of source.matchAll(/^[ \t]*#\s*\[([\s\S]*?)\][ \t]*$/gm)) {
    if (!/\bignore\b/.test(match[1])) continue;
    count++;
    const name = source.slice(match.index + match[0].length).match(/(?:async\s+)?fn\s+(?:r#)?(\w+)/)?.[1] ?? "unknown test";
    const adjacent = source.slice(0, match.index).match(/\/\/\s*ignore-policy:\s*([^\n]+)\n\s*$/)?.[1];
    const policy = match[1].match(/\bignore\s*=\s*"([^"]+)"/)?.[1] ?? adjacent;
    const fields = policy?.match(/^owner=([^;]+);\s*reason=([^;]+);\s*(?:expires=(\d{4}-\d{2}-\d{2})|kind=(generator))$/);
    const expiry = fields?.[3], timestamp = Date.parse(`${expiry}T00:00:00Z`);
    assert.ok(fields?.[1].trim() && fields[2].trim() && (fields[4] === "generator" || Number.isFinite(timestamp) && new Date(timestamp).toISOString().slice(0, 10) === expiry && expiry >= today), `${name}: invalid or expired ignore policy`);
    if (expiry && timestamp - Date.parse(`${today}T00:00:00Z`) <= 7 * 24 * 60 * 60 * 1000) {
      warn(`${name}: owner=${fields[1]}; quarantine expires ${expiry}. Unignore after fixing the test, or review the reason and set a new expiry before the deadline.`);
    }
  }
  return count;
}

const attributes = (tag) => Object.fromEntries([...tag.matchAll(/([\w-]+)="([^"]*)"/g)].map(([, key, value]) => [key, value.replace(/&(amp|lt|gt|quot|apos);/g, (_, entity) => ({ amp: "&", lt: "<", gt: ">", quot: '"', apos: "'" })[entity])]));
const junitCases = (xml) => [...xml.matchAll(/<testcase\s[^>]*>/g)].map(([tag]) => {
  const values = attributes(tag);
  return { id: [values.classname, values.name], seconds: Number(values.time ?? 0) };
});
export function verifyJUnit(xml, expected) {
  const root = xml.match(/<testsuites\s[^>]*>/)?.[0];
  assert.ok(root && xml.includes("</testsuites>"), "missing or incomplete nextest JUnit report");
  const counts = attributes(root);
  assert.equal(Number(counts.tests), expected.length, "JUnit count differs from selected tests");
  assert.equal(Number(counts.failures), 0, "JUnit reports failing tests");
  assert.equal(Number(counts.errors), 0, "JUnit reports test errors");
  assert.doesNotMatch(xml, /<skipped\b/, "selected tests were skipped");
  const actual = junitCases(xml).map(({ id }) => identity(id));
  assert.deepEqual(actual.sort(), expected.map(identity).sort(), "JUnit identities differ from selected tests");
  return actual.length;
}

export function collectDatabaseResults(plan, reports) {
  assert.equal(plan.version, 1, "invalid database plan");
  assert.ok(plan.tests.length, "zero database tests planned");
  const expected = plan.shards.flatMap((shard) => shard.tests);
  assert.deepEqual(expected.map(identity).sort(), plan.tests.map(identity).sort(), "database plan identities differ");
  let tests = 0, failures = 0, errors = 0;
  const cases = [];
  for (const xml of reports) {
    const root = xml.match(/<testsuites\s[^>]*>/)?.[0];
    assert.ok(root && xml.includes("</testsuites>"), "missing or incomplete nextest JUnit report");
    const counts = attributes(root);
    tests += Number(counts.tests);
    failures += Number(counts.failures);
    errors += Number(counts.errors);
    assert.doesNotMatch(xml, /<skipped\b/, "database tests were skipped");
    cases.push(...junitCases(xml));
  }
  assert.equal(tests, cases.length, "JUnit count differs from database case records");
  assert.deepEqual(cases.map(({ id }) => identity(id)).sort(), expected.map(identity).sort(), "database JUnit identities differ from the plan");
  const measured = {};
  for (const item of cases) {
    assert.ok(Number.isFinite(item.seconds) && item.seconds >= 0, "invalid database JUnit duration");
    measured[identity(item.id)] = item.seconds;
  }
  return {
    counts: { tests, passed: tests - failures - errors, failed: failures + errors },
    timings: { version: 1, tests: Object.fromEntries(Object.entries(measured).sort(([a], [b]) => a.localeCompare(b))) },
  };
}

function sources(directory) {
  return readdirSync(directory, { withFileTypes: true }).flatMap((entry) => {
    const file = path.join(directory, entry.name);
    if (entry.isDirectory()) return ["target", "node_modules", ".git"].includes(entry.name) ? [] : sources(file);
    return entry.name.endsWith(".rs") ? [readFileSync(file, "utf8")] : [];
  });
}

// Partition build targets, not test execution: linking integration binaries dominates hosted time.
export function buildTargets(metadata, index, count) {
  if (index === undefined && count === undefined) return ["--workspace"];
  const shard = Number(index), total = Number(count);
  assert.ok(Number.isInteger(shard) && Number.isInteger(total) && shard >= 1 && shard <= total, "invalid nextest shard");
  const members = new Set(metadata.workspace_members);
  const packages = metadata.packages.filter(pkg => members.has(pkg.id));
  assert.ok(packages.every(pkg => pkg.targets.every(target => !target.test || target.kind.some(kind => ["lib", "rlib", "dylib", "cdylib", "staticlib", "proc-macro", "bin", "test"].includes(kind)))), "unsupported nextest test target");
  const features = new Map(metadata.resolve?.nodes.map(node => [node.id, new Set(node.features)]));
  const enabled = new Set(), disabled = new Set();
  for (const pkg of packages) for (const target of pkg.targets.filter(target => target.kind.includes("test") && target.test !== false)) {
    const required = target["required-features"] ?? [];
    assert.ok(!required.length || features.has(pkg.id), `missing resolved features for ${pkg.id}`);
    (required.every(feature => features.get(pkg.id).has(feature)) ? enabled : disabled).add(target.name);
  }
  for (const name of enabled) assert.ok(!disabled.has(name), `ambiguous feature-gated test target: ${name}`);
  const targets = [...enabled].sort();
  assert.ok(total <= targets.length, "nextest shard has no integration targets");
  return ["--workspace", ...(shard === 1 ? ["--lib", "--bins"] : []),
    ...targets.filter((_, i) => i % total === shard - 1).flatMap(name => ["--test", name])];
}

export function defaultDatabaseTargets(tests) {
  const targets = new Set(tests.map(([binary]) => binary.split("::")[1]));
  return [...targets].flatMap(target => {
    if (target === undefined) return ["--lib"];
    if (target.startsWith("bin/")) return ["--bin", target.slice(4)];
    return ["--test", target];
  });
}

export function pruneTargetExecutables(targetDir) {
  if (!targetDir) return 0;
  const depsDir = path.join(targetDir, "debug", "deps");
  if (!existsSync(depsDir)) return 0;
  let removed = 0;
  for (const entry of readdirSync(depsDir, { withFileTypes: true })) {
    if (entry.isFile() && !entry.name.includes(".")) {
      rmSync(path.join(depsDir, entry.name), { force: true });
      removed += 1;
    }
  }
  return removed;
}

const summary = (text, env = process.env) => {
  console.log(text);
  if (env.GITHUB_STEP_SUMMARY) appendFileSync(env.GITHUB_STEP_SUMMARY, text + "\n");
};

function cli() {
  const args = process.argv.slice(2);
  if (args[0] === "--collect") {
    assert.ok(args.length === 3, "usage: --collect <results-directory> <timings-output>");
    return { collect: args.slice(1) };
  }
  let database = false, shard = "1/1", timings, build, binaries;
  while (args.length) {
    const option = args.shift();
    if (option === "--db") database = true;
    else if (option === "--shard") shard = args.shift();
    else if (option === "--timings") timings = args.shift();
    else if (option === "--build") build = [args.shift(), args.shift()];
    else if (option === "--binaries") binaries = args.shift();
    else assert.fail(`unknown backend test option: ${option}`);
  }
  const parsed = shard?.match(/^(\d+)\/(\d+)$/);
  assert.ok(parsed, "database shard must be N/TOTAL");
  const number = Number(parsed[1]), total = Number(parsed[2]);
  assert.ok(number >= 1 && number <= total && total <= 4, "database shard must be within 1..4");
  assert.ok(database || shard === "1/1" && !timings && !build && !binaries, "database shard options require --db");
  assert.ok(!build || ["featured", "default"].includes(build[0]) && build[1] && shard === "1/1" && !timings && !binaries,
    "usage: --db --build featured|default <directory>");
  return { database, shard: number, total, timings, build: build && [build[0], path.resolve(build[1])], binaries: binaries && path.resolve(binaries) };
}

function main() {
  const started = performance.now();
  const root = path.resolve(import.meta.dirname, "..");
  const command = cli();
  if (command.collect) {
    const [directory, output] = command.collect;
    const plans = globSync("db-test-results-*/plan.json", { cwd: directory })
      .map(file => JSON.parse(readFileSync(path.join(directory, file), "utf8")));
    assert.ok(plans.length, "no database shard plan found");
    for (const plan of plans) assert.deepEqual(
      plan.tests.map(identity).sort(), plans[0].tests.map(identity).sort(), "database shard plans differ",
    );
    const reports = globSync("db-test-results-*/junit-*.xml", { cwd: directory })
      .map(file => readFileSync(path.join(directory, file), "utf8"));
    const result = collectDatabaseResults(plans[0], reports);
    mkdirSync(path.dirname(output), { recursive: true });
    writeFileSync(output, JSON.stringify(result.timings, null, 2) + "\n");
    summary(`Database JUnit verified: ${result.counts.tests} run, ${result.counts.passed} passed, ${result.counts.failed} failed; every planned shard accounted for.`);
    if (result.counts.failed !== 0) process.exitCode = 1;
    return;
  }
  const env = { ...process.env, SQLX_OFFLINE: "true" };
  if (command.database && !command.build) assert.ok(env.DATABASE_URL, "--db requires DATABASE_URL");
  else for (const key of Object.keys(env)) if (key.endsWith("DATABASE_URL") || /^PG(HOST|PORT|USER|PASSWORD|DATABASE|SERVICE)/.test(key)) delete env[key];
  const options = { cwd: path.join(root, "backend"), env, encoding: "utf8", maxBuffer: 64 * 1024 * 1024 };
  const cargoJSON = (args) => {
    const result = spawnSync("cargo", args, { ...options, stdio: ["ignore", "pipe", "inherit"] });
    assert.ifError(result.error);
    assert.equal(result.status, 0, `cargo ${args.slice(0, 2).join(" ")} failed (${result.status ?? result.signal})`);
    return JSON.parse(result.stdout);
  };
  const features = ["--features", command.database ? "test-postgres,console-app/full,console-app/e2e-test-support,console-app/dev-auth,console-docs-rest/test-seaweedfs" : "console-app/full"];
  const metadata = cargoJSON(["metadata", "--locked", ...features, "--format-version", "1"]);
  const targets = command.database ? ["--workspace"] : buildTargets(metadata, env.NEXTEST_SHARD, env.NEXTEST_SHARDS);
  const config = ["--profile", "ci", "--config-file", path.join(root, ".config/nextest.toml")];
  const buildArgs = (selectedFeatures = [], targetFilters = []) => [...targets, ...targetFilters, "--locked", ...selectedFeatures];
  const nextestArgs = (selectedFeatures, targetFilters) => [...buildArgs(selectedFeatures, targetFilters), ...config, "--ignore-default-filter"];
  const defaultArgs = nextestArgs(command.database ? [] : features), featuredArgs = nextestArgs(features);
  const listings = {};
  const listed = (variant, args) => listings[variant] = command.binaries ? JSON.parse(readFileSync(path.join(command.binaries, `${variant}.json`), "utf8"))
    : cargoJSON(["nextest", "list", ...args, "--message-format", "json"]);
  // Prebuilt binaries extract into this workspace, where compile-time paths such as CARGO_BIN_EXE_* point. Writing every
  // test binary took minutes a variant, so only the binaries this shard runs come out; the rest of the archive (metadata,
  // non-test binaries, build script output, linked libraries) always does. Nextest skips binaries the filter excludes and
  // fails on a selected one that is missing.
  const prebuilt = (variant, tests) => {
    const needed = new Set(tests.map(([binary]) => binary));
    const skipped = Object.values(listings[variant]["rust-suites"]).filter((suite) => !needed.has(suite["binary-id"]))
      .map((suite) => path.relative(metadata.workspace_root, suite["binary-path"]));
    const exclude = path.join(command.binaries, `${variant}.skipped`);
    writeFileSync(exclude, skipped.map((file) => `${file}\n`).join(""));
    const tar = spawnSync("tar", ["--zstd", "-xf", path.join(command.binaries, `${variant}.tar.zst`), "-C", metadata.workspace_root,
      "--anchored", "--no-wildcards", "-X", exclude], { stdio: "inherit" });
    assert.ifError(tar.error);
    assert.equal(tar.status, 0, `extracting the ${variant} test binaries failed (${tar.status ?? tar.signal})`);
    const store = path.join(metadata.workspace_root, "target/nextest");
    return ["--binaries-metadata", path.join(store, "binaries-metadata.json"), "--cargo-metadata", path.join(store, "cargo-metadata.json"),
      "--target-dir-remap", path.join(metadata.workspace_root, "target"), "--workspace-remap", metadata.workspace_root, ...config, "--ignore-default-filter"];
  };
  const packageSources = metadata.packages.filter(pkg => metadata.workspace_members.includes(pkg.id)).map((pkg) => [pkg, sources(path.dirname(pkg.manifest_path))]);
  validateIgnoredTests(packageSources.flatMap(([, files]) => files));
  const byPackage = new Map(packageSources.map(([pkg, files]) => [pkg.id, databaseTests(files)]));
  if (command.build) {
    // One job builds each feature variant and hands its listing and binaries to every shard, so no shard compiles.
    const [variant, directory] = command.build, selected = variant === "featured" ? features : [];
    mkdirSync(directory, { recursive: true });
    const listing = cargoJSON(["nextest", "list", ...nextestArgs(selected), "--message-format", "json"]);
    writeFileSync(path.join(directory, `${variant}.json`), JSON.stringify(listing));
    // Shards run only database tests from the default variant, so its archive carries only binaries that list one.
    // Every featured binary stays: tests that only the featured features compile are known only beside the default listing.
    const filter = variant === "default" ? ["-E", [...new Set(classifyTests(listing, byPackage).database.map(([binary]) => binary))]
      .map((binary) => `binary_id(${matcher(binary)})`).join(" | ")] : [];
    assert.ok(!filter.length || filter[1] && Buffer.byteLength(filter[1]) < 128 * 1024, "invalid default archive filter");
    const archive = path.join(directory, `${variant}.tar.zst`), archiving = performance.now();
    const result = spawnSync("cargo", ["nextest", "archive", ...buildArgs(selected), ...config, ...filter, "--archive-file", archive], { ...options, stdio: "inherit" });
    assert.ifError(result.error);
    assert.equal(result.status, 0, `cargo nextest archive failed (${result.status ?? result.signal})`);
    summary(`Database test binaries (${variant}): ${(statSync(archive).size / 2 ** 20).toFixed(0)} MiB archive written in ${((performance.now() - archiving) / 1000).toFixed(1)}s; ${((performance.now() - started) / 1000).toFixed(1)}s including the build.`, env);
    return;
  }
  let inventory, defaultInventory;
  if (command.database) {
    // List and prune default test executables before building featured targets to avoid holding two full sets on disk.
    defaultInventory = classifyTests(listed("default", defaultArgs), byPackage);
    pruneTargetExecutables(metadata.target_directory);
    inventory = classifyTests(listed("featured", featuredArgs), byPackage);
  } else {
    inventory = classifyTests(cargoJSON(["nextest", "list", ...defaultArgs, "--message-format", "json"]), byPackage);
    defaultInventory = inventory;
  }
  const report = path.join(metadata.workspace_root, "target/nextest/ci");
  mkdirSync(report, { recursive: true });
  for (const name of ["junit.xml", "junit-featured.xml", "junit-default.xml"]) rmSync(path.join(report, name), { force: true });
  let expected, runs, label, artifact = inventory;
  if (command.database) {
    const ordinaryKeys = new Set(defaultInventory.selected.map(identity));
    const featureOnly = inventory.selected.filter(id => !ordinaryKeys.has(identity(id)));
    const featured = [...inventory.database, ...featureOnly];
    const defaults = defaultInventory.database;
    const featuredKeys = new Set(featured.map(identity)), defaultKeys = new Set(defaults.map(identity));
    const missingInBoth = inventory.featureGatedDatabase.filter((id) => new Set(defaultInventory.featureGatedDatabase.map(identity)).has(identity(id)));
    assert.deepEqual(missingInBoth, [], "database declarations are absent from both feature variants");
    const enabled = inventory.database.filter((id) => !defaultKeys.has(identity(id)));
    const defaultOnly = defaults.filter((id) => !featuredKeys.has(identity(id)));
    const tests = [...featured, ...defaultOnly];
    const timings = command.timings && existsSync(command.timings) ? JSON.parse(readFileSync(command.timings, "utf8")) : {};
    const plan = planDatabaseTests(tests, timings, command.total);
    writeFileSync(path.join(report, "plan.json"), JSON.stringify(plan, null, 2) + "\n");
    const shard = plan.shards[command.shard - 1];
    expected = shard.tests;
    const selected = new Set(expected.map(identity));
    const defaultTests = defaultOnly.filter(id => selected.has(identity(id)));
    runs = [
      // A prebuilt variant extracts just before its run: both share paths such as the console-app binary.
      { name: "featured", args: !command.binaries && featuredArgs, tests: featured.filter((id) => selected.has(identity(id))) },
      { name: "default", args: !command.binaries && nextestArgs([], defaultDatabaseTargets(defaultTests)), tests: defaultTests },
    ].filter((run) => run.tests.length);
    label = "database";
    artifact = { ...inventory, databaseFeaturesEnabled: enabled, defaultOnlyDatabase: defaultOnly, featureOnlyNonDatabase: featureOnly };
    summary(`Rust database tests discovered: ${tests.length} (${featureOnly.length} feature-only non-database, ${enabled.length} enabled by database features, ${defaultOnly.length} requiring the default feature variant); shard ${command.shard}/${command.total} selected ${expected.length} by measured duration (${shard.seconds.toFixed(1)}s estimate).`, env);
    summary(`Source-ignored database quarantine: ${inventory.ignoredDatabase.length} exact owned identities; ${inventory.ignored.length - inventory.ignoredDatabase.length} other source-ignored cases carry ownership and a review date or generator kind.`, env);
  } else {
    const deferred = inventory.database.length + inventory.ignored.length + inventory.featureGatedDatabase.length;
    summary(`Rust tests discovered: ${inventory.selected.length} non-database; ${deferred} deferred (${inventory.database.length} listed database tests, ${inventory.ignored.length} explicitly ignored, ${inventory.featureGatedDatabase.length} feature-gated database source declarations, including test-postgres).`, env);
    for (const [binary, name] of inventory.ignored) summary(`- Ignored by source attribute: \`${binary} / ${name}\``, env);
    expected = inventory.selected;
    runs = [{ name: "non-database", args: defaultArgs, tests: expected, filter: inventory.filter }];
    label = "non-database";
  }
  writeFileSync(path.join(report, "inventory.json"), JSON.stringify(artifact, null, 2) + "\n");
  const results = [];
  for (const run of runs) {
    if (command.database && run.name === "default") pruneTargetExecutables(metadata.target_directory);
    rmSync(path.join(report, "junit.xml"), { force: true });
    const args = run.args || prebuilt(run.name, run.tests);
    const result = spawnSync("cargo", ["nextest", "run", ...args, "--no-fail-fast", "--retries", "0", "--run-ignored", "default", "-E", run.filter ?? exactFilter(run.tests)], { ...options, stdio: "inherit" });
    assert.ifError(result.error);
    // Extracted binaries fill the disk most just after a run; report it before pruning.
    if (command.binaries) spawnSync("df", ["-h", metadata.workspace_root], { stdio: "inherit" });
    const xml = readFileSync(path.join(report, "junit.xml"), "utf8");
    if (command.database) renameSync(path.join(report, "junit.xml"), path.join(report, `junit-${run.name}.xml`));
    const counts = attributes(xml.match(/<testsuites\s[^>]*>/)?.[0] ?? "");
    summary(`JUnit ${run.name}: ${counts.tests ?? "missing"} executed, ${counts.failures ?? "missing"} failures, ${counts.errors ?? "missing"} errors.`, env);
    results.push({ result, tests: run.tests, xml });
  }
  pruneTargetExecutables(metadata.target_directory);
  const executed = results.reduce((count, run) => count + verifyJUnit(run.xml, run.tests), 0);
  for (const { result } of results) assert.equal(result.status, 0, `cargo nextest failed (${result.status ?? result.signal})`);
  summary(`JUnit verified: ${executed}/${expected.length} ${label} tests passed in ${((performance.now() - started) / 1000).toFixed(1)}s including discovery and build; no selected tests skipped.`, env);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  try { main(); } catch (error) { console.error(error); process.exitCode = 1; }
}
