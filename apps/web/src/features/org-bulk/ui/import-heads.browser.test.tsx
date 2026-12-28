// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, beforeEach, test } from "vitest";
import { expect, type Route } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { dropRoutes, openBrowserTestPage, startHarness } from "../../../lib/browser-test";

// A first setup adds its departments, then its people, then the same sheet again for the heads. That last time every
// unit stands already: its head and code are changes, and nothing is applied before each head has been looked up.
const HARNESS_CODE = `
import { createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { createHashHistory, createRootRoute, createRoute, createRouter, RouterProvider } from '@tanstack/react-router';
import { configure } from '@console/api';
import { loadCatalog } from '@console/i18n';
import { ImportConsole } from '/apps/web/src/features/org-bulk/ui/import-console.tsx';
configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => null, create: async () => null } });
await loadCatalog('ko');
const root = createRootRoute();
const page = createRoute({ getParentRoute: () => root, path: '/org/import', component: ImportConsole });
const router = createRouter({ routeTree: root.addChildren([page]), history: createHashHistory() });
createRoot(document.getElementById('root')).render(
  createElement(QueryClientProvider, { client: new QueryClient({ defaultOptions: { queries: { retry: false } } }) },
    createElement(RouterProvider, { router })));
`;
const KIM = { employee_id: "P1", name: "Kim", since: null, concurrent: false };
const node = (kind: string, id: string, name: string, more: object = {}) => ({ kind, id, name, version: 3, headcount: 0, direct_headcount: 0, dispatched_headcount: 0, chips: [], children: [], ...more });

let h: Awaited<ReturnType<typeof startHarness>>;
beforeAll(async () => {
  await loadCatalog("ko");
  h = await startHarness("org-import-heads", HARNESS_CODE);
}, 60_000);
afterAll(() => h?.close());

let site: object;
/** What each look-up asked for, how it is answered, and what was written. */
let asked: string[][];
let lookUp: (route: Route, numbers: string[]) => unknown;
let written: { path: string; body: Record<string, unknown>; key?: string }[];
/** The refusals of a write, by the end of its path, and the write whose first answer is lost. */
let refused: Record<string, { field: string; code: string }>;
let lost: string | undefined;
const found = (route: Route, numbers: string[]) => route.fulfill({ json: { items: numbers.map((n) => ({ id: `P${n}`, name: `Person ${n}`, employee_number: n })) } });
beforeEach(async () => {
  [asked, written, refused, lost, lookUp] = [[], [], {}, undefined, found];
  await dropRoutes(h.page);
  await h.page.route("**/api/v1/**", (route) => route.fulfill({ json: { items: [] } }));
  await h.page.route("**/api/v1/org-structure", (route) => route.fulfill({ json: { phase: "SETUP", unplaced: [], entities: [node("LEGAL_ENTITY", "E1", "Demo Co.", { children: [site] })] } }));
  await h.page.route("**/api/v1/legal-entities", (route) => route.fulfill({ json: { items: [{ id: "E1", biz_kind: "CORPORATION", needs_confirmation: false, current: { name: "Demo Co." }, workplaces: [], registrations: [] }] } }));
  await h.page.route("**/api/v1/employees?*", (route) => {
    const numbers = new URL(route.request().url()).searchParams.getAll("employee_number").flatMap((x) => x.split(","));
    asked.push(numbers);
    return lookUp(route, numbers);
  });
  await h.page.route(/\/api\/v1\/(org-structure\/batches|workplaces)/, (route) => {
    const [path, body] = [new URL(route.request().url()).pathname.replace("/api/v1/", ""), route.request().postDataJSON() as Record<string, unknown>];
    if (route.request().method() === "GET") return route.fulfill({ json: { items: [] } });
    written.push({ path, body, key: route.request().headers()["idempotency-key"] });
    const last = path.split("/").at(-1)!;
    if (lost === last) {
      lost = undefined;
      return route.fulfill({ status: 502, body: "" });
    }
    const why = refused[last];
    if (why) return route.fulfill({ status: 422, json: { error: { code: "validation", message: "validation", errors: [why] } } });
    return route.fulfill({ json: path.startsWith("workplaces") ? { record: {}, change_mode: "SETUP" } : { batch_id: "B1", units: [] } });
  });
});

const button = (name: string) => h.page.getByRole("button", { name, exact: true });
const sent = () => written.map(({ path, body }) => ({ path, body }));
async function undo(said = t("orgBulk.undone")) {
  await button(t("orgBulk.undo")).click();
  await expect(h.page.getByRole("status").filter({ hasText: said })).toBeVisible();
}
const foot = () => h.page.locator("#import-foot");
async function preview(rows: string[][]) {
  await h.page.goto("about:blank");
  await openBrowserTestPage(h.page, `${h.url}#/org/import`, h.page.locator("input[type=file]"));
  const csv = [["workplace", "department", "department code", "head employee number"], ...rows].map((r) => r.join(",")).join("\n");
  await h.page.locator("input[type=file]").setInputFiles({ name: "org.csv", mimeType: "text/csv", buffer: Buffer.from(csv) });
  await button(t("orgBulk.import.next.values")).click();
  await button(t("orgBulk.import.next.preview")).click();
}

