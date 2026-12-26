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
/** What the check of a reading answers. */
const rowsOf = (run_id: string) => ({
  run_id, input_rows: 2, candidate_rows: 2, preserved_rows: 0, insert_candidates: 2, update_candidates: 0, unchanged_rows: 0, excluded_rows: 0, unsettled_rows: 0,
  companies: [], org_unit_bound_rows: 2, org_unit_unbound_rows: 0, unresolved_org_units: [], dry_run_digest: "a".repeat(64), decisions: {}, remembered: [], auto_mapped: [],
  employment_type_empty_rows: 0, unplaced: { rows: 0, by_reason: {} }, phone_unstored_rows: 0, review: { count: 0, blocking: 0, groups: [], items: [] }, rows: [],
});
const button = (name: string) => h.page.getByRole("button", { name, exact: true });
const pick = () => button(t("uiFileDrop.pick"));
const upload = async () => {
  const chooser = h.page.waitForEvent("filechooser");
  await pick().click();
  await (await chooser).setFiles({ name: "synthetic.xlsx", mimeType: "application/zip", buffer: Buffer.from("PK\u0003\u0004") });
  await button(t("import.preview")).click();
};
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
  await openBrowserTestPage(h.page, `${h.url}?exits#/people/import`, pick());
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

// Staff with a phone and an exit column, and enough sheets below it that the page scrolls. Like the server, a sheet is
// read with the columns that were sent for it.
type Sent = Record<string, { skip?: boolean; columns?: Record<string, string | null>; exit_day?: Record<string, string> }>;
const OTHERS = Array.from({ length: 14 }, (_, i) => `Site ${i + 1}`);
const HEADINGS: Record<string, [string, string | null]> = { A: ["Name", "name"], B: ["Mobile", null], C: ["Left on", "exit_date"], D: ["Ended", null] };
const answered = (n: number, sent: Sent) => ({
  run_id: `run-${n}`, input_rows: 2, candidate_rows: 2, preserved_rows: 0, sealed_identities: 0, sample_rows: [], columns: [], available_targets: ["name", "phone", "exit_date"],
  sheets_needing_mapping: sent.Staff ? 0 : 1,
  sheets: ["Staff", ...OTHERS].map((name) => {
    const own = sent[name];
    const letters = name === "Staff" ? ["A", "B", "C"] : ["A", "D"];
    const columns = letters.map((column) => ({ column, label: HEADINGS[column]![0], target: own?.columns ? own.columns[column] ?? null : HEADINGS[column]![1], source: own ? "operator" : "remembered", filled: 2 }));
    const exits = columns.filter((c) => c.target === "exit_date").map(({ column, label }) => ({ column, label, day: own?.exit_day?.[column] ?? null, asked }));
    const waits = exits.some((c) => !c.day);
    return { name, rows: 2, header_row: 1, status: waits ? "needs_mapping" : "mapped", needs_confirmation: waits, columns, exit_columns: exits };
  }),
});
const mobile = () => h.page.getByRole("combobox", { name: t("importSheet.map.target", { sheet: "Staff", column: "B", label: "Mobile" }), exact: true });
const answerExit = (day: "last_day" | "day_after") => h.page.getByText(t("importSheet.exit.example", { day: t(`importSheet.exit.${day}`), name: asked.name, date: fmtDate(day === "last_day" ? asked.date : asked.day_before) }), { exact: true }).click();
const run = () => button(t("import.dryRun"));

/** The page with that file read once. `reads`: what every further reading was sent; `lose` takes the answer of the next ones. */
async function staffFile(at: string, viewport = { width: 1200, height: 700 }) {
  const server = { reads: [] as Sent[], checked: [] as string[], lose: undefined as undefined | "connection" | 500 | 422, dry: { status: 409, json: { code: "conflict", message: "conflict" } } as object };
  h.page.setDefaultTimeout(10_000);
  await dropRoutes(h.page);
  await h.page.setViewportSize(viewport);
  await h.page.route("**/api/v1/**", (route) => route.fulfill({ json: { items: [] } }));
  await h.page.route("**/api/v1/requests/*", (route) => route.fulfill({ status: 404, json: { error: { code: "request_not_found", message: "none" } } }));
  await h.page.route("**/api/v1/employees/import/*/dry-run", (route) => {
    server.checked.push(new URL(route.request().url()).pathname.split("/").at(-2)!);
    return route.fulfill(server.dry);
  });
  await h.page.route("**/api/v1/employees/import/preview", (route) => {
    if (server.lose === "connection") return route.abort();
    if (server.lose) return route.fulfill({ status: server.lose, json: { code: "internal", message: "internal" } });
    const { sheets } = JSON.parse(/\{"sheets":.*\}/.exec(route.request().postDataBuffer()!.toString("utf8"))?.[0] ?? '{"sheets":{}}') as { sheets: Sent };
    server.reads.push(sheets);
    return route.fulfill({ json: answered(server.reads.length, sheets) });
  });
  await openBrowserTestPage(h.page, `${h.url}?${at}#/people/import`, pick());
  await upload();
  await answerExit("last_day");
  return server;
}

