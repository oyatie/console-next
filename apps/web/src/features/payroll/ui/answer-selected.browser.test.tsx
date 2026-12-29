// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, test } from "vitest";
import { expect } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { fmtDate, fmtMinutes, fmtMonth } from "@console/i18n/format";
import { dropRoutes, startHarness } from "../../../lib/browser-test";
import { daySpan } from "../present";

const code = `
import { createElement as e } from 'react';
import { createRoot } from 'react-dom/client';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { createMemoryHistory, createRootRoute, createRouter, RouterProvider } from '@tanstack/react-router';
import { configure } from '@console/api';
import { loadCatalog } from '@console/i18n';
import { RunLifecyclePane } from '/apps/web/src/features/payroll/ui/run-lifecycle-pane.tsx';
import '/apps/web/src/app.css';
configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => null, create: async () => null } });
await loadCatalog('ko');
const detail = { run: { id: 'run', status: 'CALCULATED' }, lines: [], disbursement: null };
const router = createRouter({ history: createMemoryHistory(),
  routeTree: createRootRoute({ component: () => e(RunLifecyclePane, { tab: 'exceptions', detail }) }) });
const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
window.readAgain = () => client.invalidateQueries();
createRoot(document.getElementById('root')).render(e(QueryClientProvider, { client }, e(RouterProvider, { router })));
`;
const question = (name: string, detail: object) => ({ id: name, run_id: "run", line_id: null, employee_id: name, employee_display_name: name,
  kind: "PRORATION", severity: "warn", amount_delta_won: null, summary_ko: "", linked_refs: [], detail, status: "OPEN", resolved_reason: null as string | null,
  carried_from_run_id: null, created_at: "2027-02-01T00:00:00Z" });
const until = (to: string) => ({ uncounted_days: [{ from: "2027-01-21", to, scheduled_minutes: 960 }] });
const about = (to: string) => t("payrollRun.exceptions.uncountedDays", { span: daySpan({ from: "2027-01-21", to }), hours: fmtMinutes(960), month: "" });

let h: Awaited<ReturnType<typeof startHarness>>;
beforeAll(async () => { await loadCatalog("ko"); h = await startHarness("answer-selected", code); }, 60_000);
afterAll(async () => { await h?.close(); });
/** Where the question about `name` stands. */
const top = (name: string) => h.page.getByRole("checkbox", { name, exact: true }).evaluate(box => box.getBoundingClientRect().y);

