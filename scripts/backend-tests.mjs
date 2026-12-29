// SPDX-License-Identifier: LicenseRef-Proprietary
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { appendFileSync, existsSync, globSync, mkdirSync, readFileSync, readdirSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { hasItsLimit } from "./backend-measurements.mjs";
import { stripRustCommentsAndStringLiterals } from "./check-executed-tests-cfg.mjs";
import { fillTemplate, roleChanges, serverRoles, useEmptyTemplate } from "./test-database-template.mjs";

const DATABASE_TEST = /#\s*\[\s*sqlx\s*::\s*test\b/;
// Without a migrator (`migrations = false`, or no argument) the test expects a database with nothing in it.
export const EMPTY_DATABASE_TEST = /#\s*\[\s*sqlx\s*::\s*test\b(?![^\]]*\bmigrat(?:or|ions)\s*=\s*(?!false\b)\S)/;
export function databaseTests(sources, wanted = DATABASE_TEST) {
  const database = new Set(), ordinary = new Set();
  for (const source of sources) {
    const code = stripRustCommentsAndStringLiterals(source);
    const functions = /((?:#\s*\[[^\]]*\]\s*)+)(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\s+(?:r#)?(\$?\w+)/g;
    const kind = (attributes) => wanted.test(attributes) ? database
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

// A test of the default variant alone stands under the lack of a feature, so only binaries with such a source are packed.
export const databaseTestsWithoutFeature = (sources) => databaseTests(sources.filter((source) => /\bnot\s*\(\s*(?:feature|any|all)\b/.test(source)));

const matcher = (value) => `=${value.replace(/[\\),]/g, "\\$&")}`;
export function classifyTests(list, byPackage, emptyByPackage = byPackage) {
  const selected = [], database = [], migratedDatabase = [], ignored = [], ignoredDatabase = [], excluded = [], featureGatedDatabase = [];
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
      else {
        (requiresDatabase ? database : selected).push(id);
        if (requiresDatabase && !emptyByPackage.get(suite["package-id"]).has(name.split("::").at(-1))) migratedDatabase.push(id);
      }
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
  return { selected, database, migratedDatabase, ignored, ignoredDatabase, featureGatedDatabase, filter };
}

const identity = (id) => JSON.stringify(id);
/** One filter for each binary, because Linux limits a single argument to 128 KiB. */
export function exactFilters(tests) {
  assert.ok(tests.length, "zero database tests selected");
  const binaries = new Map();
  for (const [binary, name] of tests) (binaries.get(binary) ?? binaries.set(binary, []).get(binary)).push(name);
  return [...binaries].map(([binary, names]) => `(binary_id(${matcher(binary)}) & (${names.map((name) => `test(${matcher(name)})`).join(" | ")}))`);
}

/** nextest runs the tests that any of these filters names. */
export const filterArguments = (filters) => filters.flatMap((filter) => {
  assert.ok(Buffer.byteLength(filter) < 128 * 1024, "nextest filter exceeds Linux's single-argument limit");
  return ["-E", filter];
});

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

// Each build knows just its own listing. Group whole binaries so no shard downloads
// another shard's tests. Only the combined listings determine which cases must run.
export function archiveGroups(inventory, variant, timings, count) {
  // The few tests of the default variant alone all run on the first shard.
  if (variant === "default") return Array.from({ length: count }, (_, index) => index ? [] : [...new Set(inventory.database.map(([binary]) => binary))]);
  const seconds = new Map();
  const measured = timings.tests ?? {};
  for (const id of [...inventory.database, ...inventory.selected]) {
    // Untimed ordinary tests usually also exist in default and will not run here.
    const weight = measured[identity(id)] ?? 0;
    assert.ok(Number.isFinite(weight) && weight >= 0, "invalid database timing");
    seconds.set(id[0], (seconds.get(id[0]) ?? 0) + weight);
  }
  for (const id of inventory.database) {
    if (!Object.hasOwn(measured, identity(id))) seconds.set(id[0], seconds.get(id[0]) + 1);
  }
  const binaries = [...seconds.keys()].map(binary => [binary, "*"]);
  const weights = Object.fromEntries(binaries.map(id => [identity(id), seconds.get(id[0]) || 0.001]));
  return planDatabaseTests(binaries, {tests: weights}, count).shards.map(bin => bin.tests.map(([binary]) => binary));
}

export function archivePlan(inventory, packed, featured, defaultOnly, timings, count) {
  const plan = planDatabaseTests([...featured, ...defaultOnly], timings, count);
  const owners = (listing, variant) => new Map(archiveGroups(listing, variant, timings, count)
    .flatMap((group, index) => group.map(binary => [binary, index])));
  const primary = owners(inventory, "featured"), fallback = owners(packed, "default");
  const defaults = new Set(defaultOnly.map(identity));
  const shards = plan.shards.map(({id}) => ({id, tests: [], seconds: 0}));
  for (const test of plan.tests) {
    const key = identity(test);
    const shard = shards[(defaults.has(key) ? fallback : primary).get(test[0])];
    assert.ok(shard, `${test.join(" ")} is in no packed test binary: a test of the default variant alone belongs in the file that names its not(feature …)`);
    shard.tests.push(test);
    shard.seconds += timings.tests?.[key] ?? 1;
  }
  assert.ok(shards.every(shard => shard.tests.length), "empty archive shard");
  return {...plan, shards};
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
    const fields = policy?.match(/^owner=([^;]+);\s*reason=([^;]+);\s*(?:expires=(\d{4}-\d{2}-\d{2})|kind=(generator|measurement))$/);
    const expiry = fields?.[3], timestamp = Date.parse(`${expiry}T00:00:00Z`);
    assert.ok(fields?.[1].trim() && fields[2].trim() && (fields[4] === "generator" || fields[4] === "measurement" && hasItsLimit(source, name) || Number.isFinite(timestamp) && new Date(timestamp).toISOString().slice(0, 10) === expiry && expiry >= today), `${name}: invalid or expired ignore policy`);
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

/**
 * Whether every test of an integration target needs a database, read from its file and its modules. Anything this cannot
 * follow or name counts as an ordinary test: a target too many is only linked in vain, one too few would lose a test.
 */
export function databaseOnly(file, read = (path) => existsSync(path) ? readFileSync(path, "utf8") : undefined) {
  let database = false;
  const visit = (file, children) => {
    const source = read(file);
    if (source === undefined) return false;
    const code = stripRustCommentsAndStringLiterals(source);
    if (/\binclude!/.test(code)) return false;
    database ||= DATABASE_TEST.test(code);
    if ([...code.matchAll(/#\s*!?\s*\[[^\]]*\]/g)].some(([attribute]) => /test/i.test(attribute) && !DATABASE_TEST.test(attribute))) return false;
    const paths = new Map([...source.matchAll(/#\s*\[\s*path\s*=\s*"([^"]+)"\s*\]\s*(?:#\s*\[[^\]]*\]\s*)*(?:pub(?:\([^)]*\))?\s+)?mod\s+(?:r#)?(\w+)\s*;/g)].map(([, to, name]) => [name, to]));
    // A path under a condition, in a raw string or given twice is not in that list.
    if ([...code.matchAll(/#\s*\[[^\]]*\bpath\s*=/g)].length !== paths.size) return false;
    const directory = path.dirname(file);
    return [...code.matchAll(/\bmod\s+(?:r#)?(\w+)\s*;/g)].every(([, name]) => {
      if (paths.has(name)) { const to = path.join(directory, paths.get(name)); return visit(to, path.dirname(to)); }
      const own = path.join(children, `${name}.rs`), nested = path.join(children, name);
      return read(own) === undefined ? visit(path.join(nested, "mod.rs"), nested) : visit(own, nested);
    });
  };
  return visit(file, path.dirname(file)) && database;
}

const integrationTargets = (metadata) => metadata.packages.filter(pkg => metadata.workspace_members.includes(pkg.id))
  .flatMap(pkg => pkg.targets.filter(target => target.kind.includes("test") && target.test !== false).map(target => ({ ...target, pkg })));
/** The names the unit test job does not build. Cargo selects targets by name alone, so one ordinary target keeps its name. */
export function databaseOnlyTargets(metadata, read) {
  const targets = integrationTargets(metadata);
  const ordinary = new Set(targets.filter(target => !target.src_path || !databaseOnly(target.src_path, read)).map(target => target.name));
  return new Set(targets.map(target => target.name).filter(name => !ordinary.has(name)));
}

// Partition build targets, not test execution: linking integration binaries dominates hosted time. The database job
// builds and runs the targets that hold nothing but database tests, so linking them here as well would be in vain.
export function buildTargets(metadata, index, count) {
  if (index === undefined && count === undefined) return ["--workspace"];
  const shard = Number(index), total = Number(count);
  assert.ok(Number.isInteger(shard) && Number.isInteger(total) && shard >= 1 && shard <= total, "invalid nextest shard");
  const members = new Set(metadata.workspace_members);
  const packages = metadata.packages.filter(pkg => members.has(pkg.id));
  assert.ok(packages.every(pkg => pkg.targets.every(target => !target.test || target.kind.some(kind => ["lib", "rlib", "dylib", "cdylib", "staticlib", "proc-macro", "bin", "test"].includes(kind)))), "unsupported nextest test target");
  const features = new Map(metadata.resolve?.nodes.map(node => [node.id, new Set(node.features)]));
  const enabled = new Set(), disabled = new Set();
  for (const target of integrationTargets(metadata)) {
    const required = target["required-features"] ?? [];
    assert.ok(!required.length || features.has(target.pkg.id), `missing resolved features for ${target.pkg.id}`);
    (required.every(feature => features.get(target.pkg.id).has(feature)) ? enabled : disabled).add(target.name);
  }
  for (const name of enabled) assert.ok(!disabled.has(name), `ambiguous feature-gated test target: ${name}`);
  const elsewhere = databaseOnlyTargets(metadata);
  const targets = [...enabled].filter(name => !elsewhere.has(name)).sort();
  assert.ok(total <= targets.length, "nextest shard has no integration targets");
  return ["--workspace", ...(shard === 1 ? ["--lib", "--bins"] : []),
    ...targets.filter((_, i) => i % total === shard - 1).flatMap(name => ["--test", name])];
}

// A crate whose features are the same with and without the test features lists the same tests both times.
// Only the others can have a test that the featured variant lacks, or an ordinary one that only it has.
export function packagesWithTestFeatures(plain, featured) {
  const features = (metadata) => new Map(metadata.resolve.nodes.map(node => [node.id, [...node.features].sort().join()]));
  const before = features(plain), after = features(featured);
  const names = featured.packages.filter(pkg => featured.workspace_members.includes(pkg.id) && before.get(pkg.id) !== after.get(pkg.id)).map(pkg => pkg.name);
  assert.ok(names.length, "the test features change no crate");
  return names;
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
  let database = false, shard = "1/1", timings, build, binaries, partitions = 1;
  while (args.length) {
    const option = args.shift();
    if (option === "--db") database = true;
    else if (option === "--shard") shard = args.shift();
    else if (option === "--timings") timings = args.shift();
    else if (option === "--partitions") partitions = Number(args.shift());
    else if (option === "--build") build = [args.shift(), args.shift()];
    else if (option === "--binaries") binaries = args.shift();
    else assert.fail(`unknown backend test option: ${option}`);
  }
  const parsed = shard?.match(/^(\d+)\/(\d+)$/);
  assert.ok(parsed, "database shard must be N/TOTAL");
  const number = Number(parsed[1]), total = Number(parsed[2]);
  assert.ok(number >= 1 && number <= total && total <= 4, "database shard must be within 1..4");
  assert.ok(database || shard === "1/1" && !timings && !build && !binaries, "database shard options require --db");
  assert.ok(partitions === 1 || build && partitions === 4, "partitioned builds require four archives");
  assert.ok(!build || ["featured", "default"].includes(build[0]) && build[1] && shard === "1/1" && !binaries,
    "usage: --db --build featured|default <directory>");
  return { database, partitions, shard: number, total, timings, build: build && [build[0], path.resolve(build[1])], binaries: binaries && path.resolve(binaries) };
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
  const builtTwice = command.database ? packagesWithTestFeatures(cargoJSON(["metadata", "--locked", "--format-version", "1"]), metadata) : [];
  const targets = command.database ? ["--workspace"] : buildTargets(metadata, env.NEXTEST_SHARD, env.NEXTEST_SHARDS);
  const config = ["--profile", "ci", "--config-file", path.join(root, ".config/nextest.toml")];
  const buildArgs = (selectedFeatures = [], targetFilters = []) => [
    ...(command.database && !selectedFeatures.length ? builtTwice.flatMap(name => ["-p", name]) : targets), ...targetFilters, "--locked", ...selectedFeatures];
  const nextestArgs = (selectedFeatures, targetFilters) => [...buildArgs(selectedFeatures, targetFilters), ...config, "--ignore-default-filter"];
  const defaultArgs = nextestArgs(command.database ? [] : features), featuredArgs = nextestArgs(features);
  // Prebuilt binaries extract into this workspace, where compile-time paths such as CARGO_BIN_EXE_* point.
  const prebuilt = (variant) => ["--archive-file", path.join(command.binaries, `${variant}.tar.zst`), "--extract-to", metadata.workspace_root, "--extract-overwrite", ...config, "--ignore-default-filter"];
  // The archive leaves its own metadata there, so a second run needs no second extraction.
  const metadataFile = (name) => path.join(metadata.target_directory, "nextest", `${name}-metadata.json`);
  const extracted = () => ["--cargo-metadata", metadataFile("cargo"), "--binaries-metadata", metadataFile("binaries"), "--workspace-remap", metadata.workspace_root, "--target-dir-remap", metadata.target_directory, ...config, "--ignore-default-filter"];
  const listed = (variant, args) => command.binaries ? JSON.parse(readFileSync(path.join(command.binaries, `${variant}.json`), "utf8"))
    : cargoJSON(["nextest", "list", ...args, "--message-format", "json"]);
  const packageSources = metadata.packages.filter(pkg => metadata.workspace_members.includes(pkg.id)).map((pkg) => [pkg, sources(path.dirname(pkg.manifest_path))]);
  validateIgnoredTests(packageSources.flatMap(([, files]) => files));
  const byPackage = new Map(packageSources.map(([pkg, files]) => [pkg.id, databaseTests(files)]));
  const packedByPackage = new Map(packageSources.map(([pkg, files]) => [pkg.id, databaseTestsWithoutFeature(files)]));
  const emptyByPackage = new Map(packageSources.map(([pkg, files]) => [pkg.id, databaseTests(files, EMPTY_DATABASE_TEST)]));
  const timings = command.timings && existsSync(command.timings) ? JSON.parse(readFileSync(command.timings, "utf8")) : {};
  if (command.build) {
    const [variant, directory] = command.build, selected = variant === "featured" ? features : [];
    const listing = cargoJSON(["nextest", "list", ...nextestArgs(selected), "--message-format", "json"]);
    const groups = archiveGroups(classifyTests(listing, variant === "default" ? packedByPackage : byPackage), variant, timings, command.partitions);
    for (const [index, binaries] of groups.entries()) {
      const output = groups.length === 1 ? directory : path.join(directory, String(index + 1));
      mkdirSync(output, {recursive: true});
      writeFileSync(path.join(output, `${variant}.json`), JSON.stringify(listing));
      if (!binaries.length) continue;
      const filter = binaries.map(binary => `binary_id(${matcher(binary)})`).join(" | ");
      assert.ok(filter && Buffer.byteLength(filter) < 128 * 1024, "invalid archive filter");
      const archive = path.join(output, `${variant}.tar.zst`), archiving = performance.now();
      const result = spawnSync("cargo", ["nextest", "archive", ...buildArgs(selected), ...config, "-E", filter, "--archive-file", archive], { ...options, stdio: "inherit" });
      assert.ifError(result.error);
      assert.equal(result.status, 0, `cargo nextest archive failed (${result.status ?? result.signal})`);
      summary(`Database test binaries (${variant}, shard ${index + 1}): ${(statSync(archive).size / 2 ** 20).toFixed(0)} MiB archived in ${((performance.now() - archiving) / 1000).toFixed(1)}s.`, env);
    }
    return;
  }
  let inventory, defaultInventory;
  if (command.database) {
    // List and prune default test executables before building featured targets to avoid holding two full sets on disk.
    defaultInventory = classifyTests(listed("default", defaultArgs), byPackage, emptyByPackage);
    pruneTargetExecutables(metadata.target_directory);
    inventory = classifyTests(listed("featured", featuredArgs), byPackage, emptyByPackage);
  } else {
    inventory = classifyTests(cargoJSON(["nextest", "list", ...defaultArgs, "--message-format", "json"]), byPackage);
    defaultInventory = inventory;
  }
  const report = path.join(metadata.workspace_root, "target/nextest/ci");
  mkdirSync(report, { recursive: true });
  for (const name of ["junit.xml", "junit-featured.xml", "junit-featured-migrated.xml", "junit-default.xml", "junit-default-migrated.xml"]) rmSync(path.join(report, name), { force: true });
  let expected, runs, label, artifact = inventory;
  if (command.database) {
    // Only here is every target built, so only here can a test show up that the unit test job leaves out.
    const unbuilt = databaseOnlyTargets(metadata);
    assert.deepEqual([...inventory.selected, ...defaultInventory.selected].filter(([binary]) => unbuilt.has(binary.split("::")[1])), [],
      "ordinary tests in targets the unit test job does not build");
    const ordinaryKeys = new Set(defaultInventory.selected.map(identity));
    const inBoth = ([binary]) => !builtTwice.includes(binary.split("::")[0]);
    const featureOnly = inventory.selected.filter(id => !inBoth(id) && !ordinaryKeys.has(identity(id)));
    const featured = [...inventory.database, ...featureOnly];
    const defaults = defaultInventory.database;
    const featuredKeys = new Set(featured.map(identity)), defaultKeys = new Set(defaults.map(identity));
    const missingInBoth = inventory.featureGatedDatabase.filter((id) => new Set(defaultInventory.featureGatedDatabase.map(identity)).has(identity(id)));
    assert.deepEqual(missingInBoth, [], "database declarations are absent from both feature variants");
    const enabled = inventory.database.filter((id) => !inBoth(id) && !defaultKeys.has(identity(id)));
    const defaultOnly = defaults.filter((id) => !featuredKeys.has(identity(id)));
    const tests = [...featured, ...defaultOnly];
    const plan = command.binaries ? archivePlan(inventory, classifyTests(listed("default"), packedByPackage), featured, defaultOnly, timings, command.total)
      : planDatabaseTests(tests, timings, command.total);
    writeFileSync(path.join(report, "plan.json"), JSON.stringify(plan, null, 2) + "\n");
    const shard = plan.shards[command.shard - 1];
    expected = shard.tests;
    const selected = new Set(expected.map(identity));
    const defaultTests = defaultOnly.filter(id => selected.has(identity(id)));
    runs = [
      { name: "featured", args: command.binaries ? prebuilt("featured") : featuredArgs, tests: featured.filter((id) => selected.has(identity(id))) },
      { name: "default", args: command.binaries ? prebuilt("default") : nextestArgs([], defaultDatabaseTargets(defaultTests)), tests: defaultTests },
    ].filter((run) => run.tests.length);
    // Tests of a migrated schema run after the others of their variant, on copies of a database that is migrated once.
    const migrated = new Set([...inventory.migratedDatabase, ...defaultInventory.migratedDatabase].map(identity));
    runs = runs.flatMap((run) => {
      const [others, copies] = [false, true].map(copied => run.tests.filter(id => migrated.has(identity(id)) === copied));
      return [
        { ...run, tests: others, first: true },
        { ...run, name: `${run.name}-migrated`, args: command.binaries && others.length ? extracted() : run.args, tests: copies, first: !others.length, copied: true },
      ].filter((stage) => stage.tests.length);
    });
    label = "database";
    artifact = { ...inventory, databaseFeaturesEnabled: enabled, defaultOnlyDatabase: defaultOnly, featureOnlyNonDatabase: featureOnly };
    summary(`Rust database tests discovered: ${tests.length} (${featureOnly.length} feature-only non-database, ${enabled.length} enabled by database features, ${defaultOnly.length} requiring the default feature variant); shard ${command.shard}/${command.total} selected ${expected.length} by measured duration (${shard.seconds.toFixed(1)}s estimate).`, env);
    summary(`Source-ignored database quarantine: ${inventory.ignoredDatabase.length} exact owned identities; ${inventory.ignored.length - inventory.ignoredDatabase.length} other source-ignored cases carry ownership and a review date or a kind that needs none.`, env);
  } else {
    const deferred = inventory.database.length + inventory.ignored.length + inventory.featureGatedDatabase.length;
    summary(`Rust tests discovered: ${inventory.selected.length} non-database; ${deferred} deferred (${inventory.database.length} listed database tests, ${inventory.ignored.length} explicitly ignored, ${inventory.featureGatedDatabase.length} database tests in the source that this job does not build).`, env);
    for (const [binary, name] of inventory.ignored) summary(`- Ignored by source attribute: \`${binary} / ${name}\``, env);
    expected = inventory.selected;
    runs = [{ name: "non-database", args: defaultArgs, tests: expected, filter: inventory.filter }];
    label = "non-database";
  }
  writeFileSync(path.join(report, "inventory.json"), JSON.stringify(artifact, null, 2) + "\n");
  // sqlx keeps the database of a failed test, 54 MB each: end a broken stage before they fill the server's 4 GB of memory.
  const failures = command.database ? ["--max-fail", "30"] : ["--no-fail-fast"];
  const results = [];
  let roles;
  // A run that was killed may have left the migrated template in use.
  if (runs.some((run) => run.copied)) useEmptyTemplate();
  for (const run of runs) {
    if (run.first && run.name.startsWith("default")) pruneTargetExecutables(metadata.target_directory);
    if (run.copied) {
      const filling = performance.now();
      summary(`Migrated test database: ${fillTemplate()} migrations applied in ${((performance.now() - filling) / 1000).toFixed(1)}s; ${run.tests.length} tests start from a copy.`, env);
      roles ??= serverRoles();
    }
    rmSync(path.join(report, "junit.xml"), { force: true });
    const runStarted = performance.now();
    const result = spawnSync("cargo", ["nextest", "run", ...run.args, ...failures, "--retries", "0", "--run-ignored", "default", ...filterArguments(run.filter ? [run.filter] : exactFilters(run.tests))], { ...options, stdio: "inherit" });
    if (run.copied) useEmptyTemplate();
    // Migrations check the roles, but once the template is filled they no longer run after every test.
    const changedRoles = roles ? roleChanges(roles) : [];
    if (changedRoles.length) summary(`Server roles differ after ${run.name}:\n${changedRoles.join("\n")}`, env);
    assert.ifError(result.error);
    if (command.binaries) summary(`Shard ${command.shard} ${run.name} extraction and execution: ${((performance.now() - runStarted) / 1000).toFixed(1)}s.`, env);
    // Extracted binaries fill the disk most just after a run; report it before pruning.
    if (command.binaries) spawnSync("df", ["-h", metadata.workspace_root], { stdio: "inherit" });
    const xml = readFileSync(path.join(report, "junit.xml"), "utf8");
    if (command.database) renameSync(path.join(report, "junit.xml"), path.join(report, `junit-${run.name}.xml`));
    const counts = attributes(xml.match(/<testsuites\s[^>]*>/)?.[0] ?? "");
    summary(`JUnit ${run.name}: ${counts.tests ?? "missing"} executed, ${counts.failures ?? "missing"} failures, ${counts.errors ?? "missing"} errors.`, env);
    const missing = run.tests.length - Number(counts.tests ?? 0);
    if (missing > 0) summary(`${missing} of ${run.tests.length} ${run.name} tests were not run.`, env);
    results.push({ result, changedRoles, tests: run.tests, xml });
  }
  pruneTargetExecutables(metadata.target_directory);
  const executed = results.reduce((count, run) => count + verifyJUnit(run.xml, run.tests), 0);
  for (const { result, changedRoles } of results) {
    assert.equal(result.status, 0, `cargo nextest failed (${result.status ?? result.signal})`);
    assert.deepEqual(changedRoles, [], "database tests left server roles changed");
  }
  summary(`JUnit verified: ${executed}/${expected.length} ${label} tests passed in ${((performance.now() - started) / 1000).toFixed(1)}s including discovery and build; no selected tests skipped.`, env);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  try { main(); } catch (error) { console.error(error); process.exitCode = 1; }
}
