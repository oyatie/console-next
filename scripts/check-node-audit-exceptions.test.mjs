// SPDX-License-Identifier: LicenseRef-Proprietary
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import test from "node:test";

// Shaped like npm audit --json: a dependent repeats its dependency's severity and names it in `via`.
const zipSlip = { url: "https://github.com/advisories/GHSA-2756-j7rr-9464", severity: "high" };
const braces = { url: "https://github.com/advisories/GHSA-c6wh-w8c3-cv3g", severity: "moderate" };
const findings = {
  exceljs: { severity: "high", via: ["archiver", "unzipper"], nodes: ["node_modules/exceljs"] },
  unzipper: { severity: "high", via: [zipSlip], nodes: ["node_modules/unzipper"] },
  archiver: { severity: "moderate", via: ["glob"], nodes: ["node_modules/archiver"] },
  glob: { severity: "moderate", via: [braces], nodes: ["node_modules/glob"] },
};
const lockfile = { packages: Object.fromEntries(
  [["exceljs", "4.4.0"], ["unzipper", "0.10.14"], ["archiver", "5.3.2"], ["glob", "7.2.3"]]
    .map(([name, version]) => [`node_modules/${name}`, { version }]),
) };
// npm counts every severity in metadata; the counts here follow the findings unless a test overrides the report.
const count = (vulnerabilities) => Object.fromEntries(["info", "low", "moderate", "high", "critical"]
  .map((severity) => [severity, Object.values(vulnerabilities).filter((v) => v.severity === severity).length]));
const audit = (vulnerabilities = findings, report = {}) => ({ auditReportVersion: 2, vulnerabilities, metadata: { vulnerabilities: count(vulnerabilities) }, ...report });
const day = (offset) => new Date(Date.now() + offset * 864e5).toISOString().slice(0, 10);
const exception = (fields = {}) => ({
  advisory: "GHSA-2756-j7rr-9464", package: "unzipper", version: "0.10.14", path: "node_modules/unzipper",
  scope: "dev-codegen", owner: "maintainers", tracking: "patched parent", rationale: "test-only reader",
  trivy_statement: "development tooling", expires_on: day(1), ...fields,
});

function check(t, report, mode = "dev-codegen", entries = [exception()]) {
  const dir = mkdtempSync(path.join(tmpdir(), "node-audit-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  for (const [name, data] of Object.entries({ report, lockfile, registry: { schema_version: "node-audit-exceptions-v1", entries } })) {
    writeFileSync(path.join(dir, name), JSON.stringify(data));
  }
  return spawnSync(process.execPath, ["scripts/check-node-audit-exceptions.mjs", "--mode", mode, "--audit-report", path.join(dir, "report"),
    "--registry", path.join(dir, "registry"), "--lockfile", path.join(dir, "lockfile")], { cwd: new URL("..", import.meta.url), encoding: "utf8" });
}

const passes = (result) => assert.equal(result.status, 0, result.stderr);
const refuses = (result, reason) => {
  assert.equal(result.status, 1);
  assert.match(result.stderr, reason);
};

for (const mode of ["production", "dev-codegen"]) {
  test(`${mode} refuses npm's registry error output as an incomplete report`, (t) => {
    refuses(check(t, { message: "request failed", error: { summary: "", detail: "" } }, mode), /report is incomplete/);
  });
}

test("production passes a clean report and refuses a high finding even with an exact exception", (t) => {
  passes(check(t, audit({}), "production", []));
  refuses(check(t, audit(), "production"), /exceptions are forbidden/);
});

for (const mode of ["production", "dev-codegen"]) {
  test(`${mode} refuses a report version it does not read`, (t) => {
    refuses(check(t, audit({}, { auditReportVersion: 3 }), mode, []), /report version 3 is not 2/);
  });

  test(`${mode} refuses a severity npm does not name instead of reading it as below high`, (t) => {
    refuses(check(t, audit({ pkg: { severity: "severe", via: [zipSlip], nodes: ["node_modules/pkg"] } }), mode, []), /unknown severity "severe": pkg/);
  });
}

test("production refuses high or critical counts in the metadata even when no finding is listed", (t) => {
  refuses(check(t, audit({}, { metadata: { vulnerabilities: { ...count({}), critical: 1 } } }), "production", []), /counts 1 HIGH\/CRITICAL/);
  refuses(check(t, audit({}, { metadata: { vulnerabilities: {} } }), "production", []), /lacks its high and critical counts/);
});

test("a dependent passes through the one exception for its high cause; moderate causes need none", (t) => {
  passes(check(t, audit()));
});

test("the high cause still needs its exact exception", (t) => {
  refuses(check(t, audit(), "dev-codegen", []), /unmatched high finding: GHSA-2756-j7rr-9464 unzipper@0\.10\.14 node_modules\/unzipper/);
});

for (const [label, vulnerabilities, reason] of [
  ["only lower-severity named causes", { ...findings, exceljs: { ...findings.exceljs, via: ["archiver"] } }, /exceljs/],
  ["a named cause missing from the report", { ...findings, exceljs: { ...findings.exceljs, via: ["absent"] } }, /exceljs/],
  ["a cycle of named causes", { ...findings, exceljs: { ...findings.exceljs, via: ["unzipper"] },
    unzipper: { ...findings.unzipper, via: ["exceljs"] } }, /(exceljs|unzipper)/],
  ["a structured cause without a GHSA", { ...findings, unzipper: { ...findings.unzipper, via: [zipSlip, { url: "https://example.invalid" }] } }, /unzipper/],
  ["no lockfile path", { ...findings, unzipper: { ...findings.unzipper, nodes: [] } }, /unzipper/],
]) {
  test(`dev-codegen refuses a high finding with ${label}`, (t) => {
    refuses(check(t, audit(vulnerabilities)), new RegExp(`unmatchable high vulnerability: .*${reason.source}`));
  });
}

for (const [label, fields, reason] of [
  ["expired", { expires_on: day(0) }, /is expired/],
  ["past the 30-day TTL", { expires_on: day(31) }, /exceeds 30-day TTL/],
  ["for another locked version", { version: "0.10.13" }, /lockfile mismatch/],
  ["outside dev-codegen scope", { scope: "production" }, /must be dev-codegen scoped/],
  ["with a blank rationale", { rationale: "  " }, /missing rationale/],
  ["without an expiry", { expires_on: undefined }, /missing expires_on/],
  ["with a malformed advisory id", { advisory: "GHSA-2756-j7rr" }, /has invalid advisory/],
]) {
  test(`dev-codegen refuses an exception ${label}`, (t) => {
    refuses(check(t, audit(), "dev-codegen", [exception(fields)]), reason);
  });
}

test("dev-codegen refuses an exception no finding uses", (t) => {
  refuses(check(t, audit({})), /stale exception: GHSA-2756-j7rr-9464 unzipper@0\.10\.14/);
});