test("one press answers the people picked about the days they were picked for, and no other question of the run", async () => {
  const { page } = h;
  const people = Array.from({ length: 61 }, (_, n) => `Person ${n + 1}`);
  const rows = [...people.map(name => question(name, until("2027-01-22"))),
    { ...question("Bank account", {}), kind: "ACCOUNT_VERIFICATION" }, { ...question("Overtime", {}), kind: "OVERTIME_ALLOWANCE" },
    question("Corrected first", { attendance_holds: [{ entry_id: "e", work_date: "2027-01-21", from_minutes: 0, to_minutes: 60 }] })];
  const sent: unknown[] = [];
  let version = "first";
  await page.route("**/api/v1/payroll/runs/run/exceptions?*", route => {
    const limit = Number(new URL(route.request().url()).searchParams.get("limit"));
    return route.fulfill({ json: { decision_version: version, items: rows.slice(0, limit), total: rows.length, open: rows.filter(row => row.status === "OPEN").length, limit, offset: 0 } });
  });
  await page.route("**/api/v1/payroll/runs/run/exceptions/resolve", route => {
    const answer = route.request().postDataJSON();
    sent.push(answer);
    if (answer.expected_version !== version) return route.fulfill({ status: 409, json: { error: { code: "stale_version", message: "" } } });
    for (const row of rows) if (answer.exception_ids.includes(row.id)) Object.assign(row, { status: "CONFIRMED", resolved_reason: answer.reason });
    return route.fulfill({ json: { resolved: answer.exception_ids.length } });
  });
  await page.route("**/api/v1/payroll/runs/run/exceptions/*/resolve", route => { sent.push("one"); return route.abort(); });
  await page.goto(h.url);
  // Only days without a record share an answer: every other question keeps its own.
  const everyone = page.getByRole("checkbox", { name: t("payrollRun.exceptions.selectUnrecorded", { count: 61 }), exact: true });
  await expect(everyone).toBeVisible({ timeout: 15_000 });
  // The first tick moves no question: the next press is on its way to the place where it was seen.
  const seen = await top("Person 1");
  await expect(page.getByRole("button", { name: t("payrollRun.exceptions.confirmSelected", { count: 0 }), exact: true })).toBeDisabled();
  await everyone.check();
  expect(await top("Person 1")).toBe(seen);
  await expect(page.getByRole("checkbox")).toHaveCount(62);
  await page.getByRole("checkbox", { name: "Person 2", exact: true }).uncheck();
  await expect(everyone).not.toBeChecked();
  const confirm = page.getByRole("button", { name: t("payrollRun.exceptions.confirmSelected", { count: 60 }), exact: true });
  await expect(confirm).toBeEnabled();
  await expect(page.getByRole("button", { name: t("payrollRun.exceptions.holdSelected", { count: 60 }), exact: true })).toBeDisabled();
  await page.getByLabel(t("payrollRun.exceptions.reason")).fill(" Did not work ");
  // Somebody calculates the run again, and it is read again before the press: one of the people picked has more days.
  version = "second";
  rows[0]!.detail = until("2027-01-25");
  await page.evaluate("readAgain()");
  await expect(page.getByText(about("2027-01-25"), { exact: true })).toBeVisible();
  await expect(page.getByText(t("payrollRun.exceptions.changedSelected", { names: "Person 1" }), { exact: true })).toBeVisible();
  await expect(page.getByRole("checkbox", { name: "Person 1", exact: true })).not.toBeChecked();
  const rest = page.getByRole("button", { name: t("payrollRun.exceptions.confirmSelected", { count: 59 }), exact: true });
  await rest.click();
  await expect(page.getByText(t("payrollRun.error.stale_version"))).toBeVisible();
  await expect(page.getByText("Did not work", { exact: true })).toHaveCount(0);
  await expect(page.getByLabel(t("payrollRun.exceptions.reason"))).toHaveValue(" Did not work ");
  // And once more, not read yet: the refusal reads it.
  version = "third";
  rows[2]!.detail = until("2027-01-26");
  await rest.click();
  await expect(page.getByText(about("2027-01-26"), { exact: true })).toBeVisible();
  await expect(page.getByText(t("payrollRun.exceptions.changedSelected", { names: "Person 1, Person 3" }), { exact: true })).toBeVisible();
  await page.getByRole("button", { name: t("payrollRun.exceptions.confirmSelected", { count: 58 }), exact: true }).click();
  await expect(page.getByText("Did not work", { exact: true })).toHaveCount(58);
  const answer = (from: number, expected_version: string) => ({ action: "CONFIRM", reason: "Did not work", exception_ids: people.slice(from).filter(name => name !== "Person 2"), expected_version });
  expect(sent).toEqual([answer(1, "first"), answer(1, "second"), answer(3, "third")]);
}, 60_000);