const many = Array.from({ length: 501 }, (_, i) => `D${i + 1}`);
test("heads are looked up in portions, and the apply waits until every portion is read", async () => {
  site = node("WORKPLACE", "W1", "Main", { children: many.map((id) => node("DEPARTMENT", id, `Team ${id}`)) });
  const held: Route[] = [];
  lookUp = (route, numbers) => (numbers.length === 500 ? found(route, numbers) : held.push(route));
  await preview(many.map((id, i) => ["Main", `Team ${id}`, "", String(i + 1)]));
  const apply = button(t("orgBulk.import.apply", { count: 501 }));
  await expect(foot()).toHaveText(t("orgBulk.import.previewFoot.heads", { count: 501, failed: "no" }));
  await expect(button(t("orgBulk.import.apply", { count: 0 }))).toHaveAttribute("aria-disabled", "true");
  await expect.poll(() => asked.map((a) => a.length)).toEqual([500, 1]);

  await held.pop()!.fulfill({ status: 500, json: { error: { code: "internal", message: "internal" } } });
  await expect(foot()).toHaveText(t("orgBulk.import.previewFoot.heads", { count: 501, failed: "yes" }));
  lookUp = found;
  await button(t("orgBulk.import.headsRetry")).click();
  await expect(foot()).toHaveText(t("orgBulk.import.previewFoot.changes", { count: 501 }));
  await apply.click();
  await expect(h.page.getByRole("status").filter({ hasText: t("orgBulk.import.doneChanges", { count: 501 }) })).toBeVisible();
  const ops = written.find((w) => w.path === "org-structure/batches")!.body.ops as object[];
  expect(ops).toHaveLength(501);
  expect(ops[500]).toEqual({ op: "SET_DETAILS", org_unit_id: "D501", expected_version: 3, code: null, head_employee_id: "P501" });
}, 60_000);

test("another head is shown beside the present one and can be left, and one undo takes the rest back", async () => {
  refused = { code: { field: "code", code: "code_taken" } };
  site = node("WORKPLACE", "W1", "Main", { head: KIM, children: [node("DEPARTMENT", "D1", "Sales", { head: KIM, code: "S" }), node("DEPARTMENT", "D2", "Finance")] });
  await preview([["Main", "", "M", "2"], ["Main", "Sales", "S-1", "2"], ["Main", "Finance", "", "2"]]);
  const change = (field: string, from: string, to: string) => t("orgBulk.plan.change", { field, had: from ? "yes" : "no", from, to });
  const sales = h.page.getByRole("checkbox", { name: change("dept_head", "Kim", "Person 2 (2)") });
  await expect(sales).toBeChecked();
  await expect(h.page.getByRole("checkbox", { name: change("workplace_head", "Kim", "Person 2 (2)") })).toBeChecked();
  await expect(h.page.getByText(change("dept_head", "", "Person 2 (2)"), { exact: true })).toBeVisible();
  await sales.uncheck();
  await button(t("orgBulk.import.apply", { count: 3 })).click();

  // The workplace's code is refused: its head and the departments stand, and the receipt names what was not saved.
  const receipt = h.page.getByRole("status").filter({ hasText: t("orgBulk.import.doneChanges", { count: 3 }) });
  await expect(receipt).toBeVisible();
  await expect(h.page.getByText(t("orgBulk.import.unwritten", { name: "Main", field: "code" }))).toBeVisible();
  await expect(h.page.getByText(t("orgBulk.refusal.code_taken"))).toBeVisible();
  expect(sent()).toEqual([
    { path: "org-structure/batches", body: { ops: [
      { op: "SET_DETAILS", org_unit_id: "D1", expected_version: 3, code: "S-1", head_employee_id: "P1" },
      { op: "SET_DETAILS", org_unit_id: "D2", expected_version: 3, code: null, head_employee_id: "P2" },
    ] } },
    { path: "workplaces/W1/head", body: { head_employee_id: "P2" } },
    { path: "workplaces/W1/code", body: { code: "M" } },
  ]);
  written.length = 0;
  site = node("WORKPLACE", "W1", "Main", { head: { ...KIM, employee_id: "P2" } });
  await undo();
  expect(sent()).toEqual([{ path: "org-structure/batches/B1/undo", body: null }, { path: "workplaces/W1/head", body: { head_employee_id: "P1" } }]);
}, 60_000);

