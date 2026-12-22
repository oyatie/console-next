// SPDX-License-Identifier: LicenseRef-Proprietary
import { readFileSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { load } from "js-yaml";
import { expect, test } from "vitest";
import { activeEvidence, checkSurfaces, statusEvidence } from "./check-enterprise-surfaces.mjs";
import { build, tenantContract } from "./tenant-reference/build.mjs";
import { checkPreview, publicReferenceChecks } from "./tenant-reference/publication.mjs";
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
  // Console reads an absent or null publication deadline the same way (active-status.ts).
  for (const publication_expires_at of [null, stamp(60)]) {
    expect(activeEvidence({ ...active, publication_expires_at }, now)).toBeUndefined();
  }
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
  expect(new Set(seen).size).toBe(17);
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
    expect(JSON.parse(preview.stdout).results).toHaveLength(10);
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

test("preview fails closed on stale files, changed bytes and a linked output without disclosing names", async () => {
  const out = mkdtempSync(join(tmpdir(), "tenant-site-"));
  try {
    build(out);
    build(out);
    const header = join(out, "docs/_headers");
    const page = join(out, "docs/en.html");
    writeFileSync(header, "unreviewed configuration");
    writeFileSync(page, readFileSync(page, "utf8").replace("Payroll", "payroll"));
    const changed = await checkPreview(out);
    expect(changed.filter(r => r.issue).map(r => r.name).sort()).toEqual(["_headers", "en.html"]);
    const unexpected = join(out, "api/hidden-private.json");
    writeFileSync(unexpected, "unpublished");
    expect(() => build(out)).toThrow(/clean reference directory/);
    const extra = await checkPreview(out);
    expect(extra.some(r => r.site === "api" && r.issue)).toBe(true);
    expect(JSON.stringify(extra)).not.toContain("hidden-private");
    rmSync(unexpected);
    rmSync(page);
    symlinkSync(header, page);
    expect(() => build(out)).toThrow(/clean reference directory/);
    expect((await checkPreview(out)).some(r => r.site === "docs" && r.issue)).toBe(true);
    expect(readFileSync(header, "utf8")).toBe("unreviewed configuration");
  } finally { rmSync(out, { recursive: true, force: true }); }
});

test("deployed reference checks the entire tenant contract, both guides, offline assets and response headers", async () => {
  const out = mkdtempSync(join(tmpdir(), "tenant-site-"));
  try {
    build(out);
    const targets = publicReferenceChecks();
    const check = (changed: boolean) => checkSurfaces(async (url: string) => {
      const { hostname, pathname } = new URL(url);
      const site = hostname.split(".")[0]!;
      const name = pathname === "/" ? "index.html" : pathname.slice(1);
      const headers = new Headers();
      for (const line of readFileSync(join(out, site, "_headers"), "utf8").trim().split("\n").slice(1)) {
        headers.set(line.split(":")[0]!.trim(), line.slice(line.indexOf(":") + 1).trim());
      }
      headers.set("Content-Type", name === "openapi.json" ? "application/json" :
        name === "search.js" ? "application/javascript" : name === "style.css" ? "text/css" : "text/html; charset=utf-8");
      let body = readFileSync(join(out, site, name), "utf8");
      if (changed) {
        if (name === "openapi.json") {
          const contract = JSON.parse(body);
          contract.paths["/api/platform/hidden-private"] = { get: { operationId: "privateData" } };
          body = JSON.stringify(contract, null, 2) + "\n";
        }
        if (name === "search.js") body += "hidden-private";
        if (name === "en.html") body = body.slice(0, -1);
        if (name === "style.css" && site === "api") headers.set("Content-Type", "text/html");
        if (name === "index.html" && site === "docs") headers.delete("Content-Security-Policy");
      }
      return new Response(body, { headers });
    }, now, targets);
    const clean = await check(false);
    expect(clean).toHaveLength(8);
    expect(clean.filter(r => r.issue)).toEqual([]);
    const issues = (await check(true)).filter(r => r.issue);
    expect(issues).toHaveLength(6);
    expect(JSON.stringify(issues)).not.toContain("hidden-private");
  } finally { rmSync(out, { recursive: true, force: true }); }
});
