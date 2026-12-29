// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, beforeEach, test } from "vitest";
import { expect, type Route } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { dropRoutes, openBrowserTestPage, startHarness } from "../../../lib/browser-test";

// The columns, the check, the tick, the import button and the receipt are only ever those of the file and the dates on
// screen: the button once brought in the file before, under the name of the next.
const HARNESS_CODE = `
import { createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { createHashHistory, createRootRoute, createRoute, createRouter, RouterProvider } from '@tanstack/react-router';
import { configure } from '@console/api';
import { loadCatalog } from '@console/i18n';
import { ImportConsoleView } from '/apps/web/src/features/attendance/ui/import-console-view.tsx';
configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => null, create: async () => null } });
await loadCatalog('ko');
const root = createRootRoute();
const app = createRoute({ getParentRoute: () => root, id: 'app' });
const page = createRoute({ getParentRoute: () => app, path: '/attendance', validateSearch: (s) => s, component: ImportConsoleView });
const router = createRouter({ routeTree: root.addChildren([app.addChildren([page])]), history: createHashHistory() });
createRoot(document.getElementById('root')).render(
  createElement(QueryClientProvider, { client: new QueryClient({ defaultOptions: { queries: { retry: false } } }) },
    createElement(RouterProvider, { router })));
`;

let h: Awaited<ReturnType<typeof startHarness>>;
beforeAll(async () => {
  await loadCatalog("ko");
  h = await startHarness("attendance-import", HARNESS_CODE);
}, 60_000);
afterAll(() => h?.close());

const button = (key: "uploadAction" | "dryRunAction" | "applyAction") => h.page.getByRole("button", { name: t(`attendance.import.${key}`), exact: true });
const tick = () => h.page.getByRole("checkbox", { name: t("attendance.import.checklistAck") });
const column = (run: number) => h.page.getByText(`Column of run-${run}`);
const start = () => h.page.getByRole("textbox", { name: new RegExp(t("attendance.import.periodStart")) });
const end = () => h.page.getByRole("textbox", { name: new RegExp(t("attendance.import.periodEnd")) });
const choose = (name: string) => h.page.locator("input[type=file]").setInputFiles({ name, mimeType: "text/csv", buffer: Buffer.from("x") });
const setEnd = async (date: string) => (await end().fill(date), end().press("Tab"));

/** The runs an import was sent for, and the answers held back by a test that asked for that. */
let applied: string[];
let hold: "preview" | "dry-run" | "apply" | null;
let held: (() => Promise<void>)[];
beforeEach(async () => {
  let reads = 0;
  [applied, hold, held] = [[], null, []];
  const runOf = (route: Route) => new URL(route.request().url()).pathname.split("/").at(-2)!;
  const answer = (step: typeof hold, route: Route, json: object) => {
    if (hold !== step) return route.fulfill({ json });
    held.push(() => route.fulfill({ json }));
  };
  await dropRoutes(h.page);
  await h.page.route("**/api/v1/**", (route) => route.fulfill({ json: { items: [] } }));
  await h.page.route("**/api/v1/access/me", (route) => route.fulfill({ json: { is_ops: true, entries: [] } }));
  await h.page.route("**/api/v1/hr/attendance-import/preview", (route) => {
    const run_id = `run-${++reads}`;
    return answer("preview", route, { run_id, columns: [{ source_header: `Column of ${run_id}`, classification: "canonical" }] });
  });
  await h.page.route("**/api/v1/hr/attendance-import/*/dry-run", (route) =>
    answer("dry-run", route, { run_id: runOf(route), input_rows: 1, ready_rows: 1, error_rows: 0, already_applied_rows: 0, duplicate_rows: 0, missing_employee_rows: 0, ambiguous_employee_rows: 0, row_errors: [] }));
  await h.page.route("**/api/v1/hr/attendance-import/*/apply", (route) => {
    applied.push(runOf(route));
    if (hold === "apply") return void held.push(() => route.fulfill({ status: 500, json: { error: { code: "internal", message: "internal" } } }));
    return route.fulfill({ json: { run_id: runOf(route), inserted: 1, skipped: 0, error_rows: 0, already_applied_rows: 0, skipped_rows: [] } });
  });
  // The same address again would only move the hash: each case starts from a new page.
  await h.page.goto("about:blank");
  await openBrowserTestPage(h.page, `${h.url}#/attendance?tab=import`, h.page.locator("input[type=file]"));
  await choose("first.csv");
  // The screen starts the period on the first of this month: a fixed end alone lies before it from the next month on.
  await start().fill("2026-12-01");
  await start().press("Tab");
  await setEnd("2026-12-24");
});

