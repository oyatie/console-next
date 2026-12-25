// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, test } from "vitest";
import { expect } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { openBrowserTestPage, startHarness } from "../../../lib/browser-test";

// The answers about the exit columns on screen are the ones the rows are checked by: one changed after the file was read
// has it read again before the check.
const HARNESS_CODE = `
import { createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { createHashHistory, createRootRoute, createRoute, createRouter, Outlet, RouterProvider } from '@tanstack/react-router';
import { configure } from '@console/api';
import { loadCatalog } from '@console/i18n';
import { ImportConsole } from '/apps/web/src/features/import/ui/import-console.tsx';
import '/apps/web/src/app.css';
configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => null, create: async () => null } });
await loadCatalog('ko');
const root = createRootRoute({ component: Outlet });
const app = createRoute({ getParentRoute: () => root, id: 'app', component: Outlet });
const page = createRoute({ getParentRoute: () => app, path: '/people/import', validateSearch: (s) => s, component: ImportConsole });
const people = createRoute({ getParentRoute: () => app, path: '/people', component: Outlet });
const router = createRouter({ routeTree: root.addChildren([app.addChildren([page, people])]), history: createHashHistory() });
createRoot(document.getElementById('root')).render(
  createElement(QueryClientProvider, { client: new QueryClient({ defaultOptions: { queries: { retry: false } } }) },
    createElement(RouterProvider, { router })));
`;

type Days = Partial<Record<string, string>>;
const asked = { name: "Synthetic One", date: "2026-03-01", day_before: "2026-02-28", alone: 0 };
const NAMES = ["Jan", "Feb"];
/** What the server reads with these answers: a sheet of the saved mapping waits until it is confirmed with one. */
const read = (n: number, days: Days) => ({
  run_id: `run-${n}`, input_rows: 2, candidate_rows: 2, preserved_rows: 0, sealed_identities: 0, sample_rows: [], columns: [], available_targets: ["name", "exit_date"],
  sheets_needing_mapping: NAMES.filter((name) => !days[name]).length,
  sheets: NAMES.map((name) => ({
    name, rows: 1, header_row: 1, status: days[name] ? "mapped" : "needs_mapping", needs_confirmation: !days[name],
    columns: [{ column: "A", label: "Name", target: "name", source: "remembered" }, { column: "B", label: "Left on", target: "exit_date", source: "remembered" }],
    exit_columns: [{ column: "B", label: "Left on", day: days[name] ?? null, asked }],
  })),
});

let h: Awaited<ReturnType<typeof startHarness>>;
beforeAll(async () => {
  await loadCatalog("ko");
  h = await startHarness("import-console", HARNESS_CODE);
}, 60_000);
afterAll(() => h?.close());

test("an answer changed after the file was read has it read again, and that reading is checked", async () => {
  const reads: Days[] = [];
  const checked: string[] = [];
  let refuse = false;
  await h.page.route("**/api/v1/**", (route) => route.fulfill({ json: { items: [] } }));
  const question = h.page.getByRole("radiogroup", { name: t("importSheet.exit.question", { label: "Left on", sheets: "Jan, Feb" }) });
  await h.page.route("**/api/v1/employees/import/*/dry-run", async (route) => {
    // No answer changes under a check that was made from the others.
    await expect(question.getByRole("radio", { disabled: true })).toHaveCount(3);
    checked.push(new URL(route.request().url()).pathname.split("/").at(-2)!);
    return route.fulfill({ status: 409, json: { code: "conflict", message: "conflict" } });
  });
  await h.page.route("**/api/v1/employees/import/preview", (route) => {
    if (refuse) return route.fulfill({ status: 422, json: { code: "workbook_unreadable", message: "unreadable" } });
    const sent = /\{"sheets":.*\}/.exec(route.request().postDataBuffer()!.toString("latin1"));
    const { sheets } = JSON.parse(sent?.[0] ?? '{"sheets":{}}') as { sheets: Record<string, { exit_day?: { B?: string } }> };
    const days = Object.fromEntries(Object.entries(sheets).map(([name, m]) => [name, m.exit_day?.B]));
    reads.push(days);
    return route.fulfill({ json: read(reads.length, days) });
  });
  const pasted = h.page.getByRole("textbox", { name: t("setup.paste.input") });
  await openBrowserTestPage(h.page, `${h.url}#/people/import?mode=paste`, pasted);
  await pasted.fill("Name\tLeft on\nSynthetic One\t2026-03-01");
  await h.page.getByRole("button", { name: t("import.preview") }).click();

  const until = (day: "last_day" | "day_after", date: string) => t("importSheet.exit.example", { day: t(`importSheet.exit.${day}`), name: asked.name, date: fmtDate(date) });
  const [lastDay, dayAfter] = [until("last_day", asked.date), until("day_after", asked.day_before)];
  const check = h.page.getByRole("button", { name: t("import.dryRun"), exact: true });
  await question.getByText(lastDay, { exact: true }).click();
  await h.page.getByRole("combobox", { name: /Feb/ }).selectOption("not_exit");
  await expect(question.getByRole("radio", { checked: true })).toHaveCount(0);
  await expect(h.page.getByText(t("importSheet.exit.differ"))).toBeVisible();
  await h.page.getByRole("button", { name: t("importSheet.confirmSaved", { count: 2 }) }).click();
  await expect.poll(() => reads.at(-1)).toEqual({ Jan: "last_day", Feb: "not_exit" });

  // Read with exactly these answers: checked as it is.
  await check.click();
  await expect.poll(() => checked).toEqual(["run-2"]);

  // The shared answer still sets every sheet; a file that cannot be read again is not checked by the old answers.
  await question.getByText(dayAfter, { exact: true }).click();
  await expect(question.getByRole("radio", { name: dayAfter })).toBeChecked();
  refuse = true;
  await check.click();
  await expect(h.page.getByRole("alert")).toHaveCount(1);
  expect(checked).toEqual(["run-2"]);
  await expect(question.getByRole("radio", { name: dayAfter })).toBeChecked();
  refuse = false;
  await check.click();
  await expect.poll(() => checked).toEqual(["run-2", "run-3"]);
  expect(reads).toEqual([{}, { Jan: "last_day", Feb: "not_exit" }, { Jan: "day_after", Feb: "day_after" }]);
  await expect(question.getByRole("radio", { name: dayAfter })).toBeChecked();
}, 60_000);
