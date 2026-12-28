// SPDX-License-Identifier: LicenseRef-Proprietary
import { createRouter } from "@tanstack/react-router";
import { Banknote, ShieldCheck } from "lucide-react";
import { expect, test } from "vitest";
import type { AccessEffective } from "../reference/authz/api";
import { accessRefusal } from "../reference/authz/domain/access";
import { routeTree } from "./tree";
import { activeLink, tenantNav } from "../shell/nav";
import { SETTINGS_VIEWS } from "../shell/settings-views";

const routes: Parameters<typeof tenantNav>[1] = createRouter({ routeTree }).routesByPath;
const access = (domain: string, level: string, kind = "TENANT", enforcement = "ENFORCED") => ({
  is_ops: false, entries: [{ grant_id: "held", domain, level, scope: { kind }, enforcement }],
}) as AccessEffective;
const links = (held?: AccessEffective, support = false, pathname = "/") => tenantNav(held, routes, support, { pathname }).flatMap(g => g.links.map(l => l.to));

const admin = { is_ops: true, entries: [] } as unknown as AccessEffective;
const roleFixtures = [admin, { is_ops: false, entries: [] } as unknown as AccessEffective,
  ...["org", "hr_basic", "access", "exceptions", "attendance", "exit", "audit"].flatMap(domain =>
    ["view", "edit", "approve", "export"].flatMap(level => ["TENANT", "LEGAL_ENTITY", "WORKPLACE", "DEPARTMENT"].map(kind => access(domain, level, kind)))),
];
const context = (pathname = "/", phase = "OPERATING", setupTargets?: readonly string[]) => ({ pathname, phase, setupTargets });
const menu = (pathname = "/", phase = "OPERATING", setupTargets?: readonly string[], held = admin, tree = routes) =>
  tenantNav(held, tree, false, context(pathname, phase, setupTargets));
const top = (groups: ReturnType<typeof tenantNav>) => groups.flatMap(g => g.links.map(l => l.to));

// Approvals and payroll show only with a modules answer, so these rows read every module as ready.
const allReady = ["org", "people", "attendance", "statutory", "access", "approvals", "payroll"].map(key => ({ key, ready: true, unblock: null }));
const live = (phase = "OPERATING", setupTargets?: readonly string[]) => ({ ...context("/", phase, setupTargets), modules: allReady });
const noGrants = { is_ops: false, entries: [] } as unknown as AccessEffective;
// The word each destination carries on the bar.
const WORD: Readonly<Record<string, string>> = {
  "/": "shell.link.todo",
  "/people/requests": "shell.link.requests",
  "/approvals": "shell.link.approvals",
  "/org": "shell.link.org",
  "/team": "shell.link.team",
  "/people/appointments": "shell.link.appointments",
  "/people/certificates": "shell.link.certificates",
  "/people": "shell.link.people",
  "/attendance": "shell.link.attendance",
  "/payroll": "shell.link.payroll",
  "/statutory": "shell.link.statutory",
  "/access": "shell.link.access",
  "/audit": "shell.link.audit",
  "/audit/support-access": "shell.link.audit",
  "/settings": "shell.link.settings",
};

test("a findings-only reader stays hidden from /audit/findings until the integrity-findings release toggle is enabled", () => {
  const nav = top(tenantNav(noGrants, routes, false, { ...live(), findings: true }));
  expect(nav).not.toContain("/audit/findings");
  expect(nav).not.toContain("/audit");
  expect(nav).not.toContain("/audit/evidence");
});

test("an evidence-only reader can enter Audit through the served vault", () => {
  const nav = (evidenceVault: boolean) => top(tenantNav(noGrants, routes, false, { ...live(), evidenceVault }));
  expect(nav(true)).toContain("/audit/evidence");
  expect(nav(true)).not.toContain("/audit");
  expect(nav(false)).not.toContain("/audit/evidence");
});

