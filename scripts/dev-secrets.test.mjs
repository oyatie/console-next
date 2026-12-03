// SPDX-License-Identifier: LicenseRef-Proprietary
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import net from "node:net";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { OTP_PATTERN } from "../packages/api/src/otp-format.ts";
import { DEV_SECRETS_FILE, ensureDevSecrets } from "./dev-secrets.ts";
import { PORTS } from "../e2e/slot.ts";
import { bootstrapRoles } from "./service-roles.mjs";

test("the service role reset refuses a bootstrap role it would not drop", () => {
  assert.deepEqual(bootstrapRoles("CREATE ROLE console_app LOGIN;\nCREATE ROLE console_rt NOLOGIN;\n"), ["console_app", "console_rt"]);
  assert.throws(() => bootstrapRoles("CREATE ROLE console_app LOGIN;\nDO $$ BEGIN\n  CREATE ROLE console_extra NOLOGIN;\nEND $$;\n"), /creates 2 role\(s\) but 1/);
  assert.throws(() => bootstrapRoles("CREATE ROLE console_app LOGIN;\ncreate user console_extra;\n"), /creates 2 role\(s\) but 1/);
});

const root = fileURLToPath(new URL("..", import.meta.url));
const dockerVersions = `case "$1 $2" in
  "version --format") echo 28.0.4; exit 0 ;;
  "compose version") echo 2.38.2; exit 0 ;;
esac
`;

async function freePort() {
  const server = new net.Server();
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const port = server.address().port;
  await new Promise((resolve) => server.close(resolve));
  return port;
}

