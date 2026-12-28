// SPDX-License-Identifier: LicenseRef-Proprietary
// CREATE DATABASE copies template1. Filled with every migration, it hands each sqlx test a finished schema,
// and sqlx then only compares the recorded checksums and applies what is newer.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { readFileSync, readdirSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const MIGRATIONS = path.resolve(import.meta.dirname, "../backend/crates/platform/db/migrations");
// The template in use is called template1; the other one waits under its own name.
const EMPTY = "console_template_empty", MIGRATED = "console_template_migrated";

export function migrationScript(directory) {
  const files = readdirSync(directory).filter(name => /^\d+_.+\.sql$/.test(name))
    .map(name => ({ name, version: BigInt(name.split("_")[0]) })).sort((a, b) => (a.version < b.version ? -1 : 1));
  assert.ok(files.length, `no migrations in ${directory}`);
  // The table and its rows are what sqlx itself writes.
  const parts = [`CREATE TABLE _sqlx_migrations (version BIGINT PRIMARY KEY, description TEXT NOT NULL,
installed_on TIMESTAMPTZ NOT NULL DEFAULT now(), success BOOLEAN NOT NULL, checksum BYTEA NOT NULL, execution_time BIGINT NOT NULL);`];
  for (const { name, version } of files) {
    const content = readFileSync(path.join(directory, name)), sql = content.toString("utf8");
    const description = name.slice(name.indexOf("_") + 1, -4).replaceAll("_", " ").replaceAll("'", "''");
    const record = `INSERT INTO public._sqlx_migrations (version, description, success, checksum, execution_time)
VALUES (${version}, '${description}', true, '\\x${createHash("sha384").update(content).digest("hex")}', 0);`;
    const transaction = !sql.startsWith("-- no-transaction");
    parts.push(...(transaction ? ["BEGIN;"] : []), `${sql}\n;`, record, ...(transaction ? ["COMMIT;"] : []));
  }
  // Without these counters autovacuum leaves the template alone, so every copy gets the same planner statistics: none.
  parts.push("SELECT pg_stat_force_next_flush();", "SELECT pg_stat_reset();");
  return { count: files.length, sql: parts.join("\n") + "\n" };
}

export function psqlCommand(database, env = process.env) {
  const url = new URL(env.DATABASE_URL);
  const options = [...url.searchParams].flatMap(([key, value]) => key.match(/^options\[(.+)\]$/)?.slice(1).map(name => `-c ${name}=${value}`) ?? []);
  const args = ["-X", "-q", "-A", "-t", "-v", "ON_ERROR_STOP=1", "-U", decodeURIComponent(url.username), "-d", database || url.pathname.slice(1)];
  const settings = { ...env, PGOPTIONS: ["-c client_min_messages=warning", ...options].join(" ") };
  // GitHub's Arm runner has no psql; the service container has one, and trusts its own socket.
  if (env.POSTGRES_CONTAINER) return { command: "docker", args: ["exec", "-i", "-e", "PGOPTIONS", env.POSTGRES_CONTAINER, "psql", ...args], env: settings };
  return { command: "psql", args, env: { ...settings, PGHOST: url.hostname, PGPORT: url.port || "5432", PGPASSWORD: decodeURIComponent(url.password) } };
}

// An empty database name means the one in DATABASE_URL.
function psql(database, sql) {
  const { command, args, env } = psqlCommand(database);
  const result = spawnSync(command, args, { env, input: sql, encoding: "utf8", stdio: ["pipe", "pipe", "inherit"] });
  assert.ifError(result.error);
  assert.equal(result.status, 0, "the test database template could not be prepared");
  return result.stdout.trim();
}

function useTemplate(name, other, run) {
  if (!run("", `SELECT 1 FROM pg_database WHERE datname = '${name}'`)) return;
  run("", `BEGIN; ALTER DATABASE template1 RENAME TO ${other}; ALTER DATABASE ${name} RENAME TO template1; COMMIT;`);
}

export const useEmptyTemplate = (run = psql) => useTemplate(EMPTY, MIGRATED, run);

// Returns how many migrations it applied: none when the server already holds exactly this set.
export function fillTemplate(directory = MIGRATIONS, run = psql) {
  const { count, sql } = migrationScript(directory), key = createHash("sha256").update(sql).digest("hex");
  const known = run("", `SELECT 1 FROM pg_database WHERE shobj_description(oid, 'pg_database') = '${key}'`);
  if (!known) {
    useEmptyTemplate(run);
    // Some migrations refuse a superuser outside a database that is named like sqlx's own.
    const building = `_sqlx_test_${key.slice(0, 52)}`;
    run("", `DROP DATABASE IF EXISTS ${MIGRATED}; DROP DATABASE IF EXISTS ${building}; CREATE DATABASE ${building};`);
    run(building, sql);
    run("", `ALTER DATABASE ${building} RENAME TO ${MIGRATED}; COMMENT ON DATABASE ${MIGRATED} IS '${key}';`);
  }
  useTemplate(MIGRATED, EMPTY, run);
  return known ? 0 : count;
}

// Roles belong to the server, not to a copy: what one test leaves changed, every later test meets.
export const serverRoles = (run = psql) => run("", `SELECT to_jsonb(r) - 'oid' - 'rolpassword' FROM pg_roles r
UNION ALL SELECT jsonb_build_object('role', roleid::regrole, 'member', member::regrole, 'grantor', grantor::regrole,
  'admin', admin_option, 'inherit', inherit_option, 'set', set_option) FROM pg_auth_members ORDER BY 1`).split("\n");

export function roleChanges(before, run = psql) {
  const after = serverRoles(run);
  return [...before.filter(role => !after.includes(role)).map(role => `- ${role}`),
    ...after.filter(role => !before.includes(role)).map(role => `+ ${role}`)];
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const [mode, directory] = process.argv.slice(2);
  assert.ok(["migrated", "empty"].includes(mode), "usage: test-database-template.mjs migrated|empty [migrations directory]");
  if (mode === "empty") useEmptyTemplate();
  else console.log(`${fillTemplate(directory)} migrations applied; new databases start migrated.`);
}