test.each([
  { viewer: "a full admin", held: admin, at: live(),
    bar: ["/", "/people", "/org", "/attendance", "/payroll", "/approvals", "/statutory", "/people/appointments", "/people/certificates", "/settings"] },
  { viewer: "an HR reader at DEPARTMENT", held: access("hr_basic", "view", "DEPARTMENT"), at: live(),
    bar: ["/", "/people", "/attendance", "/approvals", "/people/appointments", "/settings"] },
  { viewer: "a department pay reader", held: access("pay", "view", "DEPARTMENT"), at: live(),
    bar: ["/", "/payroll", "/approvals"] },
  { viewer: "a tenant-wide pay reader", held: access("pay", "view"), at: live(),
    bar: ["/", "/payroll", "/approvals"] },
  { viewer: "a workplace pay reader, served its workplaces' lines", held: access("pay", "view", "WORKPLACE"), at: live(),
    bar: ["/", "/payroll", "/approvals"] },
  { viewer: "an approver, employee or unlinked account with no grants", held: noGrants, at: live(),
    bar: ["/", "/approvals"] },
  { viewer: "a support approver with no grants", held: noGrants, support: true, at: live(),
    bar: ["/", "/approvals", "/audit/support-access"] },
  { viewer: "an admin in SETUP with checklist targets", held: admin, at: live("SETUP", ["/org/entities/new", "/access/roles/new"]),
    bar: ["/", "/org", "/attendance", "/access"] },
  { viewer: "an admin in SETUP with the default targets", held: admin, at: live("SETUP"),
    bar: ["/", "/people", "/org", "/attendance", "/access"] },
  { viewer: "an admin in SETUP with no targets", held: admin, at: live("SETUP", []),
    bar: ["/", "/attendance"] },
  { viewer: "a full admin whose modules read is refused", held: admin, at: context(),
    bar: ["/", "/people", "/org", "/attendance", "/statutory", "/people/appointments", "/people/certificates", "/settings"] },
  { viewer: "a full admin whose modules read faulted", held: admin, at: { ...context(), modules: null },
    bar: ["/", "/settings"] },
])("navigation entries per viewer: $viewer", ({ held, support = false, at, bar }) => {
  expect(tenantNav(held, routes, support, at).flatMap(g => g.links.map(({ to, label }) => ({ to, label }))))
    .toEqual(bar.map(to => ({ to, label: WORD[to] })));
});

test("server readiness locks a module it names a way to unblock, hides one it does not, and keeps destination permissions authoritative", () => {
  const modules: NonNullable<Parameters<typeof tenantNav>[3]>["modules"] = [{ key: "people", ready: false, unblock: "create_workplace" }, { key: "org", ready: true, unblock: null }];
  const bar = tenantNav(admin, routes, false, { ...context(), modules }).flatMap(g => g.links);
  // Locked in its place, so its module turning ready opens it there without moving the entries after it.
  expect(bar.find(l => l.to === "/people")?.locked).toBe("create_workplace");
  for (const path of ["/attendance", "/statutory"]) expect(top(tenantNav(admin, routes, false, { ...context(), modules }))).not.toContain(path);
  expect(top(tenantNav(admin, routes, false, { ...context(), modules }))).toContain("/org");
  expect(top(tenantNav({ is_ops: false, entries: [] } as unknown as AccessEffective, routes, false, { ...context(), modules }))).toEqual(["/"]);
});

test("an unavailable modules read retains setup and operating behavior", () => {
  expect(top(tenantNav(admin, routes, false, { ...context(), modules: undefined }))).toEqual(top(menu()));
  expect(top(tenantNav(admin, routes, false, { ...context("/", "SETUP", ["/org", "/access"]), modules: undefined }))).toEqual(["/", "/org", "/access"]);
});

test("SETUP follows non-blocked checklist targets, with safe destinations on a refused read", () => {
  expect(top(menu("/", "SETUP", ["/org", "/people", "/access"]))).toEqual(["/", "/people", "/org", "/access"]);
  expect(top(menu("/", "SETUP", ["/org/entities/new", "/access/roles/new"]))).toEqual(["/", "/org", "/access"]);
  expect(top(menu("/", "SETUP", undefined, access("org", "view")))).toEqual(["/", "/org"]);
  expect(top(menu("/", "SETUP", undefined))).toEqual(["/", "/people", "/org", "/access"]);
  expect(top(menu("/", "SETUP", []))).toEqual(["/"]);
});

test("OPERATING uses one group in board order with distinct icons and no standalone subviews", () => {
  const groups = tenantNav(admin, routes, false, live());
  expect(top(groups)).toEqual(["/", "/people", "/org", "/attendance", "/payroll", "/approvals", "/statutory", "/people/appointments", "/people/certificates", "/settings"]);
  expect(groups).toHaveLength(1);
  const entries = groups[0]!.links;
  const icons = entries.map(l => l.icon);
  expect(new Set(icons).size).toBe(icons.length);
  expect(entries.find(l => l.to === "/payroll")?.icon).toBe(Banknote);
  const auditFallback = tenantNav(noGrants, routes, true, live()).flatMap(g => g.links).find(l => l.to === "/audit/support-access");
  expect(auditFallback?.icon).toBe(ShieldCheck);
  expect(top(tenantNav(admin, routes, true, context()))).toHaveLength(8);
});

