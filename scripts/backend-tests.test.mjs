// SPDX-License-Identifier: LicenseRef-Proprietary
import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { existsSync, globSync, mkdtempSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { runInNewContext } from "node:vm";
import yaml from "js-yaml";
import { MEASUREMENTS, hasItsLimit } from "./backend-measurements.mjs";
import * as backendTests from "./backend-tests.mjs";
import { checkPayrollEvidence, checkPayrollSources, checkRequiredCaseSource, requiredPayrollCases } from "./check-payroll-release-gate.mjs";

const { exactFilters, filterArguments, classifyTests, databaseOnly, databaseOnlyTargets, databaseTests, verifyJUnit } = backendTests;
const workflow = yaml.load(readFileSync(new URL("../.github/workflows/ci.yml", import.meta.url), "utf8"));
const suite = (names) => ({ "binary-id": "example::mixed", "package-id": "example", "package-name": "example", status: "listed", testcases: Object.fromEntries(names.map((name) => [name, { ignored: false }])) });
const listing = (...suites) => ({ "rust-suites": Object.fromEntries(suites.map((s) => [s["binary-id"], s])) });

test("source attributes distinguish database tests from ordinary tests and literal decoys", () => {
  const source = `// #[sqlx::test] async fn comment() {}
    const DECOY: &str = r#"#[sqlx::test] async fn literal() {}"#;
    #[sqlx::test(migrator = "MIGRATOR")]
    #[allow(clippy::unwrap_used)]
    async fn database(pool: PgPool) {}
    #[tokio::test] async fn ordinary() {}
    #[test] fn sync_test() {}`;
  assert.deepEqual([...databaseTests([source])], ["database"]);
  assert.throws(() => databaseTests([source, "#[test] fn database() {}"]), /ambiguous/);
});

test("SQLx attributes inside test macros classify their generated cases", () => {
  const source = `macro_rules! db_case { ($name:ident, $value:expr) => {
    #[sqlx::test(migrator = "MIGRATOR")] async fn $name(pool: PgPool) { check(pool, $value).await; }
  }; }
  db_case!(first, true); db_case! { second, false }
  #[test] fn ordinary() {}`;
  assert.deepEqual([...databaseTests([source])], ["first", "second"]);
  assert.throws(() => databaseTests([source.replace("($name:ident, $value:expr)", "($value:expr, $name:ident)")]), /unsupported test macro/);
});

test("only a test that names its migrations may start from a copy of the migrated database", () => {
  const source = `#[sqlx::test] async fn bare(pool: PgPool) {}
    #[sqlx::test(migrations = false)] async fn refused(pool: PgPool) {}
    #[sqlx::test(migrator = "MIGRATOR")] async fn migrated(pool: PgPool) {}
    #[sqlx::test(migrations = "../db/migrations")] async fn folder(pool: PgPool) {}
    #[sqlx::test(fixtures("rows"), migrator = "MIGRATOR")]
    #[ignore = "owner=db; reason=fixture; expires=2099-01-01"]
    async fn ignored(pool: PgPool) {}
    macro_rules! case { ($name:ident) => { #[sqlx::test(migrations = false)] async fn $name(pool: PgPool) {} } }
    case!(generated);
    #[test] fn ordinary() {}`;
  const all = databaseTests([source]), empty = databaseTests([source], backendTests.EMPTY_DATABASE_TEST);
  assert.deepEqual([...empty].sort(), ["bare", "generated", "refused"]);
  const names = [...all, "ordinary"], s = suite(names);
  s.testcases.ignored.ignored = true;
  const inventory = classifyTests(listing(s), new Map([["example", all]]), new Map([["example", empty]]));
  assert.deepEqual(inventory.migratedDatabase.map(([, name]) => name).sort(), ["folder", "migrated"]);
  assert.equal(inventory.database.length, 5);
  // The same name declared both ways in one package stays on the empty database, where sqlx migrates it as before.
  const both = databaseTests([source, "#[sqlx::test(migrations = false)] async fn migrated(pool: PgPool) {}"], backendTests.EMPTY_DATABASE_TEST);
  assert.ok(classifyTests(listing(s), new Map([["example", all]]), new Map([["example", both]])).migratedDatabase.every(([, name]) => name !== "migrated"));
});

test("the repository still applies every migration to an empty database with sqlx", () => {
  const source = readFileSync(new URL("../backend/crates/ontology/canonical-adapter-postgres/tests/canonical_table_ownership.rs", import.meta.url), "utf8");
  assert.ok(databaseTests([source], backendTests.EMPTY_DATABASE_TEST).has("migrated_canonical_tables_have_only_expected_writers"));
  assert.match(source, /SET SESSION AUTHORIZATION console_app[\s\S]*sqlx::migrate!\("\.\.\/\.\.\/platform\/db\/migrations"\)\s*\.run\(/);
});

test("custom-role PostgreSQL cases use the same database marker as pool-injected cases", () => {
  for (const binary of ["apalis_adapter", "apalis_schema_contract", "apalis_runtime_release"]) {
    const source = readFileSync(new URL(`../backend/crates/platform/jobs/tests/${binary}.rs`, import.meta.url), "utf8");
    assert.doesNotMatch(source, /#\[tokio::test\]/, `${binary}: database cases must carry the SQLx attribute`);
    assert.ok(databaseTests([source]).size);
  }
});

test("mixed binaries retain ordinary tests and exclude only sqlx attributes", () => {
  const s = suite(["nested::database", "nested::ordinary"]);
  const result = classifyTests(listing(s), new Map([["example", new Set(["database"])]]));
  assert.deepEqual(result.selected, [["example::mixed", "nested::ordinary"]]);
  assert.deepEqual(result.database, [["example::mixed", "nested::database"]]);
  assert.match(result.filter, /binary_id\(=example::mixed\).*test\(=nested::database\)/);
  assert.doesNotMatch(result.filter, /ordinary/);
});

test("exact filters escape punctuation in binary and test names", () => {
  const s = { ...suite(["db),\\name", "ordinary"]), "binary-id": "binary),\\name" };
  const result = classifyTests(listing(s), new Map([["example", new Set(["db),\\name"])]]));
  assert.equal(result.filter, "not ((binary_id(=binary\\)\\,\\\\name) & (test(=db\\)\\,\\\\name))))");
  const huge = { ...s, "binary-id": "x".repeat(128 * 1024) };
  // The database job reads the listing too, but never passes this filter, so only passing it checks its length.
  const { filter } = classifyTests(listing(huge), new Map([["example", new Set(["db),\\name"])]]));
  assert.throws(() => filterArguments([filter]), /single-argument limit/);
});

test("a shard passes one filter for each test binary, so its number of tests has no limit", () => {
  const names = Array.from({ length: 900 }, (_, index) => `${"a".repeat(80)}_${index}`);
  const filters = exactFilters(["example::first", "example::second"].flatMap((binary) => names.map((name) => [binary, name])));
  assert.deepEqual(filters.map((filter) => filter.slice(0, 35)), ["(binary_id(=example::first) & (test", "(binary_id(=example::second) & (tes"]);
  assert.ok(Buffer.byteLength(filters.join("")) > 128 * 1024 && filters.every((filter) => Buffer.byteLength(filter) < 128 * 1024));
  assert.deepEqual(filterArguments(filters), ["-E", filters[0], "-E", filters[1]]);
  assert.throws(() => filterArguments(exactFilters([["example::first", "a".repeat(128 * 1024)]])), /single-argument limit/);
});

test("database declarations behind disabled features remain visible as deferred", () => {
  const names = databaseTests([`#[sqlx::test] async fn database() {}
    #[cfg(feature = "test-postgres")] #[sqlx::test] async fn feature_database() {}`]);
  const result = classifyTests(listing(suite(["database", "ordinary"])), new Map([["example", names]]));
  assert.deepEqual(result.featureGatedDatabase, [["example", "feature_database"]]);
  assert.equal(result.database.length, 1);
});

test("identical names in other packages stay selected and all-database binaries are compact", () => {
  const first = suite(["database"]);
  const second = { ...suite(["database"]), "binary-id": "other", "package-id": "other" };
  const result = classifyTests(listing(first, second), new Map([["example", new Set(["database"])], ["other", new Set()]]));
  assert.deepEqual(result.selected, [["other", "database"]]);
  assert.equal(result.filter, "not (binary_id(=example::mixed))");
});

test("ignored cases are explicitly accounted for; missing inventories fail closed", () => {
  const s = suite(["ordinary", "known_ignored", "ignored_database"]);
  s.testcases.known_ignored.ignored = true;
  s.testcases.ignored_database.ignored = true;
  const result = classifyTests(listing(s), new Map([["example", new Set(["ignored_database"])]]));
  assert.deepEqual(result.ignored, [["example::mixed", "known_ignored"], ["example::mixed", "ignored_database"]]);
  assert.deepEqual(result.ignoredDatabase, [["example::mixed", "ignored_database"]]);
  assert.equal(result.selected.length, 1);
  assert.deepEqual(classifyTests(listing(s), new Map([["example", new Set(["known_ignored", "ignored_database"])]] )).ignored, result.ignored);
  assert.throws(() => classifyTests(listing(s), new Map()), /missing/);
  assert.throws(() => classifyTests(listing({ ...s, status: "skipped" }), new Map([["example", new Set()]])), /listed/);
  assert.throws(() => classifyTests(listing(), new Map()), /zero/);
});

test("default database builds select each planned Cargo target once across the workspace", () => {
  const tests = [
    ["one::shared", "first"], ["two::shared", "second"], ["one::bin/shared", "third"],
    ["one", "fourth"], ["two", "fifth"], ["one::shared", "sixth"],
  ];
  assert.deepEqual(backendTests.defaultDatabaseTargets(tests), ["--test", "shared", "--bin", "shared", "--lib"]);
});

test("database shards use measured durations and cover each selected identity once", () => {
  const ids = Array.from({ length: 8 }, (_, i) => ["example::db", `case_${i}`]);
  const timings = { tests: Object.fromEntries(ids.map((id, i) => [JSON.stringify(id), i + 1])) };
  const plan = backendTests.planDatabaseTests(ids, timings, 4);
  assert.equal(plan.shards.length, 4);
  assert.deepEqual(plan.shards.flatMap((s) => s.tests).sort(), ids.sort());
  assert.ok(Math.max(...plan.shards.map((s) => s.seconds)) - Math.min(...plan.shards.map((s) => s.seconds)) <= 1);
  for (const invalid of [0, 5, 1.5]) assert.throws(() => backendTests.planDatabaseTests(ids, timings, invalid));
  assert.throws(() => backendTests.planDatabaseTests([ids[0], ids[0]], timings, 1), /duplicate/);
});

test("ignored tests require an unexpired owner, reason and expiry", () => {
  const valid = '#[ignore = "owner=import; reason=open regression; expires=2026-12-03"]\n#[test] fn ignored() {}';
  assert.equal(backendTests.validateIgnoredTests([valid], "2026-11-03"), 1);
  assert.equal(backendTests.validateIgnoredTests(['#[test]\n// ignore-policy: owner=db; reason=feature gate; expires=2026-12-03\n#[cfg_attr(not(feature = "test-postgres"), ignore)]\nfn gated() {}'], "2026-11-03"), 1);
  for (const source of [
    "#[ignore]\n#[test] fn bare() {}",
    '#[ignore = "open regression"]\n#[test] fn unowned() {}',
    valid.replace("2026-12-03", "2026-11-02"),
    valid.replace("2026-12-03", "2026-02-30"),
  ]) assert.throws(() => backendTests.validateIgnoredTests([source], "2026-11-03"), /ignore policy/);
});

test("quarantine expiry warns during the seven-day window, including the deadline", () => {
  const source = '#[ignore = "owner=import; reason=regression; expires=2026-12-03"]\n#[test] fn quarantined() {}';
  for (const [today, expected] of [["2026-11-25", 0], ["2026-11-26", 1], ["2026-12-03", 1]]) {
    const warnings = [];
    assert.equal(backendTests.validateIgnoredTests([source], today, warning => warnings.push(warning)), 1);
    assert.equal(warnings.length, expected, today);
    if (expected) assert.match(warnings[0], /quarantined.*owner=import.*2026-12-03.*unignore.*review/i);
  }
  assert.throws(() => backendTests.validateIgnoredTests([source], "2026-12-04"), /expired ignore policy/);
});

test("manual generators carry ownership without a quarantine deadline", () => {
  const generator = '#[ignore = "owner=privacy; reason=manual baseline generator; kind=generator"]\n#[sqlx::test] async fn generate() {}';
  assert.equal(backendTests.validateIgnoredTests([generator], "2099-01-01"), 1);
  for (const invalid of [generator.replace("owner=privacy", "owner="), generator.replace("owner=privacy", "owner= "), generator.replace("reason=manual baseline generator", "reason="), generator.replace("reason=manual baseline generator", "reason= "), generator.replace("kind=generator", "kind=test")]) {
    assert.throws(() => backendTests.validateIgnoredTests([invalid]), /ignore policy/);
  }
});

test("a measurement needs no review date once it is listed and asserts its limit", () => {
  const measured = `#[ignore = "owner=hr; reason=isolated load test; kind=measurement"]
#[sqlx::test]
async fn load(pool: PgPool) {
    qualify(pool, 100).await;
}
async fn qualify(pool: PgPool, people: usize) {
    assert!(
        p99 < Duration::from_millis(500),
        "too slow"
    );
}
fn unrelated() {
    assert!(elapsed <= Duration::from_secs(1));
}
`;
  const listed = (limit) => ({ load: { limit } });
  assert.equal(hasItsLimit(measured, "load", listed("p99 < Duration::from_millis(500)")), true);
  for (const [source, list] of [
    [measured, {}],
    [measured, listed("p99 < Duration::from_millis(900)")],
    [measured, listed("elapsed <= Duration::from_secs(1)")],
    [measured, listed("people > 0")],
    [measured.replace("    qualify(pool, 100).await;", "    // qualify(pool, 100).await;"), listed("p99 < Duration::from_millis(500)")],
    [measured.replace("assert!(", "eprintln!("), listed("p99 < Duration::from_millis(500)")],
  ]) assert.equal(hasItsLimit(source, "load", list), false);
  // An ordinary ignored test cannot borrow the word: it is not on the list.
  assert.throws(() => backendTests.validateIgnoredTests([measured]), /load: invalid or expired ignore policy/);
});

test("every repository ignore has live ownership metadata and staggered review dates", () => {
  const readRust = (directory) => readdirSync(directory, { withFileTypes: true }).flatMap((entry) => {
    const file = path.join(directory, entry.name);
    return entry.isDirectory() ? readRust(file) : entry.name.endsWith(".rs") ? [readFileSync(file, "utf8")] : [];
  });
  const sources = readRust(fileURLToPath(new URL("../backend", import.meta.url)));
  assert.ok(backendTests.validateIgnoredTests(sources) > 0);
  const measured = sources.flatMap(source => [...source.matchAll(/kind=measurement"\]\s*(?:async )?fn (\w+)/g)].map(match => match[1]));
  assert.deepEqual(measured.sort(), Object.keys(MEASUREMENTS).sort(), "the list names every measurement once, and nothing else");
  const expiries = sources.flatMap(source => [...source.matchAll(/#\[ignore = "[^"\n]*expires=(\d{4}-\d{2}-\d{2})"\]/g)].map(match => match[1]));
  assert.equal(new Set(expiries).size, expiries.length, "quarantine reviews must be staggered");
});

const junit = (cases, extra = "", failures = 0) => `<?xml version="1.0"?><testsuites tests="${cases.length}" failures="${failures}" errors="0"><testsuite>${cases.map(([binary, name]) => `<testcase classname="${binary}" name="${name}">${extra}</testcase>`).join("")}</testsuite></testsuites>`;
test("JUnit proves exact execution, including XML entities, rather than just a log count", () => {
  assert.equal(verifyJUnit(junit([["binary", "a&amp;b"]]), [["binary", "a&b"]]), 1);
  const expected = [["binary", "one"], ["binary", "two"]];
  assert.equal(verifyJUnit(junit(expected), expected), 2);
  assert.throws(() => verifyJUnit(junit(expected).replace('errors="0"', 'errors="1"'), expected), /test errors/);
  for (const xml of ["", junit(expected.slice(0, 1)), junit([expected[0], expected[0]]), junit([["wrong", "one"], expected[1]]), junit(expected, "<skipped/>"), junit(expected, "<failure/>", 1), junit(expected).replace('tests="2"', 'tests="3"')]) {
    assert.throws(() => verifyJUnit(xml, expected));
  }
});

test("payroll admission fails when a required test disappears from both discovery and the report", () => {
  const dir = mkdtempSync(path.join(tmpdir(), "payroll-domain-"));
  try {
    const required = requiredPayrollCases("--domain");
    const write = (selected, xml = junit(selected)) => {
      writeFileSync(path.join(dir, "inventory.json"), JSON.stringify({ selected }));
      writeFileSync(path.join(dir, "junit.xml"), xml);
      return () => checkPayrollEvidence("--domain", dir);
    };
    assert.equal(write([...required, ["other", "test"]])(), 10);
    assert.throws(write(required.slice(1)), /expected one passing payroll test/);
    assert.throws(write([...required, required[0]]), /expected one passing payroll test/);
    assert.throws(write([["unrelated", required[0][1]], ...required.slice(1)]), /expected one passing payroll test/);
    assert.throws(write(required, junit(required.slice(1))), /JUnit count/);
    assert.throws(write(required, junit(required, "<failure/>")), /unsuccessful case/);
    assert.throws(write(required, junit(required, "<skipped/>")), /unsuccessful case/);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test("payroll database evidence covers every shard and every required identity exactly once", () => {
  const dir = mkdtempSync(path.join(tmpdir(), "payroll-database-"));
  try {
    const verify = () => checkPayrollEvidence("--database", dir);
    const plan = backendTests.planDatabaseTests(requiredPayrollCases("--database"), {}, 2);
    assert.throws(verify, /plan missing/);
    for (const shard of plan.shards) {
      const folder = path.join(dir, "db-test-results-" + shard.id);
      mkdirSync(folder);
      writeFileSync(path.join(folder, "plan.json"), JSON.stringify(plan));
      writeFileSync(path.join(folder, "junit-featured.xml"), junit(shard.tests));
      if (shard.id === 1) assert.throws(verify, /shard missing/);
    }
    assert.equal(verify(), 16);
    const last = path.join(dir, "db-test-results-2");
    writeFileSync(path.join(last, "junit-featured.xml"), junit(plan.shards[1].tests, "", 1));
    assert.throws(verify, /database test failures/);
    writeFileSync(path.join(last, "junit-featured.xml"), junit(plan.shards[0].tests));
    assert.throws(verify, /identities differ/);
    const first = path.join(dir, "db-test-results-1", "junit-featured.xml");
    writeFileSync(first, junit(plan.shards[1].tests));
    assert.throws(verify, /identities differ/); // Combined totals still match after a swap.
    writeFileSync(first, junit(plan.shards[0].tests));
    writeFileSync(path.join(last, "junit-featured.xml"), junit(plan.shards[1].tests));
    writeFileSync(path.join(last, "plan.json"), JSON.stringify({ ...plan, tests: plan.tests.slice(1) }));
    assert.throws(verify, /inventories differ|plan identities differ/);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test("runner propagates failures, refuses stale/missing JUnit and runs without database credentials", () => {
  const root = mkdtempSync(path.join(tmpdir(), "backend-tests-"));
  // A crate with the same features in both variants: only the featured build covers it.
  const alike = mkdtempSync(path.join(tmpdir(), "backend-alike-"));
  try {
    mkdirSync(path.join(root, "bin"));
    const sourceFile = path.join(root, "lib.rs");
    writeFileSync(sourceFile, '#[test] fn ordinary() {}\n#[sqlx::test] async fn database(pool: PgPool) {}\n#[sqlx::test]\n#[ignore = "owner=db; reason=fixture; expires=2099-01-01"]\nasync fn ignored_database(pool: PgPool) {}\n#[cfg(feature = "test-postgres")] #[sqlx::test] async fn feature_database() {}\n#[cfg(not(feature = "test-postgres"))] #[sqlx::test] async fn default_database() {}\n#[cfg(feature = "test-postgres")] #[test] fn feature_ordinary() {}');
    const s = suite(["ordinary", "database", "default_database", "ignored_database", "tooling"]);
    s.testcases.ignored_database.ignored = true;
    s.testcases.tooling.ignored = true;
    const db = suite(["ordinary", "database", "ignored_database", "feature_database", "feature_ordinary", "tooling"]);
    db.testcases.ignored_database.ignored = true;
    db.testcases.tooling.ignored = true;
    writeFileSync(path.join(root, "metadata.json"), JSON.stringify({ workspace_root: root, target_directory: path.join(root, "custom-build-cache"), workspace_members: ["example", "alike"], packages: [{ id: "example", name: "example", manifest_path: path.join(root, "Cargo.toml"), targets: [{ name: "first", kind: ["test"] }, { name: "second", kind: ["test"] }, { name: "openapi_drift", kind: ["test"], "required-features": ["full"] }] }, { id: "alike", name: "alike", manifest_path: path.join(alike, "Cargo.toml"), targets: [] }] }));
    writeFileSync(path.join(root, "list.json"), JSON.stringify(listing(s)));
    writeFileSync(path.join(root, "list-db.json"), JSON.stringify(listing(db, { ...suite(["alike_ordinary", "alike_database"]), "package-id": "alike", "binary-id": "alike" })));
    const cargo = `#!${process.execPath}
const fs = require('node:fs'), path = require('node:path');
const root = process.env.FIXTURE_ROOT, args = process.argv.slice(2);
if (Boolean(process.env.DATABASE_URL || process.env.PGHOST) !== (process.env.EXPECT_DATABASE === '1')) process.exit(91);
if (process.env.EXPECT_DATABASE === '1' && args[0] === 'nextest') {
  const defaultRun = args[1] === 'run' && !args.includes('--features');
  const targetFlags = ['--test', '--bin', '--bins', '--lib'];
  const everyCrate = args.includes('--workspace') && !args.includes('-p');
  if (everyCrate !== args.includes('--features') || (!defaultRun && targetFlags.some(flag => args.includes(flag)))) process.exit(95);
}
if (args[0] === 'metadata') {
  const metadata = JSON.parse(fs.readFileSync(path.join(root, 'metadata.json')));
  metadata.resolve = { nodes: [{ id: 'example', features: args.includes('--features') ? ['full'] : [] }, { id: 'alike', features: ['own'] }] };
  process.stdout.write(JSON.stringify(metadata));
}
else if (args[1] === 'list') {
  fs.writeFileSync(path.join(root, 'list-args.json'), JSON.stringify(args));
  process.stdout.write(fs.readFileSync(path.join(root, process.env.EXPECT_DATABASE === '1' && args.includes('--features') ? 'list-db.json' : 'list.json')));
  if (process.env.MODE === 'spawn-error') fs.unlinkSync(__filename);
}
else {
  fs.writeFileSync(path.join(root, 'args.json'), JSON.stringify(args));
  const callsFile = path.join(root, 'calls.json');
  const calls = fs.existsSync(callsFile) ? JSON.parse(fs.readFileSync(callsFile)) : [];
  calls.push(args);
  fs.writeFileSync(callsFile, JSON.stringify(calls));
  const result = process.env.EXPECT_DATABASE === '1' && args.includes('--features') ? 'result-db.xml' : 'result.xml';
  if (process.env.MODE !== 'missing') fs.copyFileSync(path.join(root, result), path.join(root, 'target/nextest/ci/junit.xml'));
  process.exit(process.env.MODE === 'exit' ? 100 : 0);
}
`;
    for (const mode of ["pass", "sharded", "sharded-first", "failure", "exit", "missing", "skipped", "spawn-error"]) {
      writeFileSync(path.join(root, "bin/cargo"), cargo, { mode: 0o755 });
      writeFileSync(path.join(root, "result.xml"), junit([["example::mixed", "ordinary"]], mode === "skipped" ? "<skipped/>" : "", mode === "failure" ? 1 : 0));
      writeFileSync(path.join(root, "result-db.xml"), junit([["example::mixed", "database"], ["example::mixed", "feature_database"]]));
      const result = spawnSync(process.execPath, [new URL("./backend-tests.mjs", import.meta.url).pathname], { encoding: "utf8", env: { ...process.env, PATH: `${root}/bin`, FIXTURE_ROOT: root, MODE: mode, NEXTEST_SHARD: mode === "sharded" ? "2" : mode === "sharded-first" ? "1" : undefined, NEXTEST_SHARDS: mode.startsWith("sharded") ? "2" : undefined, DATABASE_URL: "postgres://unused.invalid/db", PGHOST: "unused.invalid", GITHUB_STEP_SUMMARY: path.join(root, "summary.md") } });
      assert.equal(result.status, ["pass", "sharded-first", "sharded"].includes(mode) ? 0 : 1, result.stdout + result.stderr);
      if (mode === "sharded") {
        const args = JSON.parse(readFileSync(path.join(root, "args.json"), "utf8"));
        assert.ok(args.includes("--workspace"));
        assert.deepEqual(args.slice(args.indexOf("--test"), args.indexOf("--test") + 2), ["--test", "openapi_drift"], "full-feature drift binary must be in the shard plan");
        assert.ok(!args.includes("--lib") && !args.includes("--bins"));
      }
      if (mode === "sharded-first") {
        const args = JSON.parse(readFileSync(path.join(root, "args.json"), "utf8"));
        assert.deepEqual(args.filter((_, i) => args[i - 1] === "--test"), ["first", "second"]);
        assert.ok(args.includes("--lib") && args.includes("--bins"));
      }
      if (mode === "spawn-error") assert.match(result.stderr, /spawnSync cargo ENOENT/);
      assert.equal(JSON.parse(readFileSync(path.join(root, "target/nextest/ci/inventory.json"), "utf8")).selected.length, 1);
    }
    const args = JSON.parse(readFileSync(path.join(root, "args.json"), "utf8"));
    const listArgs = JSON.parse(readFileSync(path.join(root, "list-args.json"), "utf8"));
    for (const command of [listArgs, args]) {
      assert.equal(command[command.indexOf("--features") + 1], "console-app/full", "discovery and execution must include full-feature OpenAPI drift tests");
    }
    for (const flag of ["--workspace", "--locked", "--no-fail-fast", "--ignore-default-filter"]) assert.ok(args.includes(flag));
    assert.equal(args[args.indexOf("--retries") + 1], "0");
    assert.equal(args[args.indexOf("--run-ignored") + 1], "default");
    assert.ok(readFileSync(path.join(root, "summary.md"), "utf8").includes("1/1 non-database tests passed"));
    assert.match(readFileSync(path.join(root, "summary.md"), "utf8"), /5 deferred \(2 listed database tests, 2 explicitly ignored, 1 database tests in the source that this job does not build\)/);
    assert.match(readFileSync(path.join(root, "summary.md"), "utf8"), /Ignored by source attribute: `example::mixed \/ tooling`/);

    writeFileSync(path.join(alike, "lib.rs"), '#[test] fn alike_ordinary() {}\n#[sqlx::test] async fn alike_database() {}\n');
    writeFileSync(path.join(root, "bin/cargo"), cargo, { mode: 0o755 });
    writeFileSync(path.join(root, "result.xml"), junit([["example::mixed", "default_database"]]));
    writeFileSync(path.join(root, "result-db.xml"), junit([...["database", "feature_database", "feature_ordinary"].map(name => ["example::mixed", name]), ["alike", "alike_database"]]));
    const database = spawnSync(process.execPath, [new URL("./backend-tests.mjs", import.meta.url).pathname, "--db", "--shard", "1/1"], { encoding: "utf8", env: {
      ...process.env, PATH: `${root}/bin`, FIXTURE_ROOT: root, MODE: "pass", EXPECT_DATABASE: "1", NEXTEST_SHARD: "2", NEXTEST_SHARDS: "2",
      DATABASE_URL: "postgres://postgres@127.0.0.1/postgres", PGHOST: "127.0.0.1", GITHUB_STEP_SUMMARY: path.join(root, "db-summary.md"),
    } });
    assert.equal(database.status, 0, database.stdout + database.stderr);
    const dbCalls = JSON.parse(readFileSync(path.join(root, "calls.json"), "utf8")).slice(-2);
    assert.equal(dbCalls.length, 2);
    const dbArgs = dbCalls[0], defaultArgs = dbCalls[1];
    assert.deepEqual(defaultArgs.slice(2, 6), ["-p", "example", "--test", "mixed"], "only the crate whose features differ is built without them");
    assert.ok(!defaultArgs.includes("--features"));
    assert.match(defaultArgs.at(-1), /test\(=default_database\)/);
    assert.equal(dbArgs[dbArgs.indexOf("--features") + 1], "test-postgres,console-app/full,console-app/e2e-test-support,console-app/dev-auth,console-docs-rest/test-seaweedfs");
    assert.equal(dbArgs[dbArgs.indexOf("--run-ignored") + 1], "default");
    const dbFilters = dbArgs.filter((_, i) => dbArgs[i - 1] === "-E").join(" ");
    for (const name of ["database", "feature_database", "feature_ordinary", "alike_database"]) assert.ok(dbFilters.includes(`test(=${name})`));
    for (const name of ["ordinary", "tooling", "ignored_database", "alike_ordinary"]) assert.ok(!dbFilters.includes(`test(=${name})`));
    const dbInventory = JSON.parse(readFileSync(path.join(root, "target/nextest/ci/inventory.json"), "utf8"));
    assert.deepEqual(dbInventory.ignoredDatabase, [["example::mixed", "ignored_database"]]);
    assert.deepEqual(dbInventory.featureOnlyNonDatabase, [["example::mixed", "feature_ordinary"]]);
    assert.deepEqual(dbInventory.databaseFeaturesEnabled, [["example::mixed", "feature_database"]]);
    assert.match(readFileSync(path.join(root, "db-summary.md"), "utf8"), /5\/5 database tests passed/);
    assert.match(readFileSync(path.join(root, "db-summary.md"), "utf8"), /Source-ignored database quarantine: 1 exact owned identities/);

    // A test the source scan took for a database test would run nowhere: the database job, which lists every target, says so.
    const metadataFile = path.join(root, "metadata.json"), metadata = readFileSync(metadataFile, "utf8");
    writeFileSync(path.join(root, "mixed.rs"), "#[sqlx::test] async fn database(pool: PgPool) {}");
    const misread = JSON.parse(metadata);
    misread.packages[0].targets.push({ name: "mixed", kind: ["test"], src_path: path.join(root, "mixed.rs") });
    writeFileSync(metadataFile, JSON.stringify(misread));
    const lost = spawnSync(process.execPath, [new URL("./backend-tests.mjs", import.meta.url).pathname, "--db"], { encoding: "utf8", env: {
      ...process.env, PATH: `${root}/bin`, FIXTURE_ROOT: root, MODE: "pass", EXPECT_DATABASE: "1", DATABASE_URL: "postgres://postgres@127.0.0.1/postgres",
    } });
    assert.equal(lost.status, 1, lost.stdout + lost.stderr);
    assert.match(lost.stderr, /ordinary tests in targets the unit test job does not build/);
    writeFileSync(metadataFile, metadata);

    const deadline = new Date(Date.now() + 7 * 24 * 60 * 60 * 1000).toISOString().slice(0, 10);
    writeFileSync(sourceFile, readFileSync(sourceFile, "utf8").replace("expires=2099-01-01", `expires=${deadline}`));
    writeFileSync(path.join(root, "result.xml"), junit([["example::mixed", "ordinary"]]));
    const warning = spawnSync(process.execPath, [new URL("./backend-tests.mjs", import.meta.url).pathname], { encoding: "utf8", env: {
      ...process.env, PATH: `${root}/bin`, FIXTURE_ROOT: root, MODE: "pass", GITHUB_STEP_SUMMARY: path.join(root, "warning-summary.md"),
    } });
    assert.equal(warning.status, 0, warning.stdout + warning.stderr);
    assert.match(warning.stderr, /::warning::ignored_database: owner=db; quarantine expires/);
    assert.match(readFileSync(path.join(root, "warning-summary.md"), "utf8"), /Warning: ignored_database: owner=db; quarantine expires/);
    writeFileSync(sourceFile, readFileSync(sourceFile, "utf8").replace(`expires=${deadline}`, "expires=2099-01-01"));

    writeFileSync(sourceFile, readFileSync(sourceFile, "utf8").replace("expires=2099-01-01", "expires=2000-01-01"));
    const expired = spawnSync(process.execPath, [new URL("./backend-tests.mjs", import.meta.url).pathname], { encoding: "utf8", env: {
      ...process.env, PATH: `${root}/bin`, FIXTURE_ROOT: root, MODE: "pass",
    } });
    assert.equal(expired.status, 1, expired.stdout + expired.stderr);
    assert.match(expired.stderr, /ignored_database: invalid or expired ignore policy/);
    writeFileSync(sourceFile, readFileSync(sourceFile, "utf8").replace("expires=2000-01-01", "expires=2099-01-01"));

    writeFileSync(sourceFile, readFileSync(sourceFile, "utf8") + '\n#[cfg(feature = "never-enabled")] #[sqlx::test] async fn missing_database() {}\n');
    const missing = spawnSync(process.execPath, [new URL("./backend-tests.mjs", import.meta.url).pathname, "--db"], { encoding: "utf8", env: {
      ...process.env, PATH: `${root}/bin`, FIXTURE_ROOT: root, MODE: "pass", EXPECT_DATABASE: "1", DATABASE_URL: "postgres://postgres@127.0.0.1/postgres",
    } });
    assert.equal(missing.status, 1, missing.stdout + missing.stderr);
    assert.match(missing.stderr, /database declarations are absent from both feature variants/);
    writeFileSync(sourceFile, readFileSync(sourceFile, "utf8").replace(/\n#\[cfg\(feature = "never-enabled"\)\].*\n$/, "\n"));

    // The variant without the test features does not build this crate, so a test that only it could have must not vanish.
    writeFileSync(path.join(alike, "lib.rs"), readFileSync(path.join(alike, "lib.rs"), "utf8") + '#[cfg(not(feature = "own"))] #[sqlx::test] async fn alike_default_only() {}\n');
    const unbuilt = spawnSync(process.execPath, [new URL("./backend-tests.mjs", import.meta.url).pathname, "--db"], { encoding: "utf8", env: {
      ...process.env, PATH: `${root}/bin`, FIXTURE_ROOT: root, MODE: "pass", EXPECT_DATABASE: "1", DATABASE_URL: "postgres://postgres@127.0.0.1/postgres",
    } });
    assert.equal(unbuilt.status, 1, unbuilt.stdout + unbuilt.stderr);
    assert.match(unbuilt.stderr, /absent from both feature variants[\s\S]*'alike',\n\+\s+'alike_default_only'/);
  } finally { for (const directory of [root, alike]) rmSync(directory, { recursive: true, force: true }); }
});

test("database shards extract each feature variant once, migrate one database and never compile", () => {
  const root = mkdtempSync(path.join(tmpdir(), "backend-archives-"));
  try {
    mkdirSync(path.join(root, "bin"));
    mkdirSync(path.join(root, "target/nextest/ci"), { recursive: true });
    writeFileSync(path.join(root, "lib.rs"), '#[test] fn ordinary() {}\n#[sqlx::test] async fn database(pool: PgPool) {}\n#[sqlx::test(migrator = "M")] async fn copied(pool: PgPool) {}\n#[cfg(not(feature = "test-postgres"))] #[sqlx::test(migrator = "M")] async fn default_database() {}\n');
    writeFileSync(path.join(root, "metadata.json"), JSON.stringify({ workspace_root: root, target_directory: path.join(root, "target"), workspace_members: ["example"], packages: [{ id: "example", name: "example", manifest_path: path.join(root, "Cargo.toml"), targets: [] }] }));
    writeFileSync(path.join(root, "default-list.json"), JSON.stringify(listing(suite(["ordinary", "database", "copied", "default_database"]), { ...suite(["plain"]), "binary-id": "example::plain" })));
    writeFileSync(path.join(root, "featured-list.json"), JSON.stringify(listing(suite(["ordinary", "database", "copied"]))));
    writeFileSync(path.join(root, "featured.xml"), junit([["example::mixed", "database"]]));
    writeFileSync(path.join(root, "extracted.xml"), junit([["example::mixed", "copied"]]));
    writeFileSync(path.join(root, "default.xml"), junit([["example::mixed", "default_database"]]));
    writeFileSync(path.join(root, "bin/cargo"), `#!${process.execPath}
const fs = require('node:fs'), path = require('node:path');
const root = process.env.FIXTURE_ROOT, args = process.argv.slice(2);
fs.appendFileSync(path.join(root, 'calls.jsonl'), JSON.stringify(args) + '\\n');
const variant = args.includes('--features') ? 'featured' : 'default';
if (args[0] === 'metadata') process.stdout.write(JSON.stringify({ ...JSON.parse(fs.readFileSync(path.join(root, 'metadata.json'))), resolve: { nodes: [{ id: 'example', features: [variant] }] } }));
else if (args[1] === 'list') process.stdout.write(fs.readFileSync(path.join(root, variant + '-list.json')));
else if (args[1] === 'archive') fs.writeFileSync(args[args.indexOf('--archive-file') + 1], variant);
else {
  const archive = args.includes('--archive-file') ? path.basename(args[args.indexOf('--archive-file') + 1], '.tar.zst') : 'extracted';
  fs.appendFileSync(path.join(root, 'stages'), 'run ' + archive + '\\n');
  fs.copyFileSync(path.join(root, archive + '.xml'), path.join(root, 'target/nextest/ci/junit.xml'));
}
`, { mode: 0o755 });
    // Stands for the server: it knows which template is in use and whether the migrations have run.
    writeFileSync(path.join(root, "bin/docker"), `#!${process.execPath}
const fs = require('node:fs'), file = require('node:path').join(process.env.FIXTURE_ROOT, 'stages');
const sql = fs.readFileSync(0, 'utf8'), stages = fs.existsSync(file) ? fs.readFileSync(file, 'utf8').trim().split('\\n') : [];
if (sql.includes('pg_auth_members')) process.stdout.write('{"rolname": "app"}\\n' + (process.env.LEFT_ROLE && stages.filter(stage => stage === 'use migrated').length > 1 ? '{"rolname": "left"}\\n' : ''));
const inUse = stages.filter(stage => stage.startsWith('use ')).at(-1) ?? 'use empty';
const asked = sql.match(/datname = 'console_template_([a-z]+)'/)?.[1], used = sql.match(/console_template_([a-z]+) RENAME TO template1/)?.[1];
if (asked ? inUse !== 'use ' + asked : sql.includes('shobj_description') && stages.includes('migrate')) process.stdout.write('1');
if (sql.includes('INSERT INTO public._sqlx_migrations')) fs.appendFileSync(file, 'migrate\\n');
if (used) fs.appendFileSync(file, 'use ' + used + '\\n');
`, { mode: 0o755 });
    const binaries = path.join(root, "binaries");
    const calls = () => readFileSync(path.join(root, "calls.jsonl"), "utf8").trim().split("\n").map(line => JSON.parse(line)).filter(args => args[0] === "nextest");
    const script = new URL("./backend-tests.mjs", import.meta.url).pathname;
    const env = { ...process.env, PATH: `${root}/bin`, FIXTURE_ROOT: root, DATABASE_URL: undefined, PGHOST: undefined };
    for (const variant of ["featured", "default"]) {
      rmSync(path.join(root, "calls.jsonl"), { force: true });
      const build = spawnSync(process.execPath, [script, "--db", "--build", variant, binaries], { encoding: "utf8", env });
      assert.equal(build.status, 0, build.stdout + build.stderr);
      assert.deepEqual(JSON.parse(readFileSync(path.join(binaries, `${variant}.json`), "utf8")), JSON.parse(readFileSync(path.join(root, `${variant}-list.json`), "utf8")));
      assert.equal(readFileSync(path.join(binaries, `${variant}.tar.zst`), "utf8"), variant);
      const [list, archive] = calls();
      assert.deepEqual([list[1], archive[1]], ["list", "archive"]);
      // The archive builds exactly what the listing built, so the listing names the archived binaries.
      assert.deepEqual(archive.slice(2, archive.indexOf("--profile")), list.slice(2, list.indexOf("--profile")));
      assert.deepEqual(archive.slice(2, 4), variant === "featured" ? ["--workspace", "--locked"] : ["-p", "example"]);
      assert.ok(archive.includes("--locked"));
      assert.equal(archive.includes("--features"), variant === "featured");
      // Shards run only database tests from the default variant; every featured binary may hold a feature-only test.
      assert.equal(archive.includes("-E") && archive[archive.indexOf("-E") + 1], "binary_id(=example::mixed)");
    }
    rmSync(path.join(root, "calls.jsonl"), { force: true });
    const runShard = (extra) => spawnSync(process.execPath, [script, "--db", "--shard", "1/1", "--binaries", binaries], { encoding: "utf8", env: { ...env, DATABASE_URL: "postgres://postgres@127.0.0.1/postgres", POSTGRES_CONTAINER: "fixture", ...extra } });
    const shard = runShard();
    assert.equal(shard.status, 0, shard.stdout + shard.stderr);
    const runs = calls();
    assert.deepEqual(runs.map(args => args[1]), ["run", "run", "run"], "a shard lists from the build's output and builds nothing");
    // The empty template is back before the next stage and at the end, and the migrations ran once.
    assert.deepEqual(readFileSync(path.join(root, "stages"), "utf8").trim().split("\n"),
      ["run featured", "migrate", "use migrated", "run extracted", "use empty", "use migrated", "run default", "use empty"]);
    const reused = runs.splice(1, 1)[0];
    assert.ok(!reused.includes("--archive-file") && !reused.includes("--extract-to"), "the featured binaries are extracted once");
    assert.equal(reused[reused.indexOf("--binaries-metadata") + 1], path.join(root, "target/nextest/binaries-metadata.json"));
    assert.equal(reused[reused.indexOf("--target-dir-remap") + 1], path.join(root, "target"));
    assert.equal(reused.at(-1), "(binary_id(=example::mixed) & (test(=copied)))");
    assert.deepEqual(globSync("junit-*.xml", { cwd: path.join(root, "target/nextest/ci") }).sort(), ["junit-default-migrated.xml", "junit-featured-migrated.xml", "junit-featured.xml"]);
    for (const [args, variant, name] of [[runs[0], "featured", "database"], [runs[1], "default", "default_database"]]) {
      assert.equal(args[args.indexOf("--archive-file") + 1], path.join(binaries, `${variant}.tar.zst`));
      // Compile-time paths such as CARGO_BIN_EXE_* resolve only where the binaries were built.
      assert.equal(args[args.indexOf("--extract-to") + 1], root);
      assert.equal(args[args.indexOf("--max-fail") + 1], "30", "a broken stage ends before kept databases fill the server");
      for (const flag of ["--extract-overwrite", "--ignore-default-filter"]) assert.ok(args.includes(flag), flag);
      for (const flag of ["--workspace", "--locked", "--features", "--test"]) assert.ok(!args.includes(flag), flag);
      assert.equal(args.at(-1), `(binary_id(=example::mixed) & (test(=${name})))`);
    }
    // The role shows only after the first copies were checked: the comparison still starts from the first migration.
    rmSync(path.join(root, "stages"));
    const roleLeft = runShard({ LEFT_ROLE: "1" });
    assert.equal(roleLeft.status, 1, roleLeft.stdout + roleLeft.stderr);
    assert.match(roleLeft.stdout, /Server roles differ after default-migrated:\n\+ \{"rolname": "left"\}\n/);
    assert.match(roleLeft.stderr, /database tests left server roles changed/);
    writeFileSync(path.join(root, "extracted.xml"), junit([]));
    const stopped = runShard();
    assert.equal(stopped.status, 1, stopped.stdout + stopped.stderr);
    assert.match(stopped.stdout, /^1 of 1 featured-migrated tests were not run\.$/m);
    for (const bad of [["--build", "featured", binaries], ["--db", "--build", "other", binaries], ["--db", "--build", "featured"], ["--db", "--build", "default", binaries, "--binaries", binaries]]) {
      const refused = spawnSync(process.execPath, [script, ...bad], { encoding: "utf8", env });
      assert.equal(refused.status, 1, bad.join(" "));
    }
  } finally { rmSync(root, { recursive: true, force: true }); }
});

test("database result collection proves all shards and preserves measured durations", () => {
  const ids = [["binary", "one"], ["binary", "two"]];
  const plan = backendTests.planDatabaseTests(ids, {}, 2);
  const result = backendTests.collectDatabaseResults(plan, [
    junit([["binary", "one"]]).replace('<testcase classname="binary" name="one">', '<testcase classname="binary" name="one" time="1.2">'),
    junit([["binary", "two"]]).replace('<testcase classname="binary" name="two">', '<testcase classname="binary" name="two" time="2.3">'),
  ]);
  assert.deepEqual(result.counts, { tests: 2, passed: 2, failed: 0 });
  assert.deepEqual(result.timings.tests, { '["binary","one"]': 1.2, '["binary","two"]': 2.3 });
  assert.throws(() => backendTests.collectDatabaseResults(plan, [junit(ids.slice(0, 1))]), /identities/);
  assert.throws(() => backendTests.collectDatabaseResults(plan, [junit(ids).replace('tests="2"', 'tests="3"')]), /count/);
});

const dbWorkflowFile = readFileSync(new URL("../.github/workflows/db-tests.yml", import.meta.url), "utf8");
const dbWorkflow = yaml.load(dbWorkflowFile);

test("database runs keep separate queues for pull requests, dev pushes, nightly runs and each dispatched ref", () => {
  const format = (template, ...args) => template.replace(/\{(\d+)\}/g, (_, index) => args[index]);
  const nightly = yaml.load(readFileSync(new URL("../.github/workflows/nightly.yml", import.meta.url), "utf8")).name;
  for (const [event_name, ref, expected, workflow = dbWorkflow.name] of [
    ["pull_request", "refs/pull/7/merge", "db-tests-refs/pull/7/merge"],
    ["push", "refs/heads/dev", "db-tests-trunk"],
    // A called workflow sees its caller's event and workflow name: the nightly production run, scheduled or dispatched on dev.
    ["schedule", "refs/heads/dev", "db-tests-nightly", nightly],
    ["workflow_dispatch", "refs/heads/dev", "db-tests-nightly", nightly],
    ["workflow_dispatch", "refs/heads/dev", "db-tests-dispatch-refs/heads/dev"],
    ["workflow_dispatch", "refs/heads/feature", "db-tests-dispatch-refs/heads/feature"],
    ["workflow_dispatch", "refs/tags/dev", "db-tests-dispatch-refs/tags/dev"],
  ]) {
    const github = { event_name, ref, ref_name: ref.split("/").slice(2).join("/"), workflow };
    const group = dbWorkflow.concurrency.group.replace(/\$\{\{(.*?)\}\}/gs, (_, expression) =>
      runInNewContext(expression, { github, format }));
    assert.equal(group, expected, `${workflow} ${event_name} on ${ref}`);
  }
});

test("an input-free branch dispatch runs the same four database jobs as automatic runs", () => {
  assert.ok(Object.hasOwn(dbWorkflow.on, "workflow_dispatch"));
  assert.deepEqual(Object.keys(dbWorkflow.on.workflow_dispatch?.inputs ?? {}), []);
  for (const [event_name, ref] of [
    ["workflow_dispatch", "refs/heads/feature"], ["push", "refs/heads/dev"],
    ["schedule", "refs/heads/dev"], ["pull_request", "refs/pull/7/merge"],
  ]) {
    const github = { event_name, ref, ref_name: ref.split("/").slice(2).join("/") };
    for (const id of ["db-test-timing-source", "db-test-build", "db-tests", "db-test-timings"]) {
      const job = dbWorkflow.jobs[id];
      const needs = Object.fromEntries([job.needs ?? []].flat().map(name => [name, { result: "success" }]));
      const condition = (job.if ?? "success()").replace(/^\$\{\{\s*|\s*\}\}$/g, "")
        .replace(/needs\.([\w-]+)/g, 'needs["$1"]');
      assert.ok(runInNewContext(condition, {
        github, needs, success: () => true, always: () => true, cancelled: () => false, failure: () => false,
      }), `${event_name}: ${id}`);
    }
  }
});

test("payroll checks consume the unit shard with libraries and the reconciled database reports", () => {
  const unit = workflow.jobs["backend-tests"].steps;
  const domain = unit.find(step => step.run === "node scripts/check-payroll-release-gate.mjs --domain backend/target/nextest/ci");
  assert.equal(domain?.if, "${{ matrix.shard == 1 }}");
  assert.equal(domain["working-directory"], ".");
  assert.ok(unit.indexOf(domain) > unit.findIndex(step => step.run === "node scripts/backend-tests.mjs"));
  const db = dbWorkflow.jobs["db-test-timings"].steps;
  const collect = db.findIndex(step => step.run?.startsWith("node scripts/backend-tests.mjs --collect "));
  const verify = db.findIndex(step => step.run === "node scripts/check-payroll-release-gate.mjs --database .cache/db-test-results");
  assert.ok(collect >= 0 && verify > collect);
  assert.ok(!db[verify].if && !db[verify]["continue-on-error"] && !domain["continue-on-error"]);
});

test("every required payroll case is a test function that CI builds and runs", () => {
  checkPayrollSources();
  const lifecycle = "console-payroll-rest::run_lifecycle_api";
  for (const [mode, binary, name, reason] of [
    ["--database", lifecycle, "professional_validation::a_name_that_was_changed", /declares no function/],
    ["--database", lifecycle, "no_such_module::executive_drives_full_lifecycle_with_audit_readback", /declares no module/],
    ["--database", "console-payroll-rest::no_such_target", "case", /no test target/],
    // A database shard leaves out an ordinary test, and the library run leaves out an integration target.
    ["--database", "console-payroll-domain", "tests::minimum_wage_check_refuses_to_pass_without_hours", /not a test this mode runs/],
    ["--domain", lifecycle, "executive_drives_full_lifecycle_with_audit_readback", /not a test this mode runs/],
    // The function exists, but in a submodule and not at the path the report would show.
    ["--domain", "console-payroll-domain", "minimum_wage_check_refuses_to_pass_without_hours", /declares no function/],
  ]) assert.throws(() => checkRequiredCaseSource(mode, binary, name), reason, name);
});

test("the database workflow is tiered, pinned and limited to four duration shards", () => {
  assert.deepEqual(Object.keys(dbWorkflow.on).sort(), ["pull_request", "push", "workflow_call", "workflow_dispatch"]);
  assert.doesNotMatch(dbWorkflowFile, /^\s*merge_group:/m);
  assert.match(dbWorkflowFile, /merge_group.*database.*proof/);
  assert.doesNotMatch(dbWorkflowFile, /60-minute queue/);
  assert.doesNotMatch(dbWorkflowFile, /CI-[A-Z]+/);
  assert.match(dbWorkflowFile, /push:\s*\n\s*branches: \[dev\]/);
  assert.equal(dbWorkflow.on.workflow_call, null, "the nightly production run calls it at its own commit, with no inputs");
  assert.equal(dbWorkflow.concurrency["cancel-in-progress"], false);
  assert.deepEqual(dbWorkflow.on.pull_request.paths, [
    ".github/workflows/db-tests.yml",
    "scripts/backend-tests.mjs",
    "scripts/test-database-template.mjs",
    "scripts/check-payroll-release-gate.mjs",
    "scripts/with-test-seaweedfs.sh",
    "deploy/dev/postgres-init.sh",
    ".config/nextest.toml",
  ]);
  const job = dbWorkflow.jobs["db-tests"];
  assert.deepEqual(job.strategy.matrix.shard, [1, 2, 3, 4]);
  assert.equal(job.strategy["max-parallel"], 4);
  const compose = readFileSync(new URL("../deploy/dev/compose.e2e.yml", import.meta.url), "utf8");
  assert.equal(job.services.postgres.image, compose.match(/image: (postgres:[^\n]+)/)[1]);
  assert.equal(job.services.postgres.env.POSTGRES_USER, "console_buck_admin");
  assert.match(job.services.postgres.env.POSTGRES_DB, /_contract$/);
  const url = new URL(job.env.DATABASE_URL);
  assert.equal(url.username, job.services.postgres.env.POSTGRES_USER);
  assert.equal(url.pathname, `/${job.services.postgres.env.POSTGRES_DB}`);
  assert.equal(url.searchParams.get("options[console.sqlx_test_bootstrap]"), "buck-sqlx-superuser-v1");
  const init = job.steps.find(step => step.name === "Provision PostgreSQL test roles");
  assert.ok(init && !init.if);
  assert.match(init.run, /deploy\/dev\/postgres-init\.sh/);
  assert.ok(job.steps.indexOf(init) < job.steps.findIndex(step => step.name === "Run duration shard"));
  const run = job.steps.find((step) => step.run?.includes("scripts/backend-tests.mjs --db"));
  assert.match(run.run, /--shard.*matrix\.shard.*\/4/);
  assert.match(run.run, /--timings/);
  // The runner has no psql, so the template step reaches the server through its container.
  assert.equal(run.env.POSTGRES_CONTAINER, "${{ job.services.postgres.id }}");
  assert.equal(dbWorkflow.jobs["db-test-timings"].needs, "db-tests");
  assert.equal(dbWorkflow.jobs["db-test-timings"].if, "${{ always() && needs.db-tests.result != 'cancelled' }}");
  const steps = dbWorkflow.jobs["db-test-timings"].steps;
  const timings = steps.find(step => step.with?.name === "db-test-timings");
  assert.equal(timings.if, `\${{ !cancelled() && hashFiles('${timings.with.path}') != '' }}`);
  assert.deepEqual(dbWorkflow.permissions, {});
  const results = job.steps.find(step => step.with?.name === "db-test-results-${{ matrix.shard }}");
  assert.equal(results.if, "${{ !cancelled() }}");
  assert.equal(results.with["if-no-files-found"], "error");
  for (const workflowJob of Object.values(dbWorkflow.jobs)) for (const step of workflowJob.steps) {
    if (step.uses) assert.match(step.uses, /@[a-f0-9]{40}$|^\.\/\.github\/actions\/(?:down|up)load$/);
    assert.ok(!step["continue-on-error"]);
  }
});

test("database results upload without archiving or restoring unused Rust caches", () => {
  const workflow = yaml.load(readFileSync(new URL("../.github/workflows/db-tests.yml", import.meta.url), "utf8"));
  const steps = workflow.jobs["db-tests"].steps;
  assert.ok(!steps.some(step => step.uses?.startsWith("actions/cache")));
  assert.ok(!steps.some(step => step.id === "cache-budget"));
});

test("database failures do not call the disabled Issues service", () => {
  const workflow = yaml.load(readFileSync(new URL("../.github/workflows/db-tests.yml", import.meta.url), "utf8"));
  assert.ok(!workflow.jobs["alert-nightly"]);
  assert.ok(Object.values(workflow.jobs).every(job => !job.permissions?.issues));
});

test("database builds reclaim hosted disk before compilation and report disk even on failure", () => {
  const jobs = yaml.load(readFileSync(new URL("../.github/workflows/db-tests.yml", import.meta.url), "utf8")).jobs;
  const build = jobs["db-test-build"], job = jobs["db-tests"];
  const cleanup = build.steps.find(step => step.name === "Reclaim runner disk");
  assert.ok(cleanup && !cleanup.if, "every database build must reclaim disk");
  assert.ok(build.steps.indexOf(cleanup) < build.steps.findIndex(step => step.name === "Build and archive the test binaries"));
  // Shards hold both downloaded archives and an extracted variant.
  const shardCleanup = job.steps.find(step => step.name === "Reclaim runner disk");
  assert.ok(shardCleanup && !shardCleanup.if, "every database shard must reclaim disk");
  assert.ok(job.steps.indexOf(shardCleanup) < job.steps.findIndex(step => step.with?.pattern === "db-test-binaries-*-${{ matrix.shard }}"));
  assert.equal(build.env.CARGO_PROFILE_DEV_DEBUG, "0");
  assert.equal(build.env.CARGO_PROFILE_TEST_DEBUG, "0");
  const runIndex = job.steps.findIndex(step => step.name === "Run duration shard");
  const report = job.steps.find(step => step.name === "Report disk after database tests");
  assert.ok(report && job.steps.indexOf(report) > runIndex);
  assert.equal(report.if, "${{ !cancelled() }}");
  const root = mkdtempSync(path.join(tmpdir(), "database-disk-"));
  try {
    for (const [name, script] of Object.entries({
      df: `require('node:fs').appendFileSync(process.env.CALLS, 'df\\n'); console.log('available disk');`,
      sudo: `require('node:fs').appendFileSync(process.env.CALLS, JSON.stringify(process.argv.slice(2)) + '\\n'); process.exit(Number(process.env.CLEANUP_STATUS));`,
    })) writeFileSync(path.join(root, name), `#!${process.execPath}\n${script}\n`, { mode: 0o755 });
    for (const [status, step] of [[0, cleanup], [73, cleanup], [0, shardCleanup], [73, shardCleanup]]) {
      const calls = path.join(root, `calls-${status}-${step === cleanup ? "build" : "shard"}`);
      const result = spawnSync("bash", ["-e", "-o", "pipefail", "-c", step.run], { encoding: "utf8", env: {
        ...process.env, PATH: `${root}:${process.env.PATH}`, CALLS: calls, CLEANUP_STATUS: String(status), GITHUB_WORKSPACE: root,
      } });
      assert.equal(result.status, status, result.stdout + result.stderr);
      const events = readFileSync(calls, "utf8").trim().split("\n");
      assert.equal(events[0], "df", "measure disk before deleting anything");
      assert.deepEqual(JSON.parse(events[1]), ["rm", "-rf", "--", "/usr/share/dotnet", "/usr/share/swift", "/opt/hostedtoolcache/CodeQL"]);
      assert.deepEqual(events.slice(2), status ? [] : ["df"]);
      assert.equal(result.stdout.match(/available disk/g)?.length, status ? 1 : 2);
    }
    const result = spawnSync("bash", ["-e", "-o", "pipefail", "-c", report.run], { encoding: "utf8", env: {
      ...process.env, PATH: `${root}:${process.env.PATH}`, CALLS: path.join(root, "report-calls"), GITHUB_WORKSPACE: root,
    } });
    assert.equal(result.status, 0, result.stderr);
    assert.match(result.stdout, /available disk/);
  } finally { rmSync(root, { recursive: true, force: true }); }
});

test("database wall-clock budgets reserve every test slot without excluding cases", () => {
  const config = readFileSync(new URL("../.config/nextest.toml", import.meta.url), "utf8");
  const overrides = [...config.matchAll(/\[\[profile\.ci\.overrides\]\]\s*\nfilter = '([^']+)'\s*\nthreads-required = "([^"]+)"/g)];
  const budget = overrides.find(([, filter]) => filter === "test(/budget/)");
  assert.ok(budget, "database budget tests need exclusive execution");
  assert.equal(budget[2], "num-test-threads");
});

test("cluster-wide role mutators and console_app migrations share exclusive execution", () => {
  const config = readFileSync(new URL("../.config/nextest.toml", import.meta.url), "utf8");
  const group = config.split("[[profile.default.overrides]]")[1].split("[profile.ci]")[0];
  assert.match(group, /test-group = 'cluster-global'/);
  assert.match(group, /threads-required = "num-test-threads"/);
  for (const name of [
    "binary(owner_only_acl_postgres18)", "test(=corrects_stored_phones_and_preserves_revision_history)",
    "test(=baseline_upgrade_preserves_keys_and_denies_unknown_codec)",
    "leave_migration_expand_contract", "key_revision_migration_upgrade",
    "attendance_console_migration_contract", "apalis_adapter", "apalis_schema_contract",
    "apalis_runtime_release", "group_of_one_expand_contract",
    "migrated_canonical_tables_have_only_expected_writers",
    "definitions_migrated_by_console_app_are_read_only_for_runtime",
    "placement_migrations_run_as_console_app", "console_app_may_set_its_own_lock_timeout_default",
    "status_worker_age_is_queue_scoped_read_only_and_missing_is_unknown",
    "status_public_evidence_answers_aggregate_age_only_beside_tenant_data",
    "serving_pool_rejects_overrides_and_restores_role_defaults_after_release",
  ]) assert.ok(group.includes(name), `${name} must share the exclusive role group`);
  assert.match(config, /\[test-groups\.cluster-global\]\s+max-threads = 1/);
});

test("no test outside the exclusive group signs in with the password of console_app", () => {
  // The suites in the group change that password for the whole server; whoever signs in with it beside them is refused by chance.
  const found = spawnSync("git", ["grep", "-l", "CONSOLE_APALIS_OWNER_DATABASE_URL", "--", "backend/*.rs"], { cwd: fileURLToPath(new URL("..", import.meta.url)), encoding: "utf8" });
  const config = readFileSync(new URL("../.config/nextest.toml", import.meta.url), "utf8");
  const group = config.split("[[profile.default.overrides]]")[1].split("[profile.ci]")[0];
  const files = found.stdout.split("\n").filter(Boolean);
  assert.ok(files.length, "the search no longer finds the suites it is for");
  assert.deepEqual(files.filter(file => !group.includes(`binary(${file.match(/\/tests\/([^/.]+)\.rs$/)?.[1]})`)), []);
});

// Whoever migrates as console_app changes that role too; the job queue's own setup does not. A role with a name of its own is nobody else's.
const changesRole = source => source.includes("sqlx") && (/\b(?:ALTER|DROP) ROLE (?:console_|%I)|\b(?:GRANT|REVOKE) console_\w+ (?:TO|FROM)\b/.test(source)
  || (source.includes("SET SESSION AUTHORIZATION console_app") && /migrator|sqlx::migrate|migrations\//i.test(source)));
// shortcut: one test named in the group covers its file, look at each function once a file has a second such test.
const runsAlone = (group, file, source) => group.includes(`binary(${file.match(/\/tests\/([^/.]+)/)?.[1]})`)
  || [...source.matchAll(/\bfn (\w+)/g)].some(([, name]) => group.includes(`test(=${name})`) || group.includes(`test(/${name}$/)`));

test("no test changes a role of the server outside the exclusive group, also in a run by hand", () => {
  // Nextest looks for its settings beside the workspace; without them there is no group, and no word about it.
  const config = readFileSync(new URL("../backend/.config/nextest.toml", import.meta.url), "utf8");
  assert.equal(config, readFileSync(new URL("../.config/nextest.toml", import.meta.url), "utf8"));
  const group = config.split("[[profile.default.overrides]]")[1].split("[profile.ci]")[0];
  const root = fileURLToPath(new URL("..", import.meta.url));
  const files = spawnSync("git", ["ls-files", "-z", "backend/*.rs"], { cwd: root, encoding: "utf8" }).stdout.split("\0").filter(Boolean)
    .map(file => [file, readFileSync(path.join(root, file), "utf8")]).filter(([, source]) => changesRole(source));
  assert.ok(files.length >= 10, "the search no longer finds the tests it is for");
  assert.deepEqual(files.filter(([file, source]) => !runsAlone(group, file, source)).map(([file]) => file), []);
});

test("a test that changes a role runs alone only by its own whole name", () => {
  // The words of a comment and parts of other names are no names of tests.
  const group = "filter = 'binary(role_suite) + test(=changes_a_role) + test(/ends_a_role$/)'\n# Roles are cluster-wide; migrations must run alone.";
  const alone = (name, file = "backend/app/tests/other.rs") => runsAlone(group, file, `async fn ${name}(pool: PgPool) {}`);
  assert.deepEqual(["changes_a_role", "ends_a_role", "run", "role", "changes", "a_role"].map(name => alone(name)), [true, true, false, false, false, false]);
  assert.equal(alone("run", "backend/app/tests/role_suite.rs"), true);
  const asApp = 'use sqlx::PgPool; "SET SESSION AUTHORIZATION console_app"; ';
  assert.deepEqual([asApp, `${asApp}include_str!("../migrations/1_roles.sql")`, `${asApp}MIGRATOR.run()`].map(changesRole), [false, true, true]);
});

test("PostgreSQL provisioning exports matching random fixture credentials and refuses initialization failures", () => {
  const job = yaml.load(readFileSync(new URL("../.github/workflows/db-tests.yml", import.meta.url), "utf8")).jobs["db-tests"];
  const init = job.steps.find(step => step.name === "Provision PostgreSQL test roles");
  assert.ok(init);
  const root = mkdtempSync(path.join(tmpdir(), "postgres-provision-"));
  try {
    writeFileSync(path.join(root, "docker"), `#!${process.execPath}
const fs = require('node:fs');
fs.appendFileSync(process.env.CALLS, JSON.stringify({ args: process.argv.slice(2), input: fs.readFileSync(0, 'utf8'), env: process.env }) + '\\n');
process.exit(Number(process.env.DOCKER_STATUS ?? 0));
`, { mode: 0o755 });
    const passwords = [];
    for (const status of [0, 0, 1]) {
      const output = path.join(root, `env-${passwords.length}-${status}`), calls = path.join(root, `calls-${passwords.length}-${status}`);
      const result = spawnSync("bash", ["-e", "-o", "pipefail", "-c", init.run], { encoding: "utf8", env: {
        ...process.env, PATH: `${root}:${process.env.PATH}`, DATABASE_URL: job.env.DATABASE_URL,
        POSTGRES_CONTAINER: "fixture-postgres", GITHUB_ENV: output, CALLS: calls, DOCKER_STATUS: String(status),
      } });
      const invocations = readFileSync(calls, "utf8").trim().split("\n").map(line => JSON.parse(line));
      if (status) {
        assert.notEqual(result.status, 0);
        assert.equal(invocations.length, 1);
        assert.ok(!existsSync(output));
        continue;
      }
      assert.equal(result.status, 0, result.stdout + result.stderr);
      assert.equal(invocations.length, 2);
      const fixtures = Object.fromEntries(readFileSync(output, "utf8").trim().split("\n").map(line => {
        const index = line.indexOf("="); return [line.slice(0, index), line.slice(index + 1)];
      }));
      assert.equal(Object.keys(fixtures).length, 6);
      const admin = new URL(fixtures.DATABASE_URL), owner = new URL(fixtures.CONSOLE_APALIS_OWNER_DATABASE_URL), runtime = new URL(fixtures.CONSOLE_APALIS_RUNTIME_DATABASE_URL);
      assert.equal(fixtures.CONSOLE_APALIS_ADMIN_DATABASE_URL, admin.href);
      assert.equal(admin.search, new URL(job.env.DATABASE_URL).search);
      assert.equal(owner.username, "console_app");
      assert.equal(runtime.username, "console_rt");
      assert.equal(owner.password, invocations[0].env.CONSOLE_APP_POSTGRES_PASSWORD);
      assert.equal(runtime.password, invocations[0].env.CONSOLE_RT_POSTGRES_PASSWORD);
      assert.equal(runtime.password, fixtures.CONSOLE_TEST_RUNTIME_PASSWORD);
      assert.equal(fixtures.CONSOLE_TEST_FORCE_PASSWORD, invocations[0].env.CONSOLE_PLATFORM_FORCE_COMMAND_POSTGRES_PASSWORD);
      assert.equal(owner.search, ""); assert.equal(runtime.search, "");
      assert.equal(owner.pathname, admin.pathname); assert.equal(runtime.pathname, admin.pathname);
      const keys = [...invocations[0].input.matchAll(/"\$(CONSOLE_\w+_PASSWORD)"/g)].map(match => match[1]);
      assert.equal(keys.length, 5);
      for (const key of ["POSTGRES_PASSWORD", ...keys]) {
        assert.ok(invocations[0].args.includes(key), key);
        assert.match(invocations[0].env[key], /^[a-f0-9]{48}$/);
        assert.ok(result.stdout.includes(`::add-mask::${invocations[0].env[key]}`));
      }
      assert.equal(new Set([admin.password, ...keys.map(key => invocations[0].env[key])]).size, 6);
      assert.equal(admin.password, invocations[0].env.POSTGRES_PASSWORD);
      assert.ok(invocations[1].input.includes(admin.password));
      assert.ok(invocations[1].args.includes("ON_ERROR_STOP=1"));
      passwords.push(admin.password);
    }
    assert.notEqual(passwords[0], passwords[1]);
  } finally { rmSync(root, { recursive: true, force: true }); }
});

test("ephemeral database service runs on bounded tmpfs with non-durable WAL tuning and autovacuum enabled", () => {
  const workflow = yaml.load(readFileSync(new URL("../.github/workflows/db-tests.yml", import.meta.url), "utf8"));
  const job = workflow.jobs["db-tests"];
  const pg = job.services.postgres;
  assert.equal(pg.env.POSTGRES_INITDB_ARGS, "--nosync");
  assert.match(pg.options, /--tmpfs\s+\/var\/lib\/postgresql:rw,size=4g\b/);
  const init = job.steps.find(step => step.name === "Provision PostgreSQL test roles");
  for (const setting of [
    "ALTER SYSTEM SET fsync = 'off';",
    "ALTER SYSTEM SET synchronous_commit = 'off';",
    "ALTER SYSTEM SET full_page_writes = 'off';",
    "ALTER SYSTEM SET max_wal_size = '1GB';",
    "ALTER SYSTEM SET checkpoint_timeout = '1h';",
    "SELECT pg_reload_conf();",
  ]) assert.ok(init.run.includes(setting), `missing Postgres tuning: ${setting}`);
  assert.doesNotMatch(init.run, /autovacuum\s*=\s*'?(?:off|false|0)'?/i, "autovacuum must stay enabled so query planner statistics remain live");
  const report = job.steps.find(step => step.name === "Report disk after database tests");
  assert.equal(report.env?.POSTGRES_CONTAINER, "${{ job.services.postgres.id }}");
  assert.match(report.run, /df -h \/var\/lib\/postgresql/);
});

test("timing artifacts come only from this workflow's own dev push and nightly runs, whatever their outcome", () => {
  const workflow = yaml.load(readFileSync(new URL("../.github/workflows/db-tests.yml", import.meta.url), "utf8"));
  const job = workflow.jobs["db-test-timing-source"];
  const step = job.steps.find(step => step.id === "timings");
  assert.equal(step.run, "node .github/ci-proof.cjs --any-conclusion db-test-timings db-tests.yml push schedule");
  assert.equal(step.env.GH_TOKEN, "${{ github.token }}");
  assert.deepEqual(job.permissions, { actions: "read", contents: "read" });
  assert.ok(job.steps.findIndex(s => s.uses?.startsWith("actions/checkout@")) < job.steps.indexOf(step));
});

test("database collection requires exactly the results directory and timings output", () => {
  const script = fileURLToPath(new URL("./backend-tests.mjs", import.meta.url));
  for (const args of [["results"], ["results", "timings.json", "junit.xml"]]) {
    const result = spawnSync(process.execPath, [script, "--collect", ...args], { encoding: "utf8" });
    assert.equal(result.status, 1, result.stdout + result.stderr);
    assert.match(result.stderr, /usage: --collect/);
  }
});

test("database reconciliation refuses a plan with zero tests", () => {
  const root = mkdtempSync(path.join(tmpdir(), "database-results-"));
  try {
    const shard = path.join(root, "db-test-results-1");
    mkdirSync(shard);
    writeFileSync(path.join(shard, "plan.json"), JSON.stringify({ version: 1, tests: [], shards: [] }));
    const output = path.join(root, "timings.json");
    const result = spawnSync(process.execPath, [
      fileURLToPath(new URL("./backend-tests.mjs", import.meta.url)), "--collect", root, output,
    ], { encoding: "utf8" });
    assert.equal(result.status, 1, result.stdout + result.stderr);
    assert.match(result.stderr, /zero database tests/);
    assert.ok(!existsSync(output));
  } finally { rmSync(root, { recursive: true, force: true }); }
});

test("database reconciliation uses any available shard plan and refuses incomplete or conflicting evidence", () => {
  const root = mkdtempSync(path.join(tmpdir(), "database-results-"));
  const ids = [["binary", "one"], ["binary", "two"]];
  const plan = backendTests.planDatabaseTests(ids, {}, 2);
  const workflow = yaml.load(readFileSync(new URL("../.github/workflows/db-tests.yml", import.meta.url), "utf8"));
  const collect = workflow.jobs["db-test-timings"].steps.find(step => step.run?.includes("--collect"));
  const run = () => spawnSync("bash", ["-e", "-o", "pipefail", "-c", collect.run], { cwd: root, encoding: "utf8" });
  try {
    mkdirSync(path.join(root, "scripts"));
    for (const name of ["backend-tests.mjs", "test-database-template.mjs", "backend-measurements.mjs", "check-executed-tests-cfg.mjs"])
      writeFileSync(path.join(root, "scripts", name), readFileSync(new URL(name, import.meta.url)));
    const results = path.join(root, ".cache/db-test-results");
    for (const shard of [1, 2]) {
      mkdirSync(path.join(results, `db-test-results-${shard}`), { recursive: true });
      writeFileSync(path.join(results, `db-test-results-${shard}/junit-featured.xml`), junit([ids[shard - 1]]));
    }
    const planFile = path.join(results, "db-test-results-2/plan.json");
    writeFileSync(planFile, JSON.stringify(plan));
    let result = run();
    assert.equal(result.status, 0, result.stdout + result.stderr);
    assert.match(result.stdout, /2 run, 2 passed, 0 failed/);
    const output = path.join(root, ".cache/db-test-timings/timings.json");
    assert.equal(Object.keys(JSON.parse(readFileSync(output)).tests).length, 2);
    rmSync(output);
    const firstReport = path.join(results, "db-test-results-1/junit-featured.xml");
    rmSync(firstReport);
    result = run();
    assert.notEqual(result.status, 0);
    assert.match(result.stderr, /identities differ/);
    assert.ok(!existsSync(output));
    writeFileSync(firstReport, junit([ids[0]], "<failure/>", 1));
    result = run();
    assert.equal(result.status, 1, result.stdout + result.stderr);
    assert.match(result.stdout, /2 run, 1 passed, 1 failed/);
    assert.deepEqual(Object.keys(JSON.parse(readFileSync(output)).tests), ids.map(id => JSON.stringify(id)));
    rmSync(output);
    writeFileSync(firstReport, junit([ids[0]]));
    const firstPlan = path.join(results, "db-test-results-1/plan.json");
    writeFileSync(firstPlan, JSON.stringify({ ...plan, tests: [...ids].reverse(), shards: [...plan.shards].reverse() }));
    result = run();
    assert.equal(result.status, 0, result.stdout + result.stderr);
    rmSync(output);
    writeFileSync(firstPlan, JSON.stringify({ ...plan, tests: [...ids, ["binary", "unplanned"]] }));
    result = run();
    assert.notEqual(result.status, 0);
    assert.match(result.stderr, /shard plans differ/);
    assert.ok(!existsSync(output));
    rmSync(firstPlan);
    rmSync(planFile);
    result = run();
    assert.notEqual(result.status, 0);
    assert.match(result.stderr, /no database shard plan/);
    assert.ok(!existsSync(output));
    rmSync(firstReport);
    rmSync(path.join(results, "db-test-results-2/junit-featured.xml"));
    writeFileSync(planFile, JSON.stringify(plan));
    result = run();
    assert.notEqual(result.status, 0);
    assert.match(result.stderr, /identities differ/);
    assert.ok(!existsSync(output));
  } finally { rmSync(root, { recursive: true, force: true }); }
});

test("backend tests inherit hardening, pinned tooling, JUnit artifacts and blocking ci-ok wiring", () => {
  const job = workflow.jobs["backend-tests"];
  assert.ok(job, "backend checks and tests must execute in CI");
  assert.deepEqual(job.permissions, { contents: "read" });
  assert.equal(job.env.SQLX_OFFLINE, "true");
  assert.match(job.env.CARGO_NEXTEST_VERSION, /^\d+\.\d+\.\d+$/);
  assert.ok(!job["continue-on-error"]);
  assert.ok(job.steps[0].uses.startsWith("step-security/harden-runner@"));
  for (const step of job.steps) {
    if (step.uses) assert.match(step.uses, /@[a-f0-9]{40}$|^\.\/\.github\/actions\/(?:down|up)load$/);
    const cacheMaintenance = step.name === "Collect Rust cache changes" || step.with?.name?.startsWith("rust-cache-") === true;
    assert.equal(step["continue-on-error"] ?? false, cacheMaintenance);
  }
  const run = job.steps.find((s) => s.run === "node scripts/backend-tests.mjs");
  assert.ok(run && !run.if);
  assert.equal(run["working-directory"], ".");
  const check = JSON.parse(readFileSync(new URL("../package.json", import.meta.url), "utf8")).scripts["check:static"];
  assert.match(check, /node --test[^&]*scripts\/backend-tests\.test\.mjs/);
  const install = job.steps.find((s) => s.name === "Install pinned Rust test runner");
  assert.ok(install.run.includes("releases/download/cargo-nextest-${CARGO_NEXTEST_VERSION}/"));
  assert.match(install.run, /[a-f0-9]{64}.*sha256sum -c -/);
  const artifact = job.steps.find((s) => s.uses === "./.github/actions/upload" && s.with?.name === "backend-test-results-${{ matrix.shard }}");
  assert.equal(artifact.if, "${{ !cancelled() }}");
  assert.equal(artifact.with["if-no-files-found"], "error");
  assert.ok(workflow.jobs["ci-ok"].needs.includes("backend-tests"));
});

for (const mode of ["pass", "compile-error"]) test(`cold-cache discovery: ${mode} builds targets or exposes Cargo stderr`, () => {
  const root = mkdtempSync(path.join(tmpdir(), "backend-cold-"));
  try {
    mkdirSync(path.join(root, "bin"));
    mkdirSync(path.join(root, "member"));
    writeFileSync(path.join(root, "member/lib.rs"), "#[test] fn ordinary() {}\n");
    const metadata = { workspace_root: root, workspace_members: ["example"], packages: [{
      id: "example", manifest_path: path.join(root, "member/Cargo.toml"), targets: [
        { name: "ordinary", kind: ["test"] }, { name: "optional", kind: ["test"], "required-features": ["full"] },
      ],
    }, { id: "external", manifest_path: path.join(root, "absent/Cargo.toml"), targets: [] }], resolve: { nodes: [{ id: "example", features: [] }] } };
    mkdirSync(path.join(root, "external"));
    writeFileSync(path.join(root, "external/lib.rs"), '#[ignore]\n#[test] fn third_party() {}');
    metadata.packages[1].manifest_path = path.join(root, "external/Cargo.toml");
    writeFileSync(path.join(root, "metadata.json"), JSON.stringify(metadata));
    writeFileSync(path.join(root, "list.json"), JSON.stringify(listing(suite(["ordinary"]))));
    writeFileSync(path.join(root, "result.xml"), junit([["example::mixed", "ordinary"]]));
    writeFileSync(path.join(root, "bin/cargo"), `#!${process.execPath}
const fs = require('node:fs'), path = require('node:path');
const root = process.env.FIXTURE_ROOT, args = process.argv.slice(2);
if (args[0] === 'metadata') {
  if (args.includes('--no-deps') && process.env.MODE === 'pass') process.exit(91);
  process.stdout.write(fs.readFileSync(path.join(root, 'metadata.json')));
} else if (args[1] === 'list') {
  if (args.includes('--no-run') || args.includes('--no-build') || args.includes('optional')) process.exit(92);
  if (process.env.MODE === 'compile-error') { process.stderr.write('error: test binary compilation failed\\n'); process.exit(101); }
  fs.writeFileSync(path.join(root, 'built'), 'binary');
  process.stdout.write(fs.readFileSync(path.join(root, 'list.json')));
} else {
  if (!fs.existsSync(path.join(root, 'built'))) process.exit(93);
  fs.copyFileSync(path.join(root, 'result.xml'), path.join(root, 'target/nextest/ci/junit.xml'));
}
`, { mode: 0o755 });
    const result = spawnSync(process.execPath, [new URL("./backend-tests.mjs", import.meta.url).pathname], {
      encoding: "utf8", env: { ...process.env, PATH: `${root}/bin`, FIXTURE_ROOT: root, MODE: mode, NEXTEST_SHARD: "1", NEXTEST_SHARDS: "1" },
    });
    assert.equal(result.status, mode === "pass" ? 0 : 1, result.stdout + result.stderr);
    if (mode === "compile-error") {
      assert.match(result.stderr, /error: test binary compilation failed/);
      assert.match(result.stderr, /cargo nextest list failed \(101\)/);
    }
  } finally { rmSync(root, { recursive: true, force: true }); }
});

test("Cargo diagnostics reach the job log before discovery exits", async () => {
  const root = mkdtempSync(path.join(tmpdir(), "backend-stderr-"));
  try {
    writeFileSync(path.join(root, "cargo"), `#!${process.execPath}
const fs = require('node:fs'), path = require('node:path');
process.stderr.write('compiling test binaries\\n');
setInterval(() => { if (fs.existsSync(path.join(process.env.FIXTURE_ROOT, 'ack'))) process.exit(101); }, 10);
setTimeout(() => process.exit(94), 3000);
`, { mode: 0o755 });
    const child = spawn(process.execPath, [new URL("./backend-tests.mjs", import.meta.url).pathname], {
      env: { ...process.env, PATH: root, FIXTURE_ROOT: root }, stdio: ["ignore", "ignore", "pipe"],
    });
    let stderr = "";
    child.stderr.on("data", chunk => {
      stderr += chunk;
      if (stderr.includes("compiling test binaries")) writeFileSync(path.join(root, "ack"), "");
    });
    const status = await new Promise((resolve, reject) => { child.on("error", reject); child.on("close", resolve); });
    assert.equal(status, 1, stderr);
    assert.match(stderr, /cargo metadata --locked failed \(101\)/);
  } finally { rmSync(root, { recursive: true, force: true }); }
});

test("pruneTargetExecutables removes extensionless binaries while keeping library artifacts and directories", () => {
  const root = mkdtempSync(path.join(tmpdir(), "prune-deps-"));
  try {
    assert.equal(backendTests.pruneTargetExecutables(undefined), 0);
    assert.equal(backendTests.pruneTargetExecutables(root), 0);
    const depsDir = path.join(root, "debug", "deps");
    mkdirSync(path.join(depsDir, ".fingerprint"), { recursive: true });
    mkdirSync(path.join(depsDir, "build"), { recursive: true });
    mkdirSync(path.join(depsDir, "extensionless_dir"), { recursive: true });
    const keepFiles = ["libfoo-1234.rlib", "libfoo-1234.rmeta", "libfoo-1234.so", "libfoo-1234.dylib", "foo-1234.d", "libfoo.a", "foo.o", ".cargo-lock"];
    for (const file of keepFiles) writeFileSync(path.join(depsDir, file), "keep");
    writeFileSync(path.join(depsDir, ".fingerprint", "marker"), "keep");
    writeFileSync(path.join(depsDir, "foo_test-0123456789abcdef"), "elf-binary");
    writeFileSync(path.join(depsDir, "bar_test-fedcba9876543210"), "elf-binary");
    assert.equal(backendTests.pruneTargetExecutables(root), 2);
    for (const file of keepFiles) assert.ok(existsSync(path.join(depsDir, file)), `expected ${file} preserved`);
    assert.ok(existsSync(path.join(depsDir, ".fingerprint", "marker")));
    assert.ok(existsSync(path.join(depsDir, "build")));
    assert.ok(existsSync(path.join(depsDir, "extensionless_dir")));
    assert.ok(!existsSync(path.join(depsDir, "foo_test-0123456789abcdef")));
    assert.ok(!existsSync(path.join(depsDir, "bar_test-fedcba9876543210")));
  } finally { rmSync(root, { recursive: true, force: true }); }
});

test("--db lists default before featured and prunes extensionless executables between builds", () => {
  const root = mkdtempSync(path.join(tmpdir(), "backend-db-prune-"));
  try {
    mkdirSync(path.join(root, "bin"));
    const targetDir = path.join(root, "target");
    const depsDir = path.join(targetDir, "debug", "deps");
    mkdirSync(path.join(depsDir, ".fingerprint"), { recursive: true });
    writeFileSync(path.join(depsDir, "libapp.rlib"), "rlib");
    writeFileSync(path.join(depsDir, "libapp.rmeta"), "rmeta");
    writeFileSync(path.join(depsDir, "app.d"), "dep");
    writeFileSync(path.join(depsDir, ".fingerprint", "pkg"), "fp");

    writeFileSync(
      path.join(root, "lib.rs"),
      '#[test] fn ordinary() {}\n#[sqlx::test] async fn database(pool: PgPool) {}\n#[cfg(not(feature = "test-postgres"))] #[sqlx::test] async fn default_database() {}\n#[cfg(feature = "test-postgres")] #[sqlx::test] async fn feature_database() {}',
    );
    const defaultSuite = suite(["ordinary", "database", "default_database"]);
    const featuredSuite = suite(["ordinary", "database", "feature_database"]);
    writeFileSync(path.join(root, "metadata.json"), JSON.stringify({
      workspace_root: root,
      target_directory: targetDir,
      workspace_members: ["example"],
      packages: [{ id: "example", name: "example", manifest_path: path.join(root, "Cargo.toml"), targets: [{ name: "db", kind: ["test"] }] }],
    }));
    writeFileSync(path.join(root, "list-default.json"), JSON.stringify(listing(defaultSuite)));
    writeFileSync(path.join(root, "list-featured.json"), JSON.stringify(listing(featuredSuite)));
    writeFileSync(path.join(root, "result-default.xml"), junit([["example::mixed", "default_database"]]));
    writeFileSync(path.join(root, "result-featured.xml"), junit([["example::mixed", "database"], ["example::mixed", "feature_database"]]));

    writeFileSync(path.join(root, "bin", "cargo"), `#!${process.execPath}
const fs = require('node:fs'), path = require('node:path');
const root = process.env.FIXTURE_ROOT, depsDir = path.join(root, 'target', 'debug', 'deps'), args = process.argv.slice(2);
const log = (entry) => fs.appendFileSync(path.join(root, 'events.log'), JSON.stringify(entry) + '\\n');
if (args[0] === 'metadata') {
  const metadata = JSON.parse(fs.readFileSync(path.join(root, 'metadata.json')));
  metadata.resolve = { nodes: [{ id: 'example', features: args.includes('--features') ? ['full'] : [] }] };
  process.stdout.write(JSON.stringify(metadata));
} else if (args[1] === 'list') {
  const isFeatured = args.includes('--features');
  log({
    step: isFeatured ? 'list:featured' : 'list:default',
    hasDefaultBin: fs.existsSync(path.join(depsDir, 'default_bin-0123456789abcdef')),
    hasRlib: fs.existsSync(path.join(depsDir, 'libapp.rlib')),
    hasRmeta: fs.existsSync(path.join(depsDir, 'libapp.rmeta')),
    hasDep: fs.existsSync(path.join(depsDir, 'app.d')),
    hasFingerprint: fs.existsSync(path.join(depsDir, '.fingerprint', 'pkg')),
  });
  fs.writeFileSync(path.join(depsDir, isFeatured ? 'featured_bin-fedcba9876543210' : 'default_bin-0123456789abcdef'), 'exe');
  process.stdout.write(fs.readFileSync(path.join(root, isFeatured ? 'list-featured.json' : 'list-default.json')));
} else if (args[1] === 'run') {
  const isFeatured = args.includes('--features');
  log({
    step: isFeatured ? 'run:featured' : 'run:default',
    hasFeaturedBin: fs.existsSync(path.join(depsDir, 'featured_bin-fedcba9876543210')),
    hasRlib: fs.existsSync(path.join(depsDir, 'libapp.rlib')),
    hasRmeta: fs.existsSync(path.join(depsDir, 'libapp.rmeta')),
    hasDep: fs.existsSync(path.join(depsDir, 'app.d')),
    hasFingerprint: fs.existsSync(path.join(depsDir, '.fingerprint', 'pkg')),
  });
  if (!isFeatured) fs.writeFileSync(path.join(depsDir, 'default_rerun-1111222233334444'), 'exe');
  fs.copyFileSync(path.join(root, isFeatured ? 'result-featured.xml' : 'result-default.xml'), path.join(root, 'target/nextest/ci/junit.xml'));
}
`, { mode: 0o755 });

    const result = spawnSync(process.execPath, [new URL("./backend-tests.mjs", import.meta.url).pathname, "--db", "--shard", "1/1"], {
      encoding: "utf8",
      env: { ...process.env, PATH: `${root}/bin`, FIXTURE_ROOT: root, DATABASE_URL: "postgres://postgres@127.0.0.1/postgres" },
    });
    assert.equal(result.status, 0, result.stdout + result.stderr);
    const events = readFileSync(path.join(root, "events.log"), "utf8").trim().split("\n").map(line => JSON.parse(line));
    assert.deepEqual(events.map(e => e.step), ["list:default", "list:featured", "run:featured", "run:default"]);
    assert.equal(events[1].hasDefaultBin, false, "default executables must be pruned before featured listing");
    assert.equal(events[2].hasFeaturedBin, true, "featured executables must remain for featured run");
    assert.equal(events[3].hasFeaturedBin, false, "featured executables must be pruned before default run");
    for (const event of events) {
      assert.ok(event.hasRlib && event.hasRmeta && event.hasDep && event.hasFingerprint);
    }
    assert.ok(!existsSync(path.join(depsDir, "default_rerun-1111222233334444")), "executables must be pruned after runs finish");
    assert.ok(existsSync(path.join(depsDir, "libapp.rlib")));
    assert.ok(existsSync(path.join(depsDir, "libapp.rmeta")));
    assert.ok(existsSync(path.join(depsDir, "app.d")));
    assert.ok(existsSync(path.join(depsDir, ".fingerprint", "pkg")));

    writeFileSync(path.join(depsDir, "non_db_test-9999888877776666"), "exe");
    writeFileSync(path.join(root, "result-featured.xml"), junit([["example::mixed", "ordinary"]]));
    const nonDb = spawnSync(process.execPath, [new URL("./backend-tests.mjs", import.meta.url).pathname], {
      encoding: "utf8",
      env: { ...process.env, PATH: `${root}/bin`, FIXTURE_ROOT: root },
    });
    assert.equal(nonDb.status, 0, nonDb.stdout + nonDb.stderr);
    assert.ok(!existsSync(path.join(depsDir, "non_db_test-9999888877776666")), "non-database runs must prune extensionless executables before cache collection");
    assert.ok(existsSync(path.join(depsDir, "libapp.rlib")));
  } finally { rmSync(root, { recursive: true, force: true }); }
});

test("only a file that asks for the lack of a feature can hold a test of the default variant alone", () => {
  const one = (gate, name) => `${gate}\n#[sqlx::test] async fn ${name}() {}`;
  assert.deepEqual([...backendTests.databaseTestsWithoutFeature([
    one("", "both"), one('#[cfg(feature = "full")]', "featured"), one('#![cfg(not(feature = "full"))]', "whole_file"),
    one('#[cfg(all(test, not(any(feature = "full", feature = "mvp"))))]', "one_test"),
  ])], ["whole_file", "one_test"]);
});

test("archive filters and execution agree on both variants and every selected identity", () => {
  const database = Array.from({length: 12}, (_, i) => [`pkg::${i}`, "db"]);
  const selected = [["pkg::extra", "feature"], ["pkg::0", "ordinary"]];
  const defaults = database.map(([binary]) => [binary, "fallback"]);
  const times = {tests: {'["pkg::0","db"]': 40}};
  const primary = {database, selected}, fallback = {database: [...defaults, ...database]};
  const plan = backendTests.archivePlan(primary, fallback, [...database, selected[0]], defaults, times, 4);
  for (const [variant, listing] of [["featured", primary], ["default", fallback]]) {
    const groups = backendTests.archiveGroups(listing, variant, times, 4);
    assert.equal(groups.flat().length, new Set(groups.flat()).size);
    for (const [i, shard] of plan.shards.entries()) for (const [binary, name] of shard.tests) {
      if ((name === "fallback") === (variant === "default")) assert.ok(groups[i].includes(binary));
    }
  }
  assert.deepEqual(plan.shards.flatMap(s => s.tests).sort(), [...database, selected[0], ...defaults].sort());
  assert.deepEqual(backendTests.archiveGroups(fallback, "default", times, 4).map(group => group.length), [12, 0, 0, 0]);
  assert.throws(() => backendTests.archivePlan(primary, {database: defaults.slice(1)}, database, defaults, times, 4), /pkg::0 fallback is in no packed test binary/);
  const uploads = dbWorkflow.jobs["db-test-build"].steps.filter(step => step.with?.name?.startsWith("db-test-binaries-"));
  assert.deepEqual(uploads.map(step => step.with.name.at(-1)), ["1", "2", "3", "4"]);
});

test("a target is left to the database job only when every test it can reach needs a database", () => {
  const db = "#[sqlx::test(migrator = \"M\")]\nasync fn stored() {}\n", plain = "#[test]\nfn pure() {}\n";
  const only = (files) => databaseOnly("/t/api.rs", (path) => files[path]);
  assert.equal(only({ "/t/api.rs": `#![cfg(feature = "test-postgres")]\n// #[test] in a comment\n${db}` }), true);
  assert.equal(only({ "/t/api.rs": db + plain }), false);
  assert.equal(only({ "/t/api.rs": "fn helper() {}" }), false, "a target without a test is built and lists none");
  for (const attribute of ["#[tokio::test(flavor = \"multi_thread\")]", "#[test_case(1)]", "#[rstest]", "#[cfg(test)]"]) {
    assert.equal(only({ "/t/api.rs": `${db}${attribute}\nfn other() {}` }), false, attribute);
  }
  assert.equal(only({ "/t/api.rs": `${db}include!("shared.rs");` }), false);
  // A module lies beside the target, in a directory of its name, or where its path says; one that is not found keeps the target.
  for (const [root, file] of [["mod support;", "/t/support.rs"], ["mod support;", "/t/support/mod.rs"], ["#[path = \"../s/x.rs\"]\npub(crate) mod support;", "/s/x.rs"]]) {
    assert.equal(only({ "/t/api.rs": db + root, [file]: "pub fn seed() {}" }), true, file);
    assert.equal(only({ "/t/api.rs": db + root, [file]: plain }), false, file);
    assert.equal(only({ "/t/api.rs": db + root }), false, `${file} missing`);
  }
  // A path that is not read as one keeps the target, also where a harmless file lies in the usual place.
  for (const path of ['#[cfg_attr(unix, path = "../s/x.rs")]', '#[path = r"../s/x.rs"]', '#[cfg(unix)]\n#[path = "../s/x.rs"]\nmod support;\n#[cfg(windows)]\n#[path = "../s/y.rs"]']) {
    assert.equal(only({ "/t/api.rs": `${db}${path}\nmod support;`, "/t/support.rs": "", "/s/x.rs": plain, "/s/y.rs": "" }), false, path);
  }
  assert.equal(only({ "/t/api.rs": `${db}mod r#type;`, "/t/type.rs": plain }), false, "a raw name");
  assert.equal(only({ "/t/api.rs": `${db}#[path = "../s/x.rs"]\nmod r#type;`, "/s/x.rs": "pub fn seed() {}" }), true, "a raw name with a path");
  assert.equal(only({ "/t/api.rs": "mod cases;", "/t/cases.rs": "mod one;", "/t/cases/one.rs": db }), true);
  assert.equal(only({ "/t/api.rs": `${db}mod cases;`, "/t/cases.rs": "mod one;", "/t/cases/one.rs": plain }), false);
});

test("the unit test shards build a name as long as one of its targets holds an ordinary test", () => {
  const files = { "/a/api.rs": "#[sqlx::test]\nasync fn a() {}", "/a/same.rs": "#[sqlx::test]\nasync fn b() {}", "/b/same.rs": "#[test]\nfn c() {}" };
  const target = (src_path) => ({ name: src_path.slice(3, -3), kind: ["test"], src_path });
  const metadata = { workspace_members: ["a", "b"], packages: [
    { id: "a", targets: [target("/a/api.rs"), target("/a/same.rs"), { name: "a", kind: ["lib"], src_path: "/a/lib.rs" }] },
    { id: "b", targets: [target("/b/same.rs")] },
    { id: "external", targets: [target("/c/other.rs")] },
  ] };
  assert.deepEqual([...databaseOnlyTargets(metadata, (path) => files[path])], ["api"]);
});
