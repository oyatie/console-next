// SPDX-License-Identifier: LicenseRef-Proprietary
import { createRouter, type StaticDataRouteOption } from "@tanstack/react-router";
import { expect, test } from "vitest";
import { routeTree } from "./tree";
import { accessRefusal } from "../reference/authz/domain/access";
import { screenAccess } from "../../../../e2e/mock/fixtures";
import { canOpenOvertimeSettings, SETTINGS_VIEWS, settingsRequirement, settingsViews } from "../shell/settings-views";

const router = createRouter({ routeTree });
const routes = Object.values(router.routesByPath);
const paths = (access: ReturnType<typeof screenAccess>) => settingsViews(routes, access, new Set(["hr-custom-fields"])).map(row => row.to);

test("tenant operator sees all four existing settings pages; unknown access shows none", () => {
  expect(paths({ ...screenAccess("/"), is_ops: true })).toEqual(SETTINGS_VIEWS.map(row => row.to));
  expect(settingsViews(routes, undefined, new Set())).toEqual([]);
});

test.each(SETTINGS_VIEWS)("$to derives visibility from its own served route requirement", view => {
  const access = screenAccess(view.to);
  expect(paths(access).includes(view.to)).toBe(view.to !== "/settings/company-domain");
    const without = routes.filter(route => route.fullPath !== view.to);
  expect(settingsViews(without, { ...access, is_ops: true }, new Set(["hr-custom-fields"])).some(row => row.to === view.to)).toBe(false);
});

test("branch HR sees job titles and card fields; tenant HR may also open numbering; no grant sees no rows", () => {
  const branch = screenAccess("/people/job-titles");
  for (const entry of branch.entries) entry.scope.kind = "WORKPLACE";
  expect(paths(branch)).toEqual(["/people/job-titles", "/people/roster-fields"]);
  for (const entry of branch.entries) entry.level = "edit";
  expect(paths(branch)).toEqual(["/people/job-titles", "/people/roster-fields"]);
  expect(paths(screenAccess("/people/numbering"))).toEqual(["/people/numbering", "/people/job-titles", "/people/roster-fields"]);
  expect(paths(screenAccess("/"))).toEqual([]);
});

test("card fields are no row until they are released, nor while the released names are unread", () => {
  const operator = { ...screenAccess("/"), is_ops: true };
  for (const releases of [undefined, new Set<string>(), new Set(["notification-center"])]) {
    expect(settingsViews(routes, operator, releases).map(row => row.to)).toEqual(SETTINGS_VIEWS.map(row => row.to).filter(to => to !== "/people/roster-fields"));
  }
});

test("the route guard opens the hub exactly when at least one served destination opens", () => {
  const need = router.routesByPath["/settings"].options.staticData!.access;
  expect(need).toEqual(settingsRequirement(routes));
  for (const access of [screenAccess("/"), ...SETTINGS_VIEWS.map(view => screenAccess(view.to)), { ...screenAccess("/"), is_ops: true }]) {
    expect(need !== "signed-in" && accessRefusal(access, need!) === null).toBe(paths(access).length > 0);
  }
  for (const is_ops of [false, true]) expect(accessRefusal({ ...screenAccess("/"), is_ops }, settingsRequirement([]))).toBe("access_denied");
});

test("changing a destination's requirement changes both visibility and the hub guard", () => {
  // Both destinations a branch HR person opens move to another domain.
  const moved = ["/people/job-titles", "/people/roster-fields"];
  const changed = routes.map(route => moved.includes(route.fullPath) ? { options: { path: route.fullPath, staticData: { access: { domain: "org", level: "view" } } as StaticDataRouteOption } } : route);
  const branch = screenAccess("/people/job-titles");
  expect(settingsViews(changed, branch, new Set(["hr-custom-fields"]))).toEqual([]);
  expect(accessRefusal(branch, settingsRequirement(changed))).toBe("access_denied");
});

test("prepared, revoked and explicitly refused view rows cannot open the hub", () => {
  const access = screenAccess("/people/job-titles");
  for (const enforcement of ["PREPARED", "REVOKED", "SCOPE_UNAVAILABLE"] as const) {
    const refused = { ...access, entries: access.entries.map(entry => ({ ...entry, enforcement })) };
    expect(paths(refused)).toEqual([]);
    expect(accessRefusal(refused, settingsRequirement(routes))).toBe("access_denied");
  }
});

test("scoped attendance opens the mounted confirmation link and Settings hub", () => {
  const access = screenAccess("/people/job-titles");
  for (const row of access.entries) { row.domain = "attendance"; row.scope.kind = "LEGAL_ENTITY"; }
  expect(paths(access)).toEqual([]);
  expect(canOpenOvertimeSettings(routes, access)).toBe(true);
  expect(accessRefusal(access, settingsRequirement(routes))).toBeNull();
  const without = routes.filter(route => route.fullPath !== "/settings/overtime");
  expect(canOpenOvertimeSettings(without, access)).toBe(false);
  expect(accessRefusal(access, settingsRequirement(without))).toBe("access_denied");
});
