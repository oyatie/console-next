// SPDX-License-Identifier: LicenseRef-Proprietary
import { readFileSync, mkdtempSync, rmSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { load } from "js-yaml";
import { expect, test } from "vitest";
import { activeEvidence, checkSurfaces, statusEvidence } from "./check-enterprise-surfaces.mjs";
import { build, tenantContract } from "./tenant-reference/build.mjs";
import { guides } from "./tenant-reference/guides.mjs";

const now = Date.parse("2026-12-21T07:00:00Z");
const stamp = (seconds = 0) => new Date(now + seconds * 1000).toISOString();
const core = { status: "ok" };
const active = { schema: 1, evidence_at: stamp(-1), evidence_expires_at: stamp(60), incidents: [],
  components: { web: core, api: core, auth: core } };

test("a successful status HTTP response needs current observations and a usable signal", () => {
  const feed = { generated_at: stamp(), evidence: { samples: [{ at: stamp(-300) }] } };
  expect(statusEvidence(feed, now)).toBeUndefined();
  expect(statusEvidence({ ...feed, generated_at: stamp(-301) }, now)).toBeTruthy();
  expect(statusEvidence({ ...feed, evidence: { samples: [] } }, now)).toBeTruthy();
  expect(activeEvidence(active, now)).toBeUndefined();
  for (const patch of [{ evidence_at: null }, { publication_expires_at: stamp(-1) },
    { evidence_expires_at: stamp() }, { incidents: [{ stage: "investigating" }] },
    { components: { ...active.components, auth: { status: "unknown" } } }]) {
    expect(activeEvidence({ ...active, ...patch }, now)).toBeTruthy();
  }
});

test("independent probes keep failures and omit sessions and response bodies", async () => {
  const seen: string[] = [];
  const results = await checkSurfaces(async (url: string, options: RequestInit) => {
    seen.push(url);
    expect(options.credentials).toBe("omit");
    if (url.endsWith("/active.json")) return Response.json(active);
    if (url.endsWith(".rss")) return new Response("hidden");
    throw new Error("hidden");
  }, now);
  expect(new Set(seen).size).toBe(12);
  expect(results.every((r: { issue?: string }) => r.issue)).toBe(true);
  expect(JSON.stringify(results)).not.toContain("hidden");
  expect(JSON.stringify(results)).toContain("Console cannot read");
});

test("the public preview contains only reviewed GET operations, with valid local references", () => {
  const out = mkdtempSync(join(tmpdir(), "tenant-reference-"));
  try {
    build(out);
    const preview = spawnSync(process.execPath, ["scripts/check-enterprise-surfaces.mjs", "--preview", out], { encoding: "utf8" });
    expect(preview.status, preview.stderr || preview.stdout).toBe(0);
    expect(JSON.parse(preview.stdout).results).toHaveLength(3);
    const contract = readFileSync(join(out, "api/openapi.json"), "utf8");
    const spec = JSON.parse(contract);
    expect(Object.keys(spec.paths).sort()).toEqual([
      "/api/v1/approvals", "/api/v1/attendance/days", "/api/v1/attendance/month",
      "/api/v1/attendance/people/{employee_id}/month", "/api/v1/directory/people",
      "/api/v1/me/action-inbox", "/api/v1/me/notifications/summary", "/api/v1/me/notifications/unread-count",
      "/api/v1/org-structure", "/api/v1/payroll/payslips/me/annual", "/api/v1/payroll/runs", "/api/v1/payroll/runs/{id}",
    ]);
    expect(contract).not.toMatch(/\/api\/(platform|ops)\/|x-contract-|x-console-|console-ops/);
    const reference = readFileSync(join(out, "api/index.html"), "utf8");
    expect(reference).toContain("GET /api/v1/payroll/runs/{id}?limit=50&amp;offset=0");
    expect(reference).toContain("<dt>employee_id</dt><dd>path · required</dd>");
    expect(reference).toContain("GET /api/v1/payroll/payslips/me/annual?year=2026");
    expect(reference).toContain("unresolved_count");
    expect(reference).toContain("scope_limited");
    expect(reference).toContain("next_cursor");
    for (const path of Object.values(spec.paths)) expect(Object.keys(path as object)).toEqual(["get"]);
    for (const [, ref] of contract.matchAll(/"\$ref": "(.*?)"/g)) {
      expect(ref).toMatch(/^#\/components\//);
      expect(ref!.slice(2).split("/").reduce((s, key) => s[key], spec)).toBeDefined();
    }
    for (const lang of ["index", "en"]) {
      const page = readFileSync(join(out, "docs", lang + ".html"), "utf8");
      for (const [anchor, path] of guides) {
        expect(page).toContain('id="' + anchor + '"');
        expect(page).toContain('href="https://console.cosskorea.com' + path + '"');
      }
    }
  } finally { rmSync(out, { recursive: true, force: true }); }
});

test("fail before publishing a changed authorization contract or external schema", () => {
  const source = load(readFileSync("backend/openapi/openapi.yaml", "utf8"));
  const op = source.paths["/api/v1/approvals"].get;
  op.security = [];
  expect(() => tenantContract(source)).toThrow(/changed operation/);
  op.security = [{ bearerAuth: [] }];
  op.responses["200"] = { $ref: "https://example.invalid/private" };
  expect(() => tenantContract(source)).toThrow(/Unexpected reference/);
});

test("re-review grant, example and authentication changes before publishing", () => {
  const source = load(readFileSync("backend/openapi/openapi.yaml", "utf8"));
  const op = source.paths["/api/v1/attendance/month"].get;
  op["x-console-authz"].scope = "tenant";
  expect(() => tenantContract(source)).toThrow(/changed operation readAttendanceMonthGrid/);
  op["x-console-authz"].scope = "any";
  op.parameters.push({ name: "location", in: "query", required: true });
  expect(() => tenantContract(source)).toThrow(/Review example for readAttendanceMonthGrid/);
  op.parameters.pop();
  source.components.securitySchemes.bearerAuth.scheme = "basic";
  expect(() => tenantContract(source)).toThrow(/Review bearer authentication/);
});
