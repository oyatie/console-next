// SPDX-License-Identifier: LicenseRef-Proprietary
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { createRouter, type AnyRoute } from "@tanstack/react-router";
import { expect, test } from "vitest";
import { routeTree } from "./tree";
import { alternativeRouteReads, routeReads, readRequirement, servedRouteReads } from "./route-reads";
import { accessRefusal, type AccessRequirement, type Requirement } from "../reference/authz/domain/access";
import type { AccessEffective } from "../reference/authz/api";
import { queryPath } from "../lib/query";
import { SETTINGS_VIEWS } from "../shell/settings-views";
import { operationAccess } from "../reference/authz/domain/operation-access";
import { peopleNamesAccess } from "../reference/authz/domain/people-names";

const router = createRouter({ routeTree });
const routes: Record<string, AnyRoute> = router.routesByPath;
const yaml = createRequire(import.meta.url)("js-yaml");
const spec = yaml.load(readFileSync("backend/openapi/openapi.yaml", "utf8"));
const scopeKinds: AccessEffective["entries"][number]["scope"]["kind"][] = spec.components.schemas.AccessScopeKind.enum;
const source = (file: string) => readFileSync(`backend/crates/${file}`, "utf8");

test("the table covers every guarded leaf; hubs compose only those leaf requirements", () => {
  const leafPaths = [...Object.keys(routeReads), ...Object.keys(alternativeRouteReads)];
  const guarded = Object.values(routes).filter(route => {
    const need = route.options.staticData?.access;
    if (!need || need === "signed-in") return false;
    if (!("destinations" in need) || Object.hasOwn(alternativeRouteReads, route.fullPath) || Object.hasOwn(routeReads, route.fullPath)) return true;
    expect(need.destinations.length, route.fullPath).toBeGreaterThan(0);
    for (const destination of need.destinations) expect(leafPaths.some(path => routes[path]?.options.staticData?.access === destination), route.fullPath).toBe(true);
    return false;
  }).map(route => route.fullPath);
  expect([...leafPaths, ...Object.keys(servedRouteReads)].sort()).toEqual(guarded.sort());
});

test("served route reads use their own capability projection before the declared API reads", () => {
  for (const [path, contract] of Object.entries(servedRouteReads)) {
    expect(routes[path]?.options.staticData?.access).toEqual(contract.access);
    for (const read of contract.reads) expect(spec.paths[read]?.get).toBeDefined();
  }
});

test("access person declares its account read without changing the effective-read scope", () => {
  const read = "GET /api/v1/access/people/{id}";
  expect(routeReads["/access/people/$accountId"].reads).toContain(read);
  const effective = operationAccess["GET /api/v1/access/accounts/{accountId}/effective"];
  expect(operationAccess).toHaveProperty(read, effective);
  expect(readRequirement("/access/people/$accountId")).toEqual(effective);
});

for (const [path, contract] of Object.entries(routeReads)) {
  const ops = [...contract.reads, ...("command" in contract ? [contract.command] : [])];
  test(`${path}: exact generated contract, including scopes and all prerequisites`, () => {
    expect(contract.reads.length).toBeGreaterThan(0);
    expect(contract.reads.every(op => op.startsWith("GET "))).toBe(true);
    const unique = new Map(ops.map(op => [JSON.stringify(operationAccess[op]), operationAccess[op]]));
    const requirements = [...unique.values()];
    const expected = requirements.length === 1 ? requirements[0] : { allOf: requirements };
    // The people page also opens for a holder of a line that names the people it is about.
    expect(routes[path]!.options.staticData?.access).toEqual(path === "/people" ? { destinations: [expected, ...peopleNamesAccess.destinations] } : expected);
    expect(readRequirement(path as keyof typeof routeReads)).toEqual(expected);
  });
  for (const kind of [...scopeKinds, null]) {
    test(`${path} × ${kind ?? "no grant"}: route admits iff required first reads and form door admit`, () => {
      // A read with alternatives is held by the first of them here; the people page's second way in is not granted.
      const requirements: Requirement[] = ops.map(op => { const need: AccessRequirement = operationAccess[op]; return "destinations" in need ? need.destinations[0] as Requirement : need as Requirement; });
      const held = { is_ops: false,
        decisions: Object.fromEntries(requirements.flatMap(need => "action" in need ? [[need.action, kind === "TENANT"]] : [])),
        entries: kind ? requirements.flatMap((need, i) => "action" in need ? [] : [{ ...need, grant_id: String(i), enforcement: "ENFORCED", scope: { kind } }]) : [],
      } as unknown as AccessEffective;
      // Independent evaluator: never call the UI decision to calculate the expected server verdict.
      const readAdmits = (need: Requirement) => "action" in need ? held.decisions?.[need.action] === true : held.entries.some(entry => entry.domain === need.domain &&
        (entry.level === need.level || need.level === "view" && ["edit", "approve", "export"].includes(entry.level)) &&
        (!need.tenant || entry.scope.kind === "TENANT") && (!need.scopes || need.scopes.includes(entry.scope.kind)));
      const need = routes[path]!.options.staticData!.access;
      if (!need || need === "signed-in") throw new Error(`Missing guarded contract: ${path}`);
      expect(accessRefusal(held, need) === null).toBe(requirements.every(readAdmits));
    });
  }
}