test.each([["connection", 1200], [500, 1200], ["connection", 390]] as const)("a reading that is lost (%s, %i wide) says so in view, and the button does not go on saying that it reads", async (lose, width) => {
  const server = await staffFile(`lost-${lose}-${width}`, { width, height: 700 });
  await mobile().selectOption("phone");
  server.lose = lose;
  const save = button(t("importSheet.map.save", { name: "Staff" }));
  await save.click();
  const ask = button(t("requestOutcome.check"));
  await expect(ask).toBeInViewport({ ratio: 1 });
  await expect(save).toBeFocused();
  await expect(button(t("importSheet.reading"))).toHaveCount(0);
  // Whether the file was read is not known: until it is, no answer changes.
  await expect(save).toBeDisabled();
  await expect(mobile()).toBeDisabled();
  server.lose = undefined;
  await ask.click();
  await expect(ask).toHaveCount(0);
  await expect.poll(() => server.reads.at(-1)!.Staff?.columns).toEqual({ A: "name", B: "phone", C: "exit_date" });
  await expect(h.page.getByText(t("importSheet.status.changed"))).toHaveCount(0);
  await expect(run()).toBeEnabled();
}, 60_000);

test("an answer read before the check leaves the page and the focus where they are", async () => {
  const server = await staffFile("stays");
  await button(t("importSheet.map.save", { name: "Staff" })).click();
  await expect(h.page.getByRole("heading", { name: t("importSheet.sheet", { name: "Staff" }), exact: true })).toBeFocused();
  await answerExit("day_after");
  const last = h.page.getByRole("heading", { name: t("importSheet.sheet", { name: OTHERS[9]! }), exact: true });
  await last.scrollIntoViewIfNeeded();
  const before = (await last.boundingBox())!.y;
  await run().click();
  await expect(h.page.getByRole("alert")).toBeVisible();
  expect(server.checked).toEqual(["run-3"]);
  expect((await last.boundingBox())!.y).toBeCloseTo(before, 0);
  await expect(run()).toBeFocused();
}, 60_000);

test("a reading before the check that asks something is not checked: the question is shown", async () => {
  const server = await staffFile("asks");
  await button(t("importSheet.map.save", { name: "Staff" })).click();
  const site = button(t("importSheet.remap", { name: OTHERS[9]! }));
  await site.click();
  await h.page.getByRole("combobox", { name: t("importSheet.map.target", { sheet: OTHERS[9]!, column: "D", label: "Ended" }), exact: true }).selectOption("exit_date");
  await run().click();
  await expect(h.page.getByRole("radiogroup", { name: t("importSheet.exit.question", { label: "Ended", sheets: OTHERS[9]! }) })).toBeInViewport({ ratio: 1 });
  await expect(h.page.locator("#import-sheets")).toBeFocused();
  await expect(run()).toBeDisabled();
  expect(server.checked).toEqual([]);
}, 60_000);

test("what was answered in a sheet that is closed since is read before the check, and that reading is applied", async () => {
  const server = await staffFile("closed");
  await button(t("importSheet.map.save", { name: "Staff" })).click();
  const staff = button(t("importSheet.remap", { name: "Staff" }));
  await staff.click();
  await mobile().selectOption("phone");
  await staff.click();
  await expect(h.page.getByText(t("importSheet.status.changed"))).toBeVisible();
  server.dry = { json: rowsOf("run-3") };
  const applied = h.page.waitForRequest("**/api/v1/employees/import/*/apply");
  await run().click();
  await button(t("import.apply", { insert: 2, update: 0 })).click();
  expect(new URL((await applied).url()).pathname).toContain("/run-3/");
  expect(server.checked).toEqual(["run-3"]);
  expect(server.reads[2]!.Staff).toEqual({ header_row: 1, columns: { A: "name", B: "phone", C: "exit_date" }, exit_day: { C: "last_day" } });
}, 60_000);

test.each([
  ["refused", { status: 409, json: { error: { code: "conflict", message: "conflict" } } }],
  ["expired", { status: 409, json: { error: { code: "import_run_expired", message: "expired" } } }],
])("a reading that is lost after a check that was %s comes into view on a phone, and nothing is said twice", async (was, dry) => {
  const server = await staffFile(`after-${was}`, { width: 390, height: 700 });
  server.dry = dry;
  await button(t("importSheet.map.save", { name: "Staff" })).click();
  await run().click();
  const before = h.page.getByRole("alert");
  await expect(before).toHaveCount(1);
  await button(t("importSheet.remap", { name: "Staff" })).click();
  await mobile().selectOption("phone");
  server.lose = "connection";
  await button(t("importSheet.map.save", { name: "Staff" })).click();
  await expect(button(t("requestOutcome.check"))).toBeInViewport({ ratio: 1 });
  expect(await before.allTextContents()).toHaveLength(1);
}, 60_000);

test("a check that needs no reading takes what an earlier one was refused for off the page", async () => {
  const server = await staffFile("refused-reading");
  await button(t("importSheet.map.save", { name: "Staff" })).click();
  await button(t("importSheet.remap", { name: "Staff" })).click();
  await mobile().selectOption("phone");
  server.lose = 422;
  await run().click();
  await expect(h.page.getByRole("alert")).toHaveCount(1);
  await mobile().selectOption("");
  server.dry = { json: rowsOf("run-2") };
  await run().click();
  await expect(button(t("import.apply", { insert: 2, update: 0 }))).toBeEnabled();
  await expect(h.page.getByRole("alert")).toHaveCount(0);
}, 60_000);
