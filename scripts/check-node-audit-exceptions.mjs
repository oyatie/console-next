#!/usr/bin/env node
import { readFileSync } from "node:fs";
import { resolve } from "node:path";

const root = resolve(new URL("..", import.meta.url).pathname);
const args = new Map();
for (let index = 2; index < process.argv.length; index += 2) args.set(process.argv[index], process.argv[index + 1]);
const mode = args.get("--mode");
const reportPath = args.get("--audit-report");
const registryPath = args.get("--registry") ?? "security/node-audit-exceptions.json";
// Parameterized like --registry so the gate's own tests can assert the
// lockfile-mismatch branch against a fixture instead of the repo lockfile.
const lockPath = args.get("--lockfile") ?? "package-lock.json";
if (!["dev-codegen", "production"].includes(mode) || !reportPath) {
  throw new Error("usage: check-node-audit-exceptions.mjs --mode <dev-codegen|production> --audit-report <path> [--registry <path>] [--lockfile <path>]");
}
const report = JSON.parse(readFileSync(reportPath, "utf8"));
const registry = JSON.parse(readFileSync(resolve(root, registryPath), "utf8"));
const lock = JSON.parse(readFileSync(resolve(root, lockPath), "utf8"));
if (!Number.isInteger(report.auditReportVersion) || typeof report.vulnerabilities !== "object" || report.vulnerabilities === null || typeof report.metadata?.vulnerabilities !== "object") {
  throw new Error("npm audit report is incomplete; refusing to treat an audit execution failure as clean");
}
// Another report shape could carry its findings where this gate does not look, so it is refused rather than read as clean.
if (report.auditReportVersion !== 2) throw new Error(`npm audit report version ${report.auditReportVersion} is not 2; refusing a shape this gate does not read`);
if (registry.schema_version !== "node-audit-exceptions-v1" || !Array.isArray(registry.entries)) {
  throw new Error("node audit exception registry must be node-audit-exceptions-v1 with an entries array");
}
const today = new Date().toISOString().slice(0, 10);
const failures = [];
const used = new Set();
// Own-property only: package-lock maps inherit Object.prototype, so a hostile
// exception path named `constructor`/`toString` must not resolve to a Function.
const packages = lock.packages && typeof lock.packages === "object" ? lock.packages : null;
for (const [index, entry] of registry.entries.entries()) {
  const label = `exception[${index}]`;
  for (const key of ["advisory", "package", "version", "path", "scope", "owner", "tracking", "rationale", "trivy_statement", "expires_on"]) {
    if (typeof entry[key] !== "string" || !entry[key].trim()) failures.push(`${label} missing ${key}`);
  }
  if (entry.scope !== "dev-codegen") failures.push(`${label} must be dev-codegen scoped`);
  if (!/^GHSA-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{4}$/i.test(entry.advisory ?? "")) failures.push(`${label} has invalid advisory`);
  if (!/^\d{4}-\d{2}-\d{2}$/.test(entry.expires_on ?? "") || entry.expires_on <= today) failures.push(`${label} is expired`);
  const expiresAt = Date.parse(`${entry.expires_on}T00:00:00Z`);
  if (!Number.isFinite(expiresAt) || expiresAt - Date.now() > 30 * 24 * 60 * 60 * 1000) failures.push(`${label} exceeds 30-day TTL`);
  const installed = packages && Object.hasOwn(packages, entry.path)
    ? packages[entry.path]?.version
    : undefined;
  if (installed !== entry.version) failures.push(`${label} lockfile mismatch: expected ${entry.version}, got ${installed ?? "missing"}`);
}
const vulnerabilities = report.vulnerabilities ?? {};
const directFindings = [];
const unmatchableFindings = [];
const grounded = new Set();
const dependents = [];
for (const [name, vulnerability] of Object.entries(vulnerabilities)) {
  if (!["info", "low", "moderate", "high", "critical"].includes(vulnerability.severity)) {
    failures.push(`unknown severity ${JSON.stringify(vulnerability.severity)}: ${name}; refusing to read it as below high`);
    continue;
  }
  if (!["high", "critical"].includes(vulnerability.severity)) continue;
  const via = Array.isArray(vulnerability.via) ? vulnerability.via : [];
  const advisories = via
    .filter((cause) => typeof cause === "object" && cause !== null)
    .map((cause) => String(cause.url ?? "").match(/GHSA-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{4}/i)?.[0]);
  const paths = (Array.isArray(vulnerability.nodes) ? vulnerability.nodes : [])
    .filter((path) => typeof path === "string" && path.trim());
  if (!paths.length || advisories.some((advisory) => !advisory)) {
    unmatchableFindings.push({ package: name, severity: vulnerability.severity });
    continue;
  }
  if (!advisories.length) {
    dependents.push({ name, via, severity: vulnerability.severity });
    continue;
  }
  grounded.add(name);
  for (const advisory of advisories) {
    for (const path of paths) directFindings.push({ advisory, package: name, path, severity: vulnerability.severity });
  }
}
// npm repeats a dependency's severity on each dependent and names the dependency in `via`. A dependent has no
// advisory of its own, so it passes only through a high or critical named cause that does; a cycle never does.
for (let added = true; added;) {
  added = false;
  for (const { name, via } of dependents) {
    if (grounded.has(name) || !via.some((cause) => typeof cause === "string" && grounded.has(cause))) continue;
    grounded.add(name);
    added = true;
  }
}
for (const { name, severity } of dependents) if (!grounded.has(name)) unmatchableFindings.push({ package: name, severity });
if (mode === "production") {
  if (directFindings.length || Object.values(vulnerabilities).some((v) => ["high", "critical"].includes(v.severity))) failures.push("production npm audit contains HIGH/CRITICAL findings; exceptions are forbidden");
  const { high, critical } = report.metadata.vulnerabilities;
  if (!Number.isInteger(high) || !Number.isInteger(critical)) failures.push("production npm audit metadata lacks its high and critical counts");
  else if (high + critical > 0) failures.push(`production npm audit counts ${high + critical} HIGH/CRITICAL findings; exceptions are forbidden`);
} else {
  for (const finding of unmatchableFindings) {
    failures.push(`unmatchable ${finding.severity} vulnerability: ${finding.package} lacks an exact structured GHSA and lockfile path, itself or through a high or critical named cause`);
  }
  for (const finding of directFindings) {
    const version = packages && Object.hasOwn(packages, finding.path)
      ? packages[finding.path]?.version
      : undefined;
    const matchIndex = registry.entries.findIndex((entry) => entry.advisory === finding.advisory && entry.package === finding.package && entry.version === version && entry.path === finding.path);
    if (matchIndex < 0) failures.push(`unmatched ${finding.severity} finding: ${finding.advisory} ${finding.package}@${version ?? "missing"} ${finding.path}`);
    else used.add(matchIndex);
  }
  for (const [index, entry] of registry.entries.entries()) if (!used.has(index)) failures.push(`stale exception: ${entry.advisory} ${entry.package}@${entry.version} ${entry.path}`);
}
if (failures.length) throw new Error(`Node audit exception gate failed:\n- ${failures.join("\n- ")}`);
console.log(`NODE_AUDIT_${mode.toUpperCase().replace("-", "_")}_PASS`);