const readFile = async (run: number) => (await button("uploadAction").click(), expect(column(run)).toBeVisible());
const checkFile = async () => (await button("dryRunAction").click(), expect(tick()).toBeVisible());

/** Nothing of the file before is on screen: no columns, nothing to check, tick or import. */
const nothingShown = async (name: string) => {
  await expect(h.page.getByText(name, { exact: true })).toBeVisible();
  await expect(h.page.getByText(/^Column of/)).toHaveCount(0);
  await expect(button("dryRunAction")).toHaveCount(0);
  await expect(tick()).toHaveCount(0);
  await expect(button("applyAction")).toHaveCount(0);
};

test("another file takes the reading, the check and the tick of the one before with it, and is the one brought in", async () => {
  await readFile(1);
  await checkFile();
  await tick().press("Space");
  await choose("second.csv");
  await nothingShown("second.csv");
  await readFile(2);
  await checkFile();
  await expect(tick()).not.toBeChecked();
  await tick().press("Space");
  await button("applyAction").click();
  await expect.poll(() => applied).toEqual(["run-2"]);
}, 60_000);

test("a reading counts for the dates it was made for", async () => {
  await readFile(1);
  await checkFile();
  await setEnd("2026-12-23");
  await nothingShown("first.csv");
  await setEnd("2026-12-24");
  await expect(column(1)).toBeVisible();
  await expect(button("applyAction")).toBeVisible();
}, 60_000);

test.each(["preview", "dry-run"] as const)("a %s that ends after another file was chosen is not shown", async (step) => {
  if (step === "dry-run") await readFile(1);
  hold = step;
  await button(step === "preview" ? "uploadAction" : "dryRunAction").click();
  await expect.poll(() => held.length).toBe(1);
  await choose("second.csv");
  hold = null;
  await held[0]!();
  // The button waits for the late answer, so it is in once the button works again.
  await expect(button("uploadAction")).toBeEnabled();
  await nothingShown("second.csv");
  await readFile(2);
  if (step === "dry-run") await expect(tick()).toHaveCount(0);
}, 60_000);

test("the file and the dates wait until the outcome of their import is known, and its receipt is theirs", async () => {
  await readFile(1);
  await checkFile();
  await tick().press("Space");
  const fixed = async () => {
    await expect(h.page.getByRole("button", { name: t("uiFileDrop.pick"), exact: true })).toBeDisabled();
    await expect(end()).toBeDisabled();
    await expect(button("uploadAction")).toBeDisabled();
  };
  // Sent, then an answer that does not say whether it is recorded: under another file, sending it again would go unseen.
  hold = "apply";
  await h.page.route("**/api/v1/requests/*", (route) => route.fulfill({ status: 404, json: { error: { code: "request_not_found", message: "not found" } } }));
  await button("applyAction").click();
  await expect.poll(() => held.length).toBe(1);
  await fixed();
  hold = null;
  await held[0]!();
  const recover = h.page.getByRole("button", { name: t("requestOutcome.check"), exact: true });
  await expect(recover).toBeVisible();
  await fixed();
  await recover.click();
  await expect.poll(() => applied).toEqual(["run-1", "run-1"]);
  const receipt = h.page.getByText(t("attendance.import.appliedReceipt", { inserted: 1, held: 0, there: 0 })).first();
  await expect(receipt).toBeVisible();
  await choose("second.csv");
  await nothingShown("second.csv");
  await expect(receipt).toHaveCount(0);
}, 60_000);