test("per-checkout secrets are random, made once and kept in a mode-600 file", (t) => {
  const dir = mkdtempSync(path.join(os.tmpdir(), "console-dev-secrets-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const file = path.join(dir, "s", "dev-secrets.json");
  const first = ensureDevSecrets(file);
  assert.deepEqual(ensureDevSecrets(file), first, "a second run reuses the file");
  assert.equal(statSync(file).mode & 0o777, 0o600);
  assert.match(first.coldstartOtp, new RegExp(OTP_PATTERN), "the code the backend accepts");
  assert.notEqual(first.coldstartOtp.toLowerCase(), "coss0000");
  assert.match(first.postgresAppPassword, /^[0-9a-f]{64}$/);
  const other = ensureDevSecrets(path.join(dir, "t", "dev-secrets.json"));
  assert.notEqual(other.postgresAppPassword, first.postgresAppPassword, "another checkout gets its own");
});

test("a file from before the code format changed gets a new code and keeps its passwords", (t) => {
  const dir = mkdtempSync(path.join(os.tmpdir(), "console-dev-secrets-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const file = path.join(dir, "dev-secrets.json");
  const old = { ...ensureDevSecrets(file), coldstartOtp: "ABCDEFGH" };
  writeFileSync(file, JSON.stringify(old), { mode: 0o600 });
  const now = ensureDevSecrets(file);
  assert.match(now.coldstartOtp, new RegExp(OTP_PATTERN));
  assert.equal(now.postgresAppPassword, old.postgresAppPassword);
  assert.deepEqual(JSON.parse(readFileSync(file, "utf8")), now, "the new code is saved");
  assert.equal(statSync(file).mode & 0o777, 0o600);
});

test("backend-dev prints where the secrets are, never a secret", async (t) => {
  assert.equal(spawnSync("git", ["check-ignore", "-q", DEV_SECRETS_FILE], { cwd: root }).status, 0, "the file is git-ignored");
  const dir = mkdtempSync(path.join(os.tmpdir(), "console-backend-dev-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  mkdirSync(path.join(dir, "bin"));
  for (const fake of ["bin/docker", "console-app"]) writeFileSync(path.join(dir, fake), `#!/bin/sh\n${dockerVersions}exit 0\n`, { mode: 0o700 });
  const run = spawnSync(process.execPath, ["scripts/backend-dev.mjs"], {
    cwd: root,
    encoding: "utf8",
    timeout: 30_000,
    env: {
      ...process.env,
      PATH: `${path.join(dir, "bin")}:${process.env.PATH ?? ""}`,
      CONSOLE_APP_BIN: path.join(dir, "console-app"),
      CONSOLE_DEV_PROJECT: "dev-secrets-test",
      CONSOLE_DEV_BACKEND_PORT: String(await freePort()),
      CONSOLE_DEV_S3_PORT: "1",
      E2E_CACHE_DIR: path.join(dir, "cache"),
    },
  });
  assert.equal(run.status, 0, run.stderr);
  assert.ok(run.stdout.includes(DEV_SECRETS_FILE), run.stdout);
  const secrets = JSON.parse(readFileSync(DEV_SECRETS_FILE, "utf8"));
  for (const value of Object.values(secrets)) assert.ok(!run.stdout.includes(value), "a secret value was printed");
});

test("the backend-dev secret-output test passes while the default backend port is held", async (t) => {
  const server = new net.Server();
  t.after(() => { if (server.listening) server.close(); });
  await new Promise((resolve, reject) => {
    server.once("error", (error) => error.code === "EADDRINUSE" ? resolve() : reject(error));
    server.listen(PORTS.backend, "127.0.0.1", resolve);
  });
  const run = spawnSync(process.execPath, ["--test", "--test-name-pattern=^backend-dev prints", "scripts/dev-secrets.test.mjs"], {
    cwd: root, env: { ...process.env, NODE_TEST_CONTEXT: undefined }, encoding: "utf8", timeout: 40_000,
  });
  assert.equal(run.status, 0, run.stdout + run.stderr);
});

test("the CI launcher resets the service Postgres and starts only the object store through Compose", async (t) => {
  const dir = mkdtempSync(path.join(os.tmpdir(), "console-external-postgres-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const bin = path.join(dir, "bin"), log = path.join(dir, "docker.log"), input = path.join(dir, "docker-input");
  mkdirSync(bin);
  writeFileSync(path.join(bin, "docker"), `#!/bin/sh\n${dockerVersions}printf '%s\\n' "$*" >> "$DOCKER_LOG"\ncat >> "$DOCKER_INPUT"\n`, { mode: 0o700 });
  writeFileSync(path.join(dir, "console-app"), "#!/bin/sh\nexit 0\n", { mode: 0o700 });
  const run = spawnSync(process.execPath, ["scripts/backend-dev.mjs", "--reset"], {
    cwd: root,
    encoding: "utf8",
    timeout: 30_000,
    env: {
      ...process.env,
      PATH: `${bin}:${process.env.PATH ?? ""}`,
      DOCKER_INPUT: input,
      DOCKER_LOG: log,
      CONSOLE_APP_BIN: path.join(dir, "console-app"),
      CONSOLE_DEV_POSTGRES_CONTAINER: "postgres-service",
      CONSOLE_DEV_PROJECT: "external-postgres-test",
      CONSOLE_DEV_BACKEND_PORT: String(await freePort()),
      CONSOLE_DEV_PG_PORT: String(await freePort()),
      CONSOLE_DEV_S3_PORT: String(await freePort()),
      E2E_CACHE_DIR: path.join(dir, "cache"),
    },
  });
  assert.equal(run.status, 0, run.stderr);
  const calls = readFileSync(log, "utf8");
  assert.match(calls, /exec postgres-service psql .*DROP DATABASE/);
  assert.match(calls, /exec -i postgres-service bash -s/);
  assert.match(calls, /compose .* up -d --wait seaweedfs/);
  assert.doesNotMatch(calls, /compose .* up -d --wait\n/);
  assert.doesNotMatch(calls, /exec -T postgres psql/);
  assert.match(readFileSync(input, "utf8"), /CREATE ROLE console_app/);
  // Roles outlive the database drop, so a second reset in the same cluster must find none of the bootstrap's roles.
  const created = [...readFileSync(input, "utf8").matchAll(/^CREATE ROLE (\w+)/gm)].map((m) => m[1]).sort();
  const dropped = (calls.match(/DROP ROLE IF EXISTS (.+)/)?.[1].split(/,\s*/) ?? []).sort();
  assert.ok(created.length);
  assert.deepEqual(dropped, created);
  assert.ok(calls.indexOf("DROP ROLE") < calls.indexOf("exec -i postgres-service bash -s"));
});
