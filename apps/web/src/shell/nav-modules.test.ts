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
  const links = (modules?: { key: string; ready: boolean; unblock: string | null }[] | null) =>
    tenantNav(setup, setupRoutes, false, { pathname: "/", phase: "SETUP", setupTargets: ["/org"], modules: modules as never }).flatMap(hub => hub.links.filter(link => !link.locked).map(link => link.to));
  expect(links([{ key: "org", ready: true, unblock: null }, { key: "attendance", ready: true, unblock: null }])).toEqual(["/org", "/attendance"]);
  expect(links([{ key: "attendance", ready: false, unblock: "register_employee" }])).not.toContain("/attendance");
  // Listed as not ready with the server's reason, it stands locked in its place, never a destination; without a reason,
  // or unlisted, it is not drawn.
  const locked = (modules: Parameters<typeof links>[0]) => tenantNav(setup, setupRoutes, false, { pathname: "/", phase: "SETUP", setupTargets: ["/org"], modules: modules as never })
    .flatMap(hub => hub.links).filter(link => link.locked).map(link => [link.to, link.locked]);
  expect(locked([{ key: "attendance", ready: false, unblock: "register_employee" }])).toEqual([["/attendance", "register_employee"]]);
  expect(locked([{ key: "attendance", ready: false, unblock: null }])).toEqual([]);
  expect(locked([{ key: "org", ready: true, unblock: null }])).toEqual([]);
  // Operating, any module the server names a way to unblock stands locked in its place too.
  expect(tenantNav({ ...setup, phase: "OPERATING" as const }, setupRoutes, false, { pathname: "/", phase: "OPERATING", modules: [{ key: "attendance", ready: false, unblock: "register_employee" }] as never })
    .flatMap(hub => hub.links).filter(link => link.locked).map(link => [link.to, link.locked])).toEqual([["/attendance", "register_employee"]]);
  // An unanswered or failed readiness read never offers it during setup.
  expect(links()).not.toContain("/attendance");
  expect(links(null)).not.toContain("/attendance");
  // Setup-only narrowing still hides every other module.
  expect(links([{ key: "org", ready: true, unblock: null }, { key: "statutory", ready: true, unblock: null }, { key: "payroll", ready: true, unblock: null }])).toEqual(["/org"]);
});