test("two presses answer the holiday hours of forty people that nobody approved, and no other overtime question", async () => {
  const { page } = h;
  await dropRoutes(page);
  const overtime = (name: string, detail: object) => ({ ...question(name, { overtime_hours: 0, requires_itemization: false, ...detail }), kind: "OVERTIME_ALLOWANCE" });
  const people = Array.from({ length: 40 }, (_, n) => `Person ${n + 1}`);
  const christmas = { overtime_open_minutes: 480, overtime_open_days: { "2026-12-25": 480 } };
  const rows = [...people.map((name, n) => overtime(name, n ? christmas : { overtime_open_minutes: 660, overtime_open_days: { "2026-12-20": 180, "2026-12-25": 480 } })),
    overtime("Approved", { overtime_hours: 4, overtime_open_minutes: 0 }), overtime("Itemized first", { overtime_open_minutes: 60, requires_itemization: true }),
    overtime("Corrected first", { overtime_open_minutes: 60, attendance_holds: [{ entry_id: "e", work_date: "2027-01-21", from_minutes: 0, to_minutes: 60 }] }),
    { ...overtime("Typed before", { overtime_open_minutes: 60, declared_holds: [{ entry_id: "d", work_date: "2026-11-21", minutes: 60 }] }), carried_from_run_id: "earlier" }];
  const sent: unknown[] = [];
  await page.route("**/api/v1/payroll/runs/run/exceptions?*", route =>
    route.fulfill({ json: { decision_version: "first", items: rows, total: rows.length, open: rows.filter(row => row.status === "OPEN").length, limit: 200, offset: 0 } }));
  await page.route("**/api/v1/payroll/runs/run/exceptions/resolve", route => {
    const answer = route.request().postDataJSON();
    sent.push(answer);
    for (const row of rows) if (answer.exception_ids.includes(row.id)) Object.assign(row, { status: "CONFIRMED" });
    return route.fulfill({ json: { resolved: answer.exception_ids.length } });
  });
  await page.goto(h.url);
  // Holiday work alone is no overtime to settle, and the question doesn't say so.
  await expect(page.getByText(t("payrollRun.exceptions.overtimeOpen", { hours: fmtMinutes(480) }), { exact: true })).toHaveCount(39, { timeout: 15_000 });
  // The question names its days, and their hours where there are several.
  const day = (of: string) => fmtDate(of, { weekday: "short" });
  await expect(page.getByText(`${day("2026-12-20")} ${fmtMinutes(180)} · ${day("2026-12-25")} ${fmtMinutes(480)}`, { exact: true })).toHaveCount(1);
  await expect(page.getByText(day("2026-12-25"), { exact: true })).toHaveCount(40);
  await expect(page.getByRole("link", { name: t("payrollRun.exceptions.viewDays", { month: fmtMonth("2026-12") }), exact: true }).first())
    .toHaveAttribute("href", /month=2026-12.*row=.*from=2026-12-20.*to=2026-12-25/);
  // Whom the server would refuse is named, and what a hold pays is said before anybody is ticked.
  await expect(page.getByText(t("payrollRun.exceptions.apart", { names: "Itemized first, Corrected first, Typed before" }), { exact: true })).toBeVisible();
  const holds = `${t("payrollRun.exceptions.holdLeaveOut")} ${t("payrollRun.exceptions.holdPays")}`;
  await expect(page.getByText(holds, { exact: true })).toBeVisible();
  await page.getByRole("button", { name: t("payrollRun.exceptions.hold"), exact: true }).first().click();
  await expect(page.getByRole("dialog").getByText(holds, { exact: true })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await page.getByRole("checkbox", { name: t("payrollRun.exceptions.selectUnapproved", { count: 40 }), exact: true }).check();
  await page.getByRole("button", { name: t("payrollRun.exceptions.confirmSelected", { count: 40 }), exact: true }).click();
  await expect(page.getByRole("button", { name: t("payrollRun.exceptions.confirm"), exact: true })).toHaveCount(4);
  expect(sent).toEqual([{ action: "CONFIRM", exception_ids: people, expected_version: "first" }]);
}, 60_000);

test("a pension base of 0 is answered with a reason of the list, and never waits for the next run", async () => {
  const { page } = h;
  await dropRoutes(page);
  const rows = ["Person A", "Person B"].map(name => ({ ...question(name, { pension_not_insured: true }), kind: "ABSENCE_DEDUCTION" }));
  const sent: unknown[] = [];
  await page.route("**/api/v1/payroll/runs/run/exceptions?*", route =>
    route.fulfill({ json: { decision_version: "first", items: rows, total: 2, open: rows.filter(row => row.status === "OPEN").length, limit: 200, offset: 0 } }));
  await page.route("**/api/v1/payroll/runs/run/exceptions/*/resolve", route => {
    const answer = route.request().postDataJSON();
    sent.push(answer);
    const row = rows.find(({ id }) => route.request().url().includes(encodeURIComponent(id)))!;
    Object.assign(row, { status: "CONFIRMED", resolved_reason: answer.reason });
    return route.fulfill({ json: row });
  });
  await page.goto(h.url);
  await expect(page.getByText(t("payrollRun.exceptions.pensionNotInsured"), { exact: true })).toHaveCount(2, { timeout: 15_000 });
  await expect(page.getByRole("button", { name: t("payrollRun.exceptions.hold"), exact: true })).toHaveCount(0);
  const confirm = page.getByRole("button", { name: t("payrollRun.exceptions.confirm"), exact: true }).first();
  await expect(confirm).toBeDisabled();
  // The first list belongs to the card that answers several.
  await page.getByRole("button", { name: t("payrollRun.exceptions.pensionReason") }).nth(1).click();
  const over = t("payrollRun.exceptions.pensionReason.OVER_60");
  await page.getByRole("option", { name: over, exact: true }).click();
  await confirm.click();
  await expect(page.getByText(over, { exact: true }).and(page.locator(".muted"))).toBeVisible();
  expect(sent).toEqual([{ action: "CONFIRM", reason: "OVER_60", expected_version: "first" }]);
}, 60_000);

test("people without a birth date are said to be under 60 one by one or together, and the answer shows who gave it", async () => {
  const { page } = h;
  await dropRoutes(page);
  const rows = ["Person A", "Person B", "Person C"].map(name => ({ ...question(name, { birth_date_missing: true }), kind: "ABSENCE_DEDUCTION" }));
  const sent: unknown[] = [];
  const said = (row: (typeof rows)[number]) => Object.assign(row, { status: "CONFIRMED", resolved_by_name: "Han Approver", resolved_at: "2027-01-22T03:00:00Z" });
  await page.route("**/api/v1/payroll/runs/run/exceptions?*", route =>
    route.fulfill({ json: { decision_version: "first", items: rows, total: 3, open: rows.filter(row => row.status === "OPEN").length, limit: 200, offset: 0 } }));
  await page.route("**/api/v1/payroll/runs/run/exceptions/**", route => {
    const answer = route.request().postDataJSON();
    sent.push(answer);
    const one = rows.find(({ id }) => route.request().url().includes(`${encodeURIComponent(id)}/resolve`));
    if (one) return route.fulfill({ json: said(one) });
    for (const row of rows) if (answer.exception_ids.includes(row.id)) said(row);
    return route.fulfill({ json: { resolved: answer.exception_ids.length } });
  });
  await page.goto(h.url);
  await expect(page.getByText(t("payrollRun.exceptions.birthDateMissing"), { exact: true })).toHaveCount(3, { timeout: 15_000 });
  await expect(page.getByRole("button", { name: t("payrollRun.exceptions.hold"), exact: true })).toHaveCount(0);
  const under60 = t("payrollRun.exceptions.under60");
  await page.getByRole("button", { name: under60, exact: true }).last().click();
  await expect(page.getByText(under60, { exact: true }).and(page.locator(".muted"))).toHaveCount(1);
  await expect(page.getByText("Han Approver")).toHaveCount(1);
  await page.getByRole("checkbox", { name: t("payrollRun.exceptions.selectBirthDateMissing", { count: 2 }), exact: true }).check();
  await page.getByRole("button", { name: t("payrollRun.exceptions.under60Selected", { count: 2 }), exact: true }).click();
  await expect(page.getByText("Han Approver")).toHaveCount(3);
  expect(sent).toEqual([
    { action: "CONFIRM", expected_version: "first" },
    { action: "CONFIRM", exception_ids: ["Person A", "Person B"], expected_version: "first" },
  ]);
}, 60_000);

test("one reason answers the people ticked with a pension base of 0, and a refusal names whom it cannot stand for", async () => {
  const { page } = h;
  await dropRoutes(page);
  const rows = ["Person A", "Person B", "Person C"].map(name => ({ ...question(name, { pension_not_insured: true }), kind: "ABSENCE_DEDUCTION" }));
  const sent: unknown[] = [];
  await page.route("**/api/v1/payroll/runs/run/exceptions?*", route =>
    route.fulfill({ json: { decision_version: "first", items: rows, total: 3, open: rows.filter(row => row.status === "OPEN").length, limit: 200, offset: 0 } }));
  await page.route("**/api/v1/payroll/runs/run/exceptions/resolve", route => {
    const answer = route.request().postDataJSON();
    sent.push(answer);
    if (answer.reason === "SHORT_HOURS") return route.fulfill({ status: 422, json: { error: { code: "pension_income_insured", message: "", details: { names: ["Person A"], insured_from_won: 2200000 } } } });
    for (const row of rows) if (answer.exception_ids.includes(row.id)) Object.assign(row, { status: "CONFIRMED", resolved_reason: answer.reason });
    return route.fulfill({ json: { resolved: answer.exception_ids.length } });
  });
  await page.goto(h.url);
  const everyone = page.getByRole("checkbox", { name: t("payrollRun.exceptions.selectUninsured", { count: 3 }), exact: true });
  await expect(everyone).toBeVisible({ timeout: 15_000 });
  const seen = await top("Person A");
  await everyone.check();
  expect(await top("Person A")).toBe(seen);
  await page.getByRole("checkbox", { name: "Person C", exact: true }).uncheck();
  const together = page.getByRole("region", { name: t("payrollRun.exceptions.selectUninsured", { count: 3 }) });
  const answer = async (reason: "SHORT_HOURS" | "FOREIGN") => {
    await together.getByRole("button", { name: t("payrollRun.exceptions.pensionReason") }).click();
    await page.getByRole("option", { name: t(`payrollRun.exceptions.pensionReason.${reason}`), exact: true }).click();
    await together.getByRole("button", { name: t("payrollRun.exceptions.confirmSelected", { count: 2 }), exact: true }).click();
  };
  await answer("SHORT_HOURS");
  await expect(page.getByText(t("payrollRun.error.pension_income_insured"))).toBeVisible();
  await expect(page.getByText(`${t("payrollRun.exceptions.insuredFrom", { amount: "2,200,000" })} · Person A`, { exact: true })).toBeVisible();
  await answer("FOREIGN");
  await expect(page.locator(".muted").getByText(t("payrollRun.exceptions.pensionReason.FOREIGN"), { exact: true })).toHaveCount(2);
  expect(sent).toEqual(["SHORT_HOURS", "FOREIGN"].map(reason => ({ action: "CONFIRM", reason, exception_ids: ["Person A", "Person B"], expected_version: "first" })));
}, 60_000);

test("reasons of the year before are kept with one press, and a row whose reason was changed is left out of it", async () => {
  const { page } = h;
  await dropRoutes(page);
  const reasons = ["FOREIGN", "PUBLIC_PENSION", "OPTED_OUT"] as const;
  const rows = reasons.map(last_reason => ({ ...question(last_reason, { pension_not_insured: true, last_reason }), kind: "ABSENCE_DEDUCTION" }));
  const sent: unknown[] = [];
  const answered = (row: (typeof rows)[number], reason = row.id) => Object.assign(row, { status: "CONFIRMED", resolved_reason: reason });
  await page.route("**/api/v1/payroll/runs/run/exceptions?*", route =>
    route.fulfill({ json: { decision_version: "first", items: rows, total: 3, open: rows.filter(row => row.status === "OPEN").length, limit: 200, offset: 0 } }));
  await page.route("**/api/v1/payroll/runs/run/exceptions/**", route => {
    const answer = route.request().postDataJSON();
    sent.push(answer);
    const one = rows.find(({ id }) => route.request().url().includes(`${id}/resolve`));
    if (one) return route.fulfill({ json: answered(one, answer.reason) });
    for (const row of rows) if (answer.exception_ids.includes(row.id)) answered(row, answer.reason);
    return route.fulfill({ json: { resolved: answer.exception_ids.length } });
  });
  await page.goto(h.url);
  const wish = page.getByRole("button", { name: t("payrollRun.exceptions.pensionReason") }).filter({ hasText: t("payrollRun.exceptions.pensionReason.OPTED_OUT") });
  await expect(wish).toBeVisible({ timeout: 15_000 });
  const everyone = page.getByRole("checkbox", { name: t("payrollRun.exceptions.selectUninsuredAgain", { count: 3 }), exact: true }), seen = await top("FOREIGN");
  await everyone.check();
  expect(await top("FOREIGN")).toBe(seen);
  await everyone.uncheck();
  await wish.click();
  await page.getByRole("option", { name: t("payrollRun.exceptions.pensionReason.OVER_60"), exact: true }).click();
  await page.getByRole("button", { name: t("payrollRun.exceptions.keepReasons", { count: 2 }), exact: true }).click();
  await expect(page.locator(".muted").getByText(t("payrollRun.exceptions.pensionReason.PUBLIC_PENSION"), { exact: true })).toBeVisible();
  await page.getByRole("button", { name: t("payrollRun.exceptions.confirm"), exact: true }).click();
  for (const reason of ["FOREIGN", "PUBLIC_PENSION", "OVER_60"] as const)
    await expect(page.locator(".muted").getByText(t(`payrollRun.exceptions.pensionReason.${reason}`), { exact: true })).toBeVisible();
  expect(sent).toEqual([
    { action: "CONFIRM", exception_ids: ["FOREIGN", "PUBLIC_PENSION"], expected_version: "first" },
    { action: "CONFIRM", reason: "OVER_60", expected_version: "first" },
  ]);
}, 60_000);
