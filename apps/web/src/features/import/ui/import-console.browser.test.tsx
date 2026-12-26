// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, test } from "vitest";
import { expect } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { dropRoutes, openBrowserTestPage, startHarness } from "../../../lib/browser-test";
import recorded from "../../../../../../backend/crates/hr/adapter-postgres/tests/import2/exit_column_answers.json";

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

// The server's own answers for one person's exit column, file after file (a database test keeps the recording true): the
// page sends exactly what they were given to.
test("the next file with an answered heading takes one click, and text that is no date one more", async () => {
  const steps = [...recorded];
  h.page.setDefaultTimeout(10_000);
  await dropRoutes(h.page);
  await h.page.route("**/api/v1/**", (route) => route.fulfill({ json: { items: [] } }));
  await h.page.route(/\/api\/v1\/employees\/import\/(preview|[^/]+\/(dry-run|cells))$/, (route) => {
    const request = route.request();
    const body = request.postDataBuffer()!.toString("utf8");
    const step = steps.shift()!;
    const sent = step.to === "preview" ? /\{"sheets":.*\}/.exec(body)?.[0] ?? '{"sheets":{}}' : body;
    expect(request.url().endsWith(`/${step.to}`)).toBe(true);
    expect(JSON.parse(sent)).toEqual(step.sent);
    // The recording leaves out the list of every field.
    return route.fulfill({ json: { ...step.answer, ...(step.to === "preview" ? { available_targets: ["name", "rrn", "phone", "exit_date"] } : {}) } });
  });
  const button = (name: string) => h.page.getByRole("button", { name, exact: true });
  const pick = button(t("uiFileDrop.pick"));
  await openBrowserTestPage(h.page, `${h.url}?exits#/people/import`, pick);
  const upload = async () => {
    const chooser = h.page.waitForEvent("filechooser");
    await pick.click();
    await (await chooser).setFiles({ name: "synthetic.xlsx", mimeType: "application/zip", buffer: Buffer.from("PK\u0003\u0004") });
    await button(t("import.preview")).click();
  };
  const sheet = "Synthetic roster";
  const question = h.page.getByRole("radiogroup", { name: t("importSheet.exit.question", { label: "exit date", sheets: sheet }) });
  const answer = async (label: string) => {
    await expect(question.getByRole("radio", { checked: true })).toHaveCount(0);
    await question.getByText(label, { exact: true }).click();
  };
  const saved = button(t("importSheet.confirmSaved", { count: 1 }));
  const restart = button(t("import.otherFile"));
  await upload();
  await answer(t("importSheet.exit.example", { day: t("importSheet.exit.day_after"), name: "Synthetic person", date: fmtDate("2026-02-28") }));
  // The columns were never confirmed: they are looked at first.
  await expect(saved).toHaveCount(0);
  await button(t("importSheet.map.save", { name: sheet })).click();
  await expect.poll(() => steps.length).toBe(recorded.length - 2);
  await restart.click();
  await upload();
  await answer(t("importSheet.exit.not_exit"));
  await saved.click();
  await expect.poll(() => steps.length).toBe(recorded.length - 4);
  await restart.click();
  await upload();
  await answer(t("importSheet.exit.last_day"));
  await saved.click();
  await button(t("import.dryRun")).click();
  const cells = h.page.getByRole("grid", { name: t("importSheet.exit.cells") });
  await cells.getByRole("row").filter({ hasText: "still here" }).click();
  await button(t("importSheet.exit.noneExit", { text: "still here", count: 1 })).click();
  await expect(cells.getByText(t("importChanges.route.not_exit"))).toHaveCount(1);
  await expect(cells.getByRole("row").filter({ hasText: "still here" })).toHaveCount(0);
  expect(steps).toEqual([]);
}, 60_000);