test("attendance record reads use one Cedar fact snapshot; schedule keeps its projected caller", () => {
  const records = source("attendance/rest/src/records.rs");
  for (const [handler, read] of [["days", "day_board"], ["month", "month_grid"], ["person_month", "person_month"]]) {
    expect(records).toMatch(new RegExp(`async fn ${handler}[\\s\\S]*?let c = read_scope\\(&p\\)[\\s\\S]*?\\.${read}_with_access\\(&c,[\\s\\S]*?access::load!\\(roster: org, actor\\)`));
  }
  expect(records).not.toContain("caller(&p, READ)");
  expect(source("attendance/rest/src/records_access.rs").match(/load_facts/g)).toHaveLength(1);
  expect(source("attendance/rest/src/schedule/mod.rs")).toMatch(/const READ: Feature = Feature::EmployeeDirectoryRead/);
  expect(source("attendance/rest/src/schedule/mod.rs")).toContain("if branch_ids.is_empty()");
  for (const op of ["GET /api/v1/attendance/month", "GET /api/v1/attendance/days", "GET /api/v1/attendance/people/{employee_id}/month"] as const)
    expect(operationAccess[op]).toEqual({ destinations: [{ domain: "attendance", level: "view" }, { domain: "hr_basic", level: "view" }] });
  expect(operationAccess["GET /api/v1/attendance/schedule/tree"]).toEqual({ domain: "hr_basic", level: "view", scopes: ["TENANT", "LEGAL_ENTITY", "WORKPLACE"] });
});

test("the exit list keeps the branch gate of a directory reader and opens to an exit line at its own scope", () => {
  expect(source("hr/adapter-postgres/src/exits/queries_service.rs")).toMatch(/fn list_exit_cases[\s\S]*?ExitReach::of\(tx, &reader\)/);
  expect(source("hr/adapter-postgres/src/authz.rs")).toMatch(/fn authorize_hr_scoped[\s\S]*?authorize_capability\(principal, action\)/);
  expect(source("hr/adapter-postgres/src/exits/queries.rs")).toMatch(/fn of\([\s\S]*?authorize_hr_scoped\(principal, Feature::EmployeeDirectoryRead\)/);
  expect(operationAccess["GET /api/v1/hr/exit-cases"]).toEqual({ destinations: [
    { domain: "hr_basic", level: "view", scopes: operationAccess["GET /api/v1/attendance/schedule/tree"].scopes },
    { domain: "exit", level: "view" },
  ] });
});

test("current organization chart admits department readers while adjacent organization reads stay confined", () => {
  expect(source("entity/rest/src/auth.rs")).toMatch(/Need::Read => Feature::OrgChangeRead/);
  expect(source("entity/rest/src/handlers.rs")).toMatch(/fn list_entities[\s\S]*?Need::Read, Target::Tenant/);
  expect(source("orgchange/rest/src/org_units.rs")).toMatch(/fn list_org_units[\s\S]*?allow_read\(&p\)/);
  expect(source("orgchange/rest/src/access.rs")).toMatch(/authorize_capability\(p, Action::new\(feature\)\)/);
  const decision = source("platform/authz/src/decide.rs");
  expect(decision).toMatch(/None => \{\s*if !has_branch_scope\(principal\) \{\s*return Err\(KernelError::forbidden/);
  expect(decision).toMatch(/fn has_branch_scope\(principal: &Principal\) -> bool \{\s*!principal\.branch_scope\.is_empty\(\)/);
  expect(operationAccess["GET /api/v1/org-structure"]).toEqual({ domain: "org", level: "view" });
  expect(source("entity/rest/src/department_chart.rs")).toContain(".permitted_department_placements(");
  for (const op of ["GET /api/v1/legal-entities", "GET /api/v1/org-changes", "GET /api/v1/org-structure/batches"] as const) {
    expect(operationAccess[op]).toEqual({ domain: "org", level: "view", scopes: ["TENANT", "LEGAL_ENTITY", "WORKPLACE"] });
  }
});

test("payroll reference uses the generated entity pay:view contract", () => {
  expect(operationAccess).toHaveProperty("GET /api/v1/payroll/reference/rates", { domain: "pay", level: "view", scopes: ["TENANT", "LEGAL_ENTITY", "WORKPLACE"] });
});

test.each(SETTINGS_VIEWS)("$to hub summary shares its destination read path", view => {
  expect(queryPath(view.summary)).toBe(routeReads[view.to].reads[0].slice(4));
});

test("overtime attestations are written with a right of their own", () => {
  expect(operationAccess[alternativeRouteReads["/settings/overtime"]].destinations).toEqual([{ domain: "settings", level: "view" }, { domain: "attendance", level: "view" }]);
  expect(operationAccess["POST /api/v1/settings/overtime-attestations"].destinations).toEqual([
    { domain: "settings", level: "edit" }, { domain: "attendance", level: "approve" },
  ]);
});

test.each(Object.entries(alternativeRouteReads))("%s: either enforced scope read grants entry", (path, get) => {
  const need = routes[path]!.options.staticData!.access!;
  expect(need).toEqual(operationAccess[get]);
  if (need === "signed-in") throw new Error("Missing read guard");
  for (const { domain, level } of operationAccess[get].destinations) {
    for (const kind of scopeKinds) {
      const access = { is_ops: false, entries: [{ domain, level, enforcement: "ENFORCED", scope: { kind } }] } as AccessEffective;
      expect(accessRefusal(access, need)).toBeNull();
      access.entries[0]!.enforcement = "REVOKED";
      expect(accessRefusal(access, need)).toBe("access_denied");
    }
  }
});
