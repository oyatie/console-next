// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import { tenantNav } from "./nav";
import { AT, user } from "../../../../e2e/mock/fixtures";
const routes = {
  "/approvals": { options: { staticData: { access: "signed-in" as const } } },
  "/payroll": { options: { staticData: { access: { domain: "pay", level: "view" as const } } } },
};
const access = { account_id: user.id, is_ops: true, phase: "OPERATING" as const, as_of: AT, entries: [] };
test("payroll needs explicit server readiness, even when the modules read is absent", () => {
  const links = (modules?: { key: "payroll"; ready: boolean; unblock: null }[]) => tenantNav(access, routes, false, { pathname: "/", modules }).flatMap(hub => hub.links);
  expect(links()).toEqual([]);
  expect(links([])).toEqual([]);
  expect(links([{ key: "payroll", ready: false, unblock: null }])).toEqual([]);
  expect(links([{ key: "payroll", ready: true, unblock: null }]).map(link => link.to)).toEqual(["/payroll"]);
  expect(tenantNav(undefined, routes, false, { pathname: "/", modules: [{ key: "payroll", ready: true, unblock: null }] })).toEqual([]);
});

test("approvals stays hidden until the server explicitly readies its own module", () => {
  const links = (modules?: { key: string; ready: boolean; unblock: null }[]) => tenantNav(access, routes, false, { pathname: "/", modules }).flatMap(hub => hub.links.map(link => link.to));
  expect(links()).not.toContain("/approvals");
  expect(links([])).not.toContain("/approvals");
  expect(links([{ key: "approvals", ready: false, unblock: null }])).not.toContain("/approvals");
  expect(links([{ key: "approvals", ready: true, unblock: null }])).toContain("/approvals");
});

test("attendance is offered during setup once the server readies it, before go-live", () => {
  const setupRoutes = { ...routes, "/attendance": { options: { staticData: { access: "signed-in" as const } } }, "/org": { options: { staticData: { access: "signed-in" as const } } } };
  const setup = { ...access, phase: "SETUP" as const };
  const nav = (modules?: { key: string; ready: boolean; unblock: string | null }[] | null) =>
    tenantNav(setup, setupRoutes, false, { pathname: "/", phase: "SETUP", setupTargets: ["/org"], modules: modules as never }).flatMap(hub => hub.links);
  const links = (modules?: Parameters<typeof nav>[0]) => nav(modules).filter(link => !link.held).map(link => link.to);
  expect(links([{ key: "org", ready: true, unblock: null }, { key: "attendance", ready: true, unblock: null }])).toEqual(["/org", "/attendance"]);
  expect(links([{ key: "attendance", ready: false, unblock: "register_employee" }])).not.toContain("/attendance");
  // Listed but not ready, it holds its place in the bar, never a destination; unlisted, it holds nothing.
  expect(nav([{ key: "attendance", ready: false, unblock: "register_employee" }]).filter(link => link.held).map(link => link.to)).toEqual(["/attendance"]);
  expect(nav([{ key: "org", ready: true, unblock: null }]).some(link => link.held)).toBe(false);
  // An unanswered or failed readiness read never offers it during setup.
  expect(links()).not.toContain("/attendance");
  expect(links(null)).not.toContain("/attendance");
  // Setup-only narrowing still hides every other module.
  expect(links([{ key: "org", ready: true, unblock: null }, { key: "statutory", ready: true, unblock: null }, { key: "payroll", ready: true, unblock: null }])).toEqual(["/org"]);
});