test("undoing leaves a workplace's code somebody has set since, and names it", async () => {
  site = node("WORKPLACE", "W1", "Main", { head: KIM, code: "A" });
  await preview([["Main", "", "M", "2"]]);
  await button(t("orgBulk.import.apply", { count: 1 })).click();
  await expect(h.page.getByRole("status").filter({ hasText: t("orgBulk.import.doneChanges", { count: 1 }) })).toBeVisible();
  written.length = 0;
  site = node("WORKPLACE", "W1", "Main", { head: { ...KIM, employee_id: "P2" }, code: "THEIRS" });
  await undo(t("orgBulk.undoneInPart", { count: 1 }));
  await expect(h.page.getByText(t("orgBulk.undoLeft.changed", { name: "Main", field: "code" }))).toBeVisible();
  expect(sent()).toEqual([{ path: "workplaces/W1/head", body: { head_employee_id: "P1" } }]);
}, 60_000);

test("a lost answer about a workplace is no refusal: the same writes are sent again under their keys", async () => {
  lost = "code";
  await h.page.route("**/api/v1/requests/*", (route) => route.fulfill({ status: 404, json: { error: { code: "request_not_found", message: "request_not_found" } } }));
  site = node("WORKPLACE", "W1", "Main");
  await preview([["Main", "", "M", "2"]]);
  await button(t("orgBulk.import.apply", { count: 1 })).click();
  await button(t("requestOutcome.check")).click();
  await expect(h.page.getByRole("status").filter({ hasText: t("orgBulk.import.doneChanges", { count: 1 }) })).toBeVisible();
  await expect(h.page.getByText(t("orgBulk.import.unwritten", { name: "Main", field: "code" }))).toHaveCount(0);
  expect(written).toHaveLength(4);
  expect(written.slice(2)).toEqual(written.slice(0, 2));
}, 60_000);

test("a workplace's head and code that are both refused are named, and nothing is reported as applied", async () => {
  refused = { head: { field: "head_employee_id", code: "head_unavailable" }, code: { field: "code", code: "code_taken" } };
  site = node("WORKPLACE", "W1", "Main");
  await preview([["Main", "", "M", "2"]]);
  await button(t("orgBulk.import.apply", { count: 1 })).click();
  for (const field of ["head", "code"]) await expect(h.page.getByText(t("orgBulk.import.unwritten", { name: "Main", field }))).toBeVisible();
  await expect(button(t("orgBulk.import.apply", { count: 1 }))).toBeVisible();
}, 60_000);

test("a department whose head is not registered yet can be added without one", async () => {
  site = node("WORKPLACE", "W1", "Main");
  lookUp = (route) => route.fulfill({ json: { items: [] } });
  await preview([["Main", "Sales", "", "7"]]);
  await expect(h.page.getByText(t("orgBulk.import.error.headUnknown", { line: 2, name: "7" }))).toBeVisible();
  await button(t("orgBulk.import.headless", { count: 1 })).click();
  await button(t("orgBulk.import.apply", { count: 1 })).click();
  await expect(h.page.getByRole("status").filter({ hasText: t("orgBulk.import.done", { sites: 0, depts: 1, changes: 0 }) })).toBeVisible();
  expect(written[0]!.body.ops).toEqual([{ op: "CREATE", ref: "e0:u1", name: "Sales", workplace_id: "W1" }]);
}, 60_000);

test("another choice of columns asks again about the heads nobody is", async () => {
  site = node("WORKPLACE", "W1", "Main");
  lookUp = (route) => route.fulfill({ json: { items: [] } });
  await preview([["Main", "Sales", "", "7"]]);
  await button(t("orgBulk.import.headless", { count: 1 })).click();
  for (let i = 0; i < 2; i++) await button(t("orgBulk.import.prev")).click();
  await h.page.getByRole("combobox", { name: t("orgBulk.import.roleFor", { header: "department code" }) }).selectOption("skip");
  await button(t("orgBulk.import.next.values")).click();
  await button(t("orgBulk.import.next.preview")).click();
  await expect(h.page.getByText(t("orgBulk.import.error.headUnknown", { line: 2, name: "7" }))).toBeVisible();
}, 60_000);

test("a code another department has is refused by the name of the department", async () => {
  refused = { batches: { field: "ops[1].code", code: "code_taken" } };
  site = node("WORKPLACE", "W1", "Main", { children: ["Sales", "Finance", "HR"].map((name, i) => node("DEPARTMENT", `D${i}`, name, { code: `C${i}` })) });
  await preview([["Main", "Sales", "S", ""], ["Main", "Finance", "F", ""], ["Main", "HR", "H", ""]]);
  await button(t("orgBulk.import.apply", { count: 3 })).click();
  const message = (name: string) => h.page.getByText(`${name}: ${t("orgBulk.refusal.code_taken")}`);
  await expect(message("Finance")).toBeVisible();
  // Leaving that code takes the unit off the list, and the message still names it.
  await h.page.getByRole("checkbox", { name: t("orgBulk.plan.change", { field: "code", had: "yes", from: "C1", to: "F" }) }).uncheck();
  await expect(button(t("orgBulk.import.apply", { count: 2 }))).toBeVisible();
  await expect(message("Finance")).toBeVisible();
  await expect(message("HR")).toHaveCount(0);
}, 60_000);