test("the notification center enters the bar only when released and served, and stays out of setup", () => {
  const released = new Set(["notification-center"]);
  const served = ["served_notification_center"] as const;
  expect(top(tenantNav(admin, routes, false, { ...live(), served }))).not.toContain("/notifications");
  expect(top(tenantNav(admin, routes, false, { ...live(), releases: released }))).not.toContain("/notifications");
  expect(top(tenantNav(admin, routes, false, { ...live(), served, releases: released })))
    .toEqual(["/", "/people", "/org", "/attendance", "/payroll", "/approvals", "/statutory", "/people/appointments", "/people/certificates", "/notifications", "/settings"]);
  expect(top(tenantNav(admin, routes, false, { ...live("SETUP"), served, releases: released }))).not.toContain("/notifications");
});

test.each([{ targets: undefined }, { targets: [] }, { targets: ["/org", "/people", "/access"] }])("a no-grant SETUP account sees only home with targets $targets", ({ targets }) => {
  const held = { is_ops: false, entries: [] } as unknown as AccessEffective;
  expect(top(menu("/", "SETUP", targets, held))).toEqual(["/"]);
});

test.each([
  ["/people/exits/x", "/people"],
  ["/people/appointments", "/people/appointments"],
  ["/team", "/people"],
  ["/people/requests", "/"],
  ["/inbox", "/"],
  ["/org/entities/x", "/org"],
  ["/org/history", "/org"],
  ["/access", "/settings"],
  ["/access/roles", "/settings"],
  ["/audit", "/settings"],
  ["/audit/support-access", "/settings"],
  ["/audit/evidence", "/settings"],
  ["/audit/findings", "/settings"],
  ["/audit/location-consents", "/settings"],
])("%s keeps its module current without expanding the rail", (pathname, current) => {
  const entries = menu(pathname).flatMap(g => g.links);
  expect(entries.every(l => !("children" in l))).toBe(true);
  expect(activeLink(pathname, entries)).toBe(current);
  expect(top(menu(pathname))).toEqual(top(menu()));
});

test.each([
  ["/access", "/access"],
  ["/access/roles", "/access"],
  ["/access/roles/new", "/access"],
  ["/people/requests", "/"],
  ["/people/period-locks", "/settings"],
  ["/settings/company-domain", "/settings"],
  ["/org/entities/new", "/org"],
])("in SETUP, %s lights %s while Access and Settings share the bar", (pathname, current) => {
  const entries = menu(pathname, "SETUP", ["/org", "/people", "/access", "/settings/company-domain"]).flatMap(g => g.links);
  expect(entries.map(l => l.to)).toEqual(["/", "/people", "/org", "/access", "/settings"]);
  expect(activeLink(pathname, entries)).toBe(current);
});

test("a no-grant requester reaches requests under home without a standalone requests bar entry", () => {
  const held = { is_ops: false, entries: [] } as unknown as AccessEffective;
  const entries = menu("/", "OPERATING", undefined, held).flatMap(g => g.links);
  expect(entries.map(l => l.to)).toEqual(["/"]);
  expect(activeLink("/people/requests", entries)).toBe("/");
});

test("only served modules appear, including the support approval exception", () => {
  const tree = { ...routes };
  delete tree["/org"];
  delete tree["/audit"];
  delete tree["/audit/support-access"];
  delete tree["/settings"];
  const entries = tenantNav(admin, tree, true, context()).flatMap(g => g.links);
  expect(entries.map(l => l.to)).not.toEqual(expect.arrayContaining(["/org", "/audit", "/audit/support-access", "/settings"]));
  expect(entries.every(l => !("children" in l))).toBe(true);
  expect(entries.map(l => l.to)).not.toContain("/org/entities");
});

test("loading links stay a fixed prefix when access and support finish in either order", () => {
  const pending = links();
  expect(pending).toEqual(["/"]);
  for (const held of roleFixtures) for (const support of [false, true]) {
    const ready = links(held, support);
    expect(ready.slice(0, pending.length)).toEqual(pending);
  }
});

test.each(["TENANT", "LEGAL_ENTITY", "WORKPLACE", "DEPARTMENT"])("HR readers at %s see only directory destinations their reads admit", kind => {
  expect(links(access("hr_basic", "view", kind), false, "/people")).toEqual(["/", "/people", "/attendance", "/people/appointments", "/settings"]);
});

test("an account manager or audit reader reaches settings without a directory grant", () => {
  expect(links(access("access", "edit"))).toEqual(["/", "/settings"]);
  expect(links(access("audit", "view"))).toEqual(["/", "/settings"]);
});

test("an exit writer gets the names their work is about", () => {
  const signedIn = links({ is_ops: false, entries: [] } as unknown as AccessEffective);
  expect(links(access("exit", "edit"))).toEqual([...signedIn, "/people"]);
});

test.each(["TENANT", "DEPARTMENT"])("attendance rights at %s open attendance and no staff card", kind => {
  expect(links(access("attendance", "view", kind))).toEqual(["/", "/attendance", "/settings"]);
  expect(links(access("attendance", "approve", kind), false, "/people")).not.toContain("/people");
});

