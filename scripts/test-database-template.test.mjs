// SPDX-License-Identifier: LicenseRef-Proprietary
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import test from "node:test";
import { fillTemplate, migrationScript, psqlCommand, roleChanges, serverRoles, useEmptyTemplate } from "./test-database-template.mjs";

function withMigrations(files, body) {
  const directory = mkdtempSync(path.join(tmpdir(), "template-"));
  try {
    for (const [name, sql] of Object.entries(files)) writeFileSync(path.join(directory, name), sql);
    return body(directory);
  } finally { rmSync(directory, { recursive: true, force: true }); }
}

test("the script applies migrations in version order and records what sqlx compares", () => {
  const files = {
    "20261126010000000_later_step.sql": "SELECT 'later'",
    "0026_create_it's.sql": "CREATE TABLE a ();\n",
    "0112_index.sql": "-- no-transaction\nCREATE INDEX CONCURRENTLY b ON a ();\n",
    "README.md": "not a migration",
  };
  withMigrations(files, directory => {
    const { count, sql } = migrationScript(directory);
    assert.equal(count, 3);
    const recorded = [...sql.matchAll(/VALUES \((\d+), '((?:[^']|'')*)', true, '\\x([0-9a-f]{96})', 0\)/g)].map(([, ...row]) => row);
    const checksum = name => createHash("sha384").update(files[name]).digest("hex");
    assert.deepEqual(recorded, [
      ["26", "create it''s", checksum("0026_create_it's.sql")],
      ["112", "index", checksum("0112_index.sql")],
      ["20261126010000000", "later step", checksum("20261126010000000_later_step.sql")],
    ]);
    const [first, concurrent, last] = ["CREATE TABLE a", "CREATE INDEX CONCURRENTLY", "SELECT 'later'"].map(text => sql.indexOf(text));
    assert.ok(first < concurrent && concurrent < last);
    assert.equal(sql.match(/^BEGIN;$/gm).length, 2, "a no-transaction migration runs outside one");
    assert.doesNotMatch(sql.slice(sql.lastIndexOf("COMMIT;", concurrent) + 7, concurrent), /BEGIN/);
    assert.match(sql, /SELECT 'later'\n;/, "a migration may end without a semicolon");
  });
  withMigrations({ "README.md": "" }, directory => assert.throws(() => migrationScript(directory), /no migrations/));
});

// A server that knows only what the template step uses: names, comments and what was run inside each database.
function server() {
  const databases = new Map([["template1", { ran: "" }]]);
  const run = (database, sql) => {
    if (database) { databases.get(database).ran += sql; return ""; }
    const named = sql.match(/^SELECT 1 FROM pg_database WHERE datname = '(\w+)'$/)?.[1];
    if (named) return databases.has(named) ? "1" : "";
    const comment = sql.match(/^SELECT 1 FROM pg_database WHERE shobj_description\(oid, 'pg_database'\) = '(\w+)'$/)?.[1];
    if (comment) return [...databases.values()].some(entry => entry.comment === comment) ? "1" : "";
    for (const statement of sql.split(";").map(part => part.trim()).filter(Boolean)) {
      const [, verb, name, rest = ""] = statement.match(/^(BEGIN|COMMIT$|DROP DATABASE IF EXISTS|CREATE DATABASE|ALTER DATABASE|COMMENT ON DATABASE)\s*(\w*)\s*(.*)$/) ?? assert.fail(statement);
      if (verb === "DROP DATABASE IF EXISTS") databases.delete(name);
      if (verb === "CREATE DATABASE") databases.set(name, { ran: databases.get("template1").ran });
      if (verb === "COMMENT ON DATABASE") databases.get(name).comment = rest.match(/^IS '(\w+)'$/)[1];
      if (verb === "ALTER DATABASE") {
        const to = rest.match(/^RENAME TO (\w+)$/)[1];
        assert.ok(databases.has(name) && !databases.has(to), statement);
        databases.set(to, databases.get(name));
        databases.delete(name);
      }
    }
    return "";
  };
  return { databases, run };
}

test("a new database starts migrated or empty, and one set of migrations is applied once", () => {
  const { databases, run } = server();
  const copied = () => databases.get("template1").ran;
  withMigrations({ "1_first.sql": "SELECT 'first';" }, directory => {
    useEmptyTemplate(run);
    assert.equal(copied(), "");
    assert.equal(fillTemplate(directory, run), 1);
    assert.match(copied(), /SELECT 'first'/);
    useEmptyTemplate(run);
    useEmptyTemplate(run);
    assert.equal(copied(), "");
    assert.equal(fillTemplate(directory, run), 0, "the same migrations are not applied again");
    assert.match(copied(), /SELECT 'first'/);

    writeFileSync(path.join(directory, "1_first.sql"), "SELECT 'changed';");
    assert.equal(fillTemplate(directory, run), 1);
    assert.match(copied(), /SELECT 'changed'/);
    assert.doesNotMatch(copied(), /SELECT 'first'/, "a changed migration starts again from nothing");
    assert.equal(databases.size, 2, "nothing is left over");
  });
});

test("the migrating database carries a name that the migrations accept", () => {
  const names = [], { run } = server();
  withMigrations({ "1_first.sql": "SELECT 1;" }, directory => fillTemplate(directory, (database, sql) => {
    if (database) names.push(database);
    return run(database, sql);
  }));
  assert.equal(names.length, 1);
  assert.match(names[0], /^_sqlx_test_[A-Za-z0-9_]{52}$/);
});

test("roles that are lost, changed or added are named, and passwords are never read", () => {
  let roles = ['{"rolname": "app", "rolsuper": false}', '{"role": "writer", "member": "app"}'], asked;
  const run = (database, sql) => { asked = sql; return roles.join("\n"); };
  const before = serverRoles(run);
  assert.match(asked, /- 'rolpassword' FROM pg_roles/);
  assert.deepEqual(roleChanges(before, run), []);
  roles = ['{"rolname": "app", "rolsuper": true}', '{"rolname": "left"}'];
  assert.deepEqual(roleChanges(before, run), [
    '- {"rolname": "app", "rolsuper": false}', '- {"role": "writer", "member": "app"}',
    '+ {"rolname": "app", "rolsuper": true}', '+ {"rolname": "left"}',
  ]);
});

test("psql runs inside the service container, or beside a local server with the same options", () => {
  const DATABASE_URL = "postgres://admin:s%40crt@127.0.0.1:5433/main?options%5Bconsole.sqlx_test_bootstrap%5D=marker";
  const container = psqlCommand("", { DATABASE_URL, POSTGRES_CONTAINER: "abc" });
  assert.deepEqual(container.args.slice(0, 5), ["exec", "-i", "-e", "PGOPTIONS", "abc"]);
  const local = psqlCommand("other", { DATABASE_URL });
  assert.equal(container.command, "docker");
  assert.equal(local.command, "psql");
  assert.deepEqual(container.args.slice(-4), ["-U", "admin", "-d", "main"]);
  assert.deepEqual(local.args.slice(-4), ["-U", "admin", "-d", "other"]);
  for (const { args, env } of [container, local]) {
    assert.ok(args.includes("ON_ERROR_STOP=1"));
    assert.match(env.PGOPTIONS, /-c console\.sqlx_test_bootstrap=marker/);
    assert.ok(!args.some(arg => arg.includes("s@crt")), "the password never shows in the process list");
  }
  assert.deepEqual([local.env.PGHOST, local.env.PGPORT, local.env.PGPASSWORD], ["127.0.0.1", "5433", "s@crt"]);
});
