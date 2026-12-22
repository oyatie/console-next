// SPDX-License-Identifier: LicenseRef-Proprietary
import { createRouter } from "@tanstack/react-router";
import { expect, test } from "vitest";
import { routeTree } from "./tree";
import { operationAccess } from "../reference/authz/domain/operation-access";

/** The generated requirement for reads that all apply: identical ones collapse into one. */
function allOf(...needs: object[]) {
  const unique = [...new Map(needs.map(need => [JSON.stringify(need), need])).values()];
  return unique.length === 1 ? unique[0] : { allOf: unique };
}

for (const path of ["/payroll", "/payroll/reference"]) test(`${path} declares pay read access`, () => {
  const router = createRouter({ routeTree });
  const route = Object.values(router.routesById).find(candidate => candidate.fullPath === path);
  const groups = operationAccess["GET /api/v1/payroll/pay-groups"];
  expect(route?.options.staticData?.access).toEqual(path === "/payroll"
    ? allOf(groups, operationAccess["GET /api/v1/payroll/runs"])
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
test("the run page declares its generated detail and group requirements", () => {
  const router = createRouter({ routeTree });
  const route = Object.values(router.routesById).find(candidate => candidate.fullPath === "/payroll/runs/$id");
  expect(route?.options.staticData?.access).toEqual(allOf(
    operationAccess["GET /api/v1/payroll/runs/{id}"],
    operationAccess["GET /api/v1/payroll/pay-groups"],
  ));
});

test("employee payroll declares the generated draft and wage requirements", () => {
  const router = createRouter({ routeTree });
  const route = Object.values(router.routesById).find(candidate => String(candidate.fullPath) === "/payroll/employees/$employeeId");
  expect(route?.options.staticData?.access).toEqual(operationAccess["GET /api/v1/payroll/employees/{employeeId}/payslip-draft"]);
});
