// SPDX-License-Identifier: LicenseRef-Proprietary
import { createRouter } from "@tanstack/react-router";
import { expect, test } from "vitest";
import { routeTree } from "./tree";
import { operationAccess } from "../reference/authz/domain/operation-access";

for (const path of ["/payroll", "/payroll/reference"]) test(`${path} declares pay read access`, () => {
  const router = createRouter({ routeTree });
  const route = Object.values(router.routesById).find(candidate => candidate.fullPath === path);
  expect(route?.options.staticData?.access).toEqual(path === "/payroll"
    ? operationAccess["GET /api/v1/payroll/runs"]
    : operationAccess["GET /api/v1/payroll/reference/rates"]);
});

test("/payroll/setup declares its generated read and create requirements", () => {
  const router = createRouter({ routeTree });
  const route = Object.values(router.routesById).find(candidate => candidate.fullPath === "/payroll/setup");
  expect(route?.options.staticData?.access).toEqual({ allOf: [
    operationAccess["GET /api/v1/payroll/pay-groups"],
    operationAccess["POST /api/v1/payroll/pay-groups"],
  ] });
});

test("run creation declares its generated preview and command requirements", () => {
  const router = createRouter({ routeTree });
  const route = Object.values(router.routesById).find(candidate => String(candidate.fullPath) === "/payroll/runs/new");
  expect(route?.options.staticData?.access).toEqual({ allOf: [
    operationAccess["GET /api/v1/payroll/pay-groups"],
    operationAccess["GET /api/v1/payroll/runs/preview"],
  ] });
  expect(operationAccess["POST /api/v1/payroll/runs"]).toEqual(operationAccess["GET /api/v1/payroll/runs/preview"]);
});
test("the run page declares the generated register read independently of group setup", () => {
  const router = createRouter({ routeTree });
  const route = Object.values(router.routesById).find(candidate => candidate.fullPath === "/payroll/runs/$id");
  expect(route?.options.staticData?.access).toEqual(operationAccess["GET /api/v1/payroll/runs/{id}"]);
  expect(operationAccess["GET /api/v1/payroll/runs/{id}"]).toEqual({ domain: "pay", level: "view" });
  expect(operationAccess["GET /api/v1/payroll/pay-groups"].scopes).not.toContain("DEPARTMENT");
});

test("employee payroll declares the generated draft and wage requirements", () => {
  const router = createRouter({ routeTree });
  const route = Object.values(router.routesById).find(candidate => String(candidate.fullPath) === "/payroll/employees/$employeeId");
  expect(route?.options.staticData?.access).toEqual(operationAccess["GET /api/v1/payroll/employees/{employeeId}/payslip-draft"]);
});