test.each(["org", "hr_basic", "access", "exceptions", "attendance", "exit", "audit"])("navigation agrees with every destination's requirement for %s", domain => {
  const all = [...new Set(["/org", "/people"].flatMap(path => links(admin, false, path)))];
  for (const level of ["view", "edit", "approve", "export"]) for (const kind of ["TENANT", "DEPARTMENT"]) {
    const held = access(domain, level, kind);
    for (const path of all) {
      const need = routes[path]!.options.staticData!.access!;
      expect(links(held, false, path).includes(path), `${path}: ${level} ${kind}`).toBe(need === "signed-in" || accessRefusal(held, need) === null);
    }
  }
});

test("tenant-only links and unenforced entries do not appear", () => {
  expect(links(access("exceptions", "edit", "DEPARTMENT"), false, "/settings")).not.toContain("/people/period-locks");
  expect(links(access("exceptions", "edit"), false, "/settings")).toContain("/settings");
  expect(links(access("org", "view", "TENANT", "REVOKED"))).not.toContain("/org");
  expect(links(access("org", "view", "DEPARTMENT", "REVOKED"))).not.toContain("/org");
  for (const kind of ["TENANT", "LEGAL_ENTITY", "WORKPLACE", "DEPARTMENT"]) expect(links(access("org", "view", kind))).toContain("/org");
});

test.each([false, true])("every permitted rail module is reachable for each role fixture (future routes: %s)", future => {
  const tree: typeof routes = future ? { ...routes,
    "/inbox": { options: { staticData: { access: { domain: "hr_basic", level: "view" } } } },
    "/settings": { options: { staticData: { access: { domain: "access", level: "edit", tenant: true } } } },
  } : routes;
  const destinations = [...new Set(Object.keys(tree).flatMap(pathname =>
    tenantNav(admin, tree, true, context(pathname)).flatMap(g => g.links.map(l => l.to))))];
  for (const held of roleFixtures) for (const support of [false, true]) {
    const reachable = new Set(destinations.flatMap(pathname => tenantNav(held, tree, support, context(pathname))
      .flatMap(g => g.links.map(l => l.to))));
    for (const path of destinations) {
      const need = tree[path]!.options.staticData!.access!;
      const permitted = path === "/audit/support-access" ? support : need === "signed-in" || accessRefusal(held, need) === null;
      expect(reachable.has(path), `${path}: ${JSON.stringify(held)} support=${support}`).toBe(permitted);
    }
  }
});

test("support approval still uses its server realm decision", () => {
  expect(links({ is_ops: false, entries: [] } as unknown as AccessEffective, true)).toContain("/audit/support-access");
  expect(links(undefined, true)).toEqual(links());
  expect(links()).not.toContain("/audit/support-access");
});

test("only the deepest navigation destination is active", () => {
  const all = menu().flatMap(g => g.links);
  expect(activeLink("/people/period-locks", all)).toBe("/settings");
  expect(activeLink("/people/exits/record", all)).toBe("/people");
  expect(activeLink("/people/person", all)).toBe("/people");
  expect(activeLink("/org/changes/record", all)).toBe("/org");
  expect(activeLink("/", all)).toBeUndefined();
});

test.each(SETTINGS_VIEWS)("settings owns the location cue for $to and its detail screens", ({ to }) => {
  const entries = menu().flatMap(g => g.links);
  expect(activeLink(to, entries)).toBe("/settings");
  expect(activeLink(`${to}/record`, entries)).toBe("/settings");
  expect(activeLink(`${to}-other`, entries)).toBe(to.startsWith("/people/") ? "/people" : "/settings");
});

test("an absent settings entry cannot be highlighted by a settings destination", () => {
  expect(activeLink("/people/period-locks", [{ to: "/people" }])).toBe("/people");
});

test.each(SETTINGS_VIEWS)("$to follows its entry's destination rather than a settings path literal", ({ to }) => {
  const entries = [{ to: "/people" }, { to: "/preferences", views: SETTINGS_VIEWS }];
  expect(activeLink(to, entries)).toBe("/preferences");
  expect(activeLink(`${to}/record`, entries)).toBe("/preferences");
  expect(activeLink("/people/exits/record", entries)).toBe("/people");
});


test.each(["/people", "/people/exits/x", "/org/entities/x", "/settings"])("%s keeps the rail flat and highlights its module", pathname => {
  const entries = menu(pathname).flatMap(g => g.links);
  expect(entries.every(l => !("children" in l))).toBe(true);
  expect(entries.map(l => l.to)).not.toEqual(expect.arrayContaining(["/people/exits", "/org/entities", "/people/period-locks"]));
});
